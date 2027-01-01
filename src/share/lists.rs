//! The local list, changes to the watch order and playlists, kept in step
//! between a home's devices by a hub: each thing by itself, the newer of two
//! wins, and what was removed is remembered for a while.

use std::collections::BTreeMap;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::anilist::LocalEntry;
use crate::backend::Backend;
use crate::db::Db;
use crate::playlists;
use crate::removed::Kept;
use crate::util::{Error, Result, unix_now};
use crate::watch_order::{self, Edit};

/// How long it's remembered that something was removed, in milliseconds.
const REMEMBER: i64 = 30 * 24 * 3600 * 1000;

/// Everything of a kind.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Blob {
    /// Each has an `at`, and `deleted` when it was removed then.
    pub items: BTreeMap<String, Value>,
    /// The newest one's `at`.
    pub updated_at: i64,
}

fn time(item: &Value) -> i64 {
    item["at"].as_i64().unwrap_or(0)
}

fn is_removed(item: &Value) -> bool {
    item["deleted"].as_bool().unwrap_or(false)
}

/// Whether an item replaces another. Removed at the same time, it stays so.
fn is_newer(item: &Value, than: &Value) -> bool {
    let (a, b) = (time(item), time(than));
    a > b || a == b && is_removed(item) && !is_removed(than)
}

impl Blob {
    fn new(present: Vec<(String, i64, Value)>, removed: BTreeMap<String, i64>, now: i64) -> Self {
        let mut items = BTreeMap::new();
        for (key, at) in removed {
            if at > now - REMEMBER {
                items.insert(key, json!({ "at": at, "deleted": true }));
            }
        }
        for (key, at, mut item) in present {
            item["at"] = at.into();
            items.insert(key, item);
        }
        Self {
            updated_at: items.values().map(time).max().unwrap_or(0),
            items,
        }
    }

    /// The things of this kind that are here.
    pub fn own(b: &Backend, kind: Kept) -> Result<Self> {
        let present = match kind {
            Kept::Lists => b
                .anilist
                .local_entries()?
                .into_iter()
                .map(|(id, at, entry)| (id.to_string(), at * 1000, json!(entry)))
                .collect(),
            Kept::WatchOrder => watch_order::edits(&b.db)
                .into_iter()
                .map(|(key, at, edit)| (key, at, json!(edit)))
                .collect(),
            Kept::Playlists => playlists::all(&b.db)
                .into_iter()
                .map(|list| {
                    let item = json!({ "name": list.name, "items": list.items });
                    (list.id, list.at, item)
                })
                .collect(),
        };
        Ok(Self::new(present, kind.removed(&b.db), unix_now() * 1000))
    }

    /// Takes what's newer here than what's there. Says whether anything
    /// changed.
    pub fn apply(&self, b: &Backend, kind: Kept) -> Result<bool> {
        let own = Self::own(b, kind)?;
        let mut removed = kind.removed(&b.db);
        let mut is_changed = false;
        for (key, item) in &self.items {
            let is_news = match own.items.get(key) {
                Some(here) => is_newer(item, here),
                None => time(item) > 0,
            };
            if !is_news {
                continue;
            }
            if let Err(e) = take(b, kind, key, item) {
                crate::log!("sharing: {} {key}: {e}", kind.name());
                continue;
            }
            if is_removed(item) {
                removed.insert(key.clone(), time(item));
            } else {
                removed.remove(key);
            }
            is_changed = true;
        }
        if is_changed {
            kind.set_removed(&b.db, &removed)?;
            if kind == Kept::Lists {
                b.anilist.reload_local();
            }
            b.changed();
        }
        Ok(is_changed)
    }
}

fn read<T: DeserializeOwned>(item: &Value) -> Result<T> {
    T::deserialize(item).map_err(|e| Error(format!("that can't be read: {e}")))
}

/// Changes a thing here to what it is on another device.
fn take(b: &Backend, kind: Kept, key: &str, item: &Value) -> Result<()> {
    let db: &Db = &b.db;
    let is_removed = is_removed(item);
    let id = || {
        let id = key.parse::<i64>().ok().filter(|id| *id > 0);
        id.ok_or_else(|| Error::new("that isn't an id"))
    };
    match kind {
        Kept::Lists if is_removed => b.anilist.remove_local_entry(id()?),
        Kept::Lists => {
            let entry: LocalEntry = read(item)?;
            b.anilist.put_local_entry(id()?, time(item) / 1000, &entry)
        }
        Kept::WatchOrder => {
            let edit = (!is_removed).then(|| read::<Edit>(item)).transpose()?;
            watch_order::take_edit(db, id()?, time(item), edit.as_ref())
        }
        Kept::Playlists if is_removed => playlists::drop_taken(db, key),
        Kept::Playlists => {
            #[derive(Deserialize)]
            struct List {
                name: String,
                #[serde(default)]
                items: Vec<playlists::Item>,
            }
            let list: List = read(item)?;
            playlists::take(db, key, &list.name, list.items, time(item))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newer_one_wins() {
        let at = |at: i64, deleted: bool| json!({ "at": at, "deleted": deleted });
        assert!(is_newer(&at(2, false), &at(1, false)));
        assert!(!is_newer(&at(1, true), &at(2, false)));
        assert!(is_newer(&at(1, true), &at(1, false)));
        assert!(!is_newer(&at(1, false), &at(1, true)));
        assert!(!is_newer(&at(1, true), &at(1, true)));
    }

    #[test]
    fn remembers_what_was_removed_for_a_while() {
        let present = vec![("1".to_owned(), 5000, json!({ "status": "CURRENT" }))];
        let removed = [("1", 4000), ("2", 9000), ("3", -REMEMBER)];
        let removed = removed.map(|(key, at)| (key.to_owned(), at)).into();
        let blob = Blob::new(present, removed, 9000);
        assert_eq!(blob.updated_at, 9000);
        assert_eq!(blob.items["1"]["status"], "CURRENT");
        assert_eq!(blob.items["2"], json!({ "at": 9000, "deleted": true }));
        assert!(!blob.items.contains_key("3"));
    }

    #[test]
    fn follows_playlists_and_orders_between_devices() {
        let (a, b) = (Db::in_memory(), Db::in_memory());
        let list = playlists::create(&a, "Rainy days", Vec::new()).unwrap();
        playlists::take(&b, &list.id, &list.name, list.items.clone(), list.at).unwrap();
        assert_eq!(playlists::all(&b), playlists::all(&a));
        playlists::delete(&a, &list.id).unwrap();
        // Later than its last change, for the others to follow.
        assert!(Kept::Playlists.removed(&a)[&list.id] > list.at);
        assert!(playlists::take(&b, "../x", "A", Vec::new(), 1).is_err());

        let edit = Edit {
            order: vec![2, 1],
            hidden: vec![3],
        };
        watch_order::take_edit(&b, 1, 5000, Some(&edit)).unwrap();
        assert_eq!(watch_order::edits(&b), [("1".to_owned(), 5000, edit)]);
        watch_order::take_edit(&b, 1, 6000, None).unwrap();
        assert!(watch_order::edits(&b).is_empty());
    }
}
