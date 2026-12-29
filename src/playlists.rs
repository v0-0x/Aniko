//! Playlists: a name, and episodes in the order the user put them, each with
//! how it plays. Kept like the Electron Aniko's.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::anilist::MediaId;
use crate::db::Db;
use crate::library::Moves;
use crate::online::Via;
use crate::player::Play;
use crate::removed::{Kept, changed_after};
use crate::settings::StreamMode;
use crate::util::{Error, Result};

const PREFIX: &str = "playlist:";
const MAX_ITEMS: usize = 1000;
const MAX_NAME: usize = 100;

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Playlist {
    pub id: String,
    pub name: String,
    pub items: Vec<Item>,
    /// When it last changed, in milliseconds.
    pub at: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Item {
    pub media_id: MediaId,
    pub episode: i32,
    /// The anime's.
    pub title: String,
    #[serde(default)]
    pub image: String,
    play: How,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
enum How {
    Local {
        path: PathBuf,
    },
    Stream {
        provider: String,
        #[serde(default)]
        dub: bool,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        server: String,
    },
}

impl Item {
    pub fn local(id: MediaId, episode: i32, title: &str, image: &str, path: &Path) -> Self {
        Self {
            media_id: id,
            episode,
            title: title.to_owned(),
            image: image.to_owned(),
            play: How::Local {
                path: path.to_owned(),
            },
        }
    }

    pub fn online(id: MediaId, episode: i32, title: &str, image: &str, via: &Via) -> Self {
        Self {
            media_id: id,
            episode,
            title: title.to_owned(),
            image: image.to_owned(),
            play: How::Stream {
                provider: via.provider.clone(),
                dub: via.mode == StreamMode::Dub,
                server: String::new(),
            },
        }
    }

    pub fn to_play(&self) -> Play {
        match &self.play {
            How::Local { path } if path.is_file() => Play::File(path.clone()),
            // Renamed or gone: it may be there under another name, or online.
            How::Local { .. } => Play::Episode(self.media_id, self.episode),
            How::Stream { provider, dub, .. } => {
                let mode = if *dub {
                    StreamMode::Dub
                } else {
                    StreamMode::Sub
                };
                let provider = provider.clone();
                Play::Online(self.media_id, self.episode, Via { provider, mode })
            }
        }
    }
}

/// Every playlist, by name.
pub fn all(db: &Db) -> Vec<Playlist> {
    let mut all: Vec<Playlist> = db.kv_with_prefix(PREFIX);
    all.sort_by_cached_key(|list| (list.name.to_lowercase(), list.id.clone()));
    all
}

pub fn create(db: &Db, name: &str, items: Vec<Item>) -> Result<Playlist> {
    let mut id = [0; 8];
    getrandom::fill(&mut id).map_err(|e| Error::new(e.to_string()))?;
    let list = Playlist {
        id: id.iter().map(|byte| format!("{byte:02x}")).collect(),
        name: clean_name(name)?,
        items,
        at: 0,
    };
    save(db, list)
}

pub fn rename(db: &Db, id: &str, name: &str) -> Result<Playlist> {
    let name = clean_name(name)?;
    change(db, id, |list| list.name = name)
}

/// Puts episodes at a playlist's end.
pub fn add(db: &Db, id: &str, items: Vec<Item>) -> Result<Playlist> {
    change(db, id, |list| list.items.extend(items))
}

pub fn remove(db: &Db, id: &str, index: usize) -> Result<Playlist> {
    change(db, id, |list| {
        if index < list.items.len() {
            list.items.remove(index);
        }
    })
}

/// Puts an episode where another is; that and those between shift.
pub fn move_item(db: &Db, id: &str, from: usize, to: usize) -> Result<Playlist> {
    change(db, id, |list| {
        if from.max(to) < list.items.len() {
            let item = list.items.remove(from);
            list.items.insert(to, item);
        }
    })
}

pub fn delete(db: &Db, id: &str) -> Result<()> {
    let key = format!("{PREFIX}{id}");
    let at = db.get_kv::<Playlist>(&key).map_or(0, |list| list.at);
    db.delete_kv(&key)?;
    Kept::Playlists.note_removed(db, id, changed_after(at))
}

/// Takes one from another device, as it was changed there.
pub fn take(db: &Db, id: &str, name: &str, items: Vec<Item>, at: i64) -> Result<()> {
    let is_odd = |c: char| !(c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-');
    if id.is_empty() || id.len() > 64 || id.contains(is_odd) || items.len() > MAX_ITEMS {
        return Err(Error::new("that isn't a playlist"));
    }
    let list = Playlist {
        id: id.to_owned(),
        name: clean_name(name)?,
        items,
        at,
    };
    db.set_kv(&format!("{PREFIX}{id}"), &list)
}

/// Has the episodes know where their files are now. That's no change to tell
/// other devices of: they don't have these files.
pub fn follow(db: &Db, moves: &Moves) -> Result<()> {
    for mut list in all(db) {
        let mut has_changed = false;
        for item in &mut list.items {
            if let How::Local { path } = &mut item.play
                && let Some(to) = moves.of(path)
            {
                *path = to;
                has_changed = true;
            }
        }
        if has_changed {
            db.set_kv(&format!("{PREFIX}{}", list.id), &list)?;
        }
    }
    Ok(())
}

/// Forgets one that was removed on another device.
pub fn drop_taken(db: &Db, id: &str) -> Result<()> {
    db.delete_kv(&format!("{PREFIX}{id}"))
}

fn change(db: &Db, id: &str, change: impl FnOnce(&mut Playlist)) -> Result<Playlist> {
    let mut list = db
        .get_kv(&format!("{PREFIX}{id}"))
        .ok_or_else(|| Error::new("That playlist isn't there any more."))?;
    change(&mut list);
    save(db, list)
}

fn save(db: &Db, mut list: Playlist) -> Result<Playlist> {
    if list.items.len() > MAX_ITEMS {
        return Err(Error(format!(
            "A playlist holds {MAX_ITEMS} episodes at most."
        )));
    }
    list.at = changed_after(list.at);
    db.set_kv(&format!("{PREFIX}{}", list.id), &list)?;
    Ok(list)
}

fn clean_name(name: &str) -> Result<String> {
    let name = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if name.is_empty() || name.chars().count() > MAX_NAME {
        return Err(Error(format!(
            "A playlist's name has 1 to {MAX_NAME} letters."
        )));
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_episodes_in_order() {
        let db = Db::in_memory();
        let item = |episode| Item::local(1, episode, "A", "", Path::new("/gone.mkv"));
        let list = create(&db, "  Rainy   days ", vec![item(1), item(2)]).unwrap();
        assert_eq!(list.name, "Rainy days");
        add(&db, &list.id, vec![item(3)]).unwrap();
        let list = move_item(&db, &list.id, 2, 0).unwrap();
        let episodes = |list: &Playlist| list.items.iter().map(|i| i.episode).collect::<Vec<_>>();
        assert_eq!(episodes(&list), [3, 1, 2]);
        let list = remove(&db, &list.id, 1).unwrap();
        assert_eq!(episodes(&list), [3, 2]);
        assert_eq!(all(&db).len(), 1);
        assert_eq!(list.items[0].to_play(), Play::Episode(1, 3));
        delete(&db, &list.id).unwrap();
        assert!(all(&db).is_empty());
        assert!(create(&db, " ", Vec::new()).is_err());
    }

    #[test]
    fn follows_files_that_move() {
        let db = Db::in_memory();
        let [from, to] = ["/a/1.mkv", "/b/1.mkv"].map(PathBuf::from);
        let item = |path: &Path| Item::local(1, 1, "A", "", path);
        let items = vec![item(&from), item(Path::new("/a/2.mkv"))];
        let list = create(&db, "A", items).unwrap();
        follow(&db, &Moves::new([(from, to.clone())].into_iter())).unwrap();
        let now = &all(&db)[0];
        let items = vec![item(&to), item(Path::new("/a/2.mkv"))];
        assert_eq!((&now.items, now.at), (&items, list.at));
    }

    #[test]
    fn reads_anikos() {
        let raw = r#"{"id":"0a","name":"B","at":5,"items":[{"mediaId":7,"episode":2,"title":"T",
            "play":{"kind":"stream","provider":"ani-cli","dub":true}}]}"#;
        let list: Playlist = serde_json::from_str(raw).unwrap();
        assert!(
            matches!(&list.items[0].to_play(), Play::Online(7, 2, via) if via.mode == StreamMode::Dub)
        );
    }
}
