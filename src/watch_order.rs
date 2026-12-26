//! The order to watch a franchise in: its seasons, movies and specials, as
//! AniList links them.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::anilist::{Linked, Media, MediaId};
use crate::backend::Backend;
use crate::db::Db;
use crate::paths;
use crate::removed::{Kept, changed_after};
use crate::settings::TitleLanguage;
use crate::updates::VERSION;
use crate::util::{Error, Result};

/// The most anime a franchise is followed to.
const MAX: usize = 120;
const MAX_EXTRAS: usize = 40;
const MAX_LOOSE: usize = 100;

/// Links that stay within a story.
const WITHIN: [&str; 7] = [
    "PREQUEL",
    "SEQUEL",
    "PARENT",
    "SIDE_STORY",
    "SUMMARY",
    "COMPILATION",
    "CONTAINS",
];
/// Listed apart, and not followed: that way lies every Gundam.
const ASIDE: [&str; 2] = ["SPIN_OFF", "ALTERNATIVE"];
/// What AniList links many a franchise's movies with. Those are part of it,
/// but not followed: a crossover would bring in another franchise.
const LOOSE: [&str; 2] = ["OTHER", "CHARACTER"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    /// A season, movie or OVA of the story.
    Story,
    SideStory,
    Recap,
    SpinOff,
    /// Another version of it.
    Alternative,
}

impl Part {
    /// What it's called, if it isn't of the story itself.
    pub fn name(self) -> &'static str {
        match self {
            Self::Story => "",
            Self::SideStory => "Side story",
            Self::Recap => "Recap, skippable",
            Self::SpinOff => "Spin-off",
            Self::Alternative => "Another version",
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub media: Arc<Media>,
    pub part: Part,
    /// Nothing links it to the others: its release date says where it goes.
    pub is_by_date: bool,
    /// The links contradict each other here, so that's a guess.
    pub is_unsure: bool,
    /// The user doesn't want to see it.
    pub is_hidden: bool,
}

#[derive(Debug, Clone, Default)]
pub struct WatchOrder {
    /// The same from any of the franchise's anime: its smallest id.
    key: MediaId,
    pub story: Vec<Entry>,
    pub release: Vec<Entry>,
    pub extras: Vec<Entry>,
    /// There's more than what's here.
    pub is_partial: bool,
    /// The story's order is the user's own.
    pub is_edited: bool,
}

/// The user's own order, and what's hidden in it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Edit {
    pub order: Vec<MediaId>,
    pub hidden: Vec<MediaId>,
}

type Nodes = BTreeMap<MediaId, Linked>;

const EDITS: &str = "watch-order:";

/// When each edit was made, in milliseconds.
const CHANGED: &str = "sync:watch-order-at";

fn edit_key(key: MediaId) -> String {
    format!("{EDITS}{key}")
}

fn changed(db: &Db) -> BTreeMap<String, i64> {
    db.get_kv(CHANGED).unwrap_or_default()
}

/// The user's own orders by their franchise's key, with when they were made.
pub fn edits(db: &Db) -> Vec<(String, i64, Edit)> {
    let mut changed = changed(db);
    let known = changed.len();
    let edits = db.kv_entries::<Edit>(EDITS).into_iter();
    let edits = edits
        .map(|(key, edit)| {
            // One from before that was noted: from now on.
            let at = *changed
                .entry(key.clone())
                .or_insert_with(|| changed_after(0));
            (key, at, edit)
        })
        .collect();
    if changed.len() != known
        && let Err(e) = db.set_kv(CHANGED, &changed)
    {
        crate::log!("watch order: {e}");
    }
    edits
}

/// Takes one from another device; `None` for one that was removed there.
pub fn take_edit(db: &Db, key: MediaId, at: i64, edit: Option<&Edit>) -> Result<()> {
    let mut changed = changed(db);
    if let Some(edit) = edit {
        db.set_kv(&edit_key(key), edit)?;
        changed.insert(key.to_string(), at);
    } else {
        db.delete_kv(&edit_key(key))?;
        changed.remove(&key.to_string());
    }
    db.set_kv(CHANGED, &changed)
}

/// Finds the franchise of an anime and puts it in order.
pub fn find(backend: &Backend, id: MediaId, refresh: bool) -> Result<WatchOrder> {
    let fetch = |ids: &[MediaId]| backend.anilist.links(ids, refresh);
    let mut order = build(id, fetch)?;
    if let Some(edit) = backend.db.get_kv(&edit_key(order.key)) {
        apply(&mut order, &edit);
    }
    Ok(order)
}

/// Writes down the order that's found and the user's own, for a report that
/// it's wrong. Gives the file's folder.
pub fn save_report(backend: &Backend, id: MediaId, edit: &Edit, note: &str) -> Result<PathBuf> {
    let order = build(id, |ids| backend.anilist.links(ids, false))?;
    let folder = paths::data_dir().join("watch-order-reports");
    fs::create_dir_all(&folder)?;
    let now = Utc::now();
    let name = format!("{}-{}.json", order.key, now.format("%Y%m%d-%H%M%S"));
    let report = report(&order, id, edit, note, now);
    fs::write(folder.join(name), format!("{report:#}"))?;
    Ok(folder)
}

fn report(order: &WatchOrder, id: MediaId, edit: &Edit, note: &str, at: DateTime<Utc>) -> Value {
    const LONGEST_NOTE: usize = 4000;
    let line = |entry: &Entry| {
        json!({
            "id": entry.media.id,
            "title": entry.media.title(TitleLanguage::Romaji),
            "kind": match entry.part {
                Part::Story => "",
                Part::SideStory => "side",
                Part::Recap => "recap",
                Part::SpinOff | Part::Alternative => "extra",
            },
            "byDate": entry.is_by_date,
            "conflict": entry.is_unsure,
        })
    };
    let lines = |entries: &[Entry]| -> Vec<Value> { entries.iter().map(line).collect() };
    json!({
        "sabiko": VERSION,
        "at": at.to_rfc3339_opts(SecondsFormat::Secs, true),
        "key": order.key,
        "animeId": id,
        "note": note.trim().chars().take(LONGEST_NOTE).collect::<String>(),
        "story": lines(&order.story),
        "release": lines(&order.release),
        "edit": edit,
    })
}

impl WatchOrder {
    /// Keeps the user's own order; `None` goes back to the one that's found.
    pub fn save_edit(&self, db: &Db, edit: Option<&Edit>) -> Result<()> {
        let key = self.key.to_string();
        let mut changed = changed(db);
        let mut removed = Kept::WatchOrder.removed(db);
        let before = changed.remove(&key).max(removed.remove(&key));
        let at = changed_after(before.unwrap_or(0));
        match edit {
            Some(edit) => {
                db.set_kv(&edit_key(self.key), edit)?;
                changed.insert(key, at);
            }
            None => {
                db.delete_kv(&edit_key(self.key))?;
                removed.insert(key, at);
            }
        }
        db.set_kv(CHANGED, &changed)?;
        Kept::WatchOrder.set_removed(db, &removed)
    }
}

/// `fetch` gives what it can, and whether that's all.
fn build(
    root: MediaId,
    fetch: impl Fn(&[MediaId]) -> (HashMap<MediaId, Linked>, Result<()>),
) -> Result<WatchOrder> {
    let mut nodes = Nodes::new();
    let mut seen = HashSet::from([root]);
    let mut is_partial = false;
    let mut found = vec![root];
    while !found.is_empty() {
        let (got, result) = fetch(&found);
        let is_first = nodes.is_empty();
        nodes.extend(got);
        if let Err(e) = result {
            if !nodes.contains_key(&root) {
                return Err(e);
            }
            is_partial = true;
            break;
        }
        let mut next = Vec::new();
        for linked in found.iter().filter_map(|id| nodes.get(id)) {
            // From a movie that's only loosely linked: to its series.
            let has_story = linked.links.iter().any(|l| is(&WITHIN, &l.relation));
            let is_loose_movie = is_first && linked.media.is_movie() && !has_story;
            for link in &linked.links {
                let leads_on =
                    is(&WITHIN, &link.relation) || is_loose_movie && is(&LOOSE, &link.relation);
                if leads_on && seen.insert(link.id) {
                    next.push(link.id);
                }
            }
        }
        let room = MAX.saturating_sub(nodes.len());
        is_partial |= next.len() > room;
        next.truncate(room);
        found = next;
    }
    if !nodes.contains_key(&root) {
        return Err(Error::new("AniList doesn't know this anime."));
    }

    let links_of = |nodes: &Nodes, kinds: &[&str]| -> Vec<(MediaId, String)> {
        let links = nodes.values().flat_map(|n| &n.links);
        links
            .filter(|l| is(kinds, &l.relation) && !nodes.contains_key(&l.id))
            .map(|l| (l.id, l.relation.clone()))
            .collect()
    };
    let mut loose: Vec<MediaId> = Vec::new();
    for (id, _) in links_of(&nodes, &LOOSE) {
        if seen.insert(id) && loose.len() < MAX_LOOSE {
            loose.push(id);
        }
    }
    if !loose.is_empty() {
        let (got, result) = fetch(&loose);
        is_partial |= result.is_err();
        let movies = got.into_iter().filter(|(_, n)| n.media.is_movie());
        nodes.extend(movies.take(MAX.saturating_sub(nodes.len())));
    }

    let mut order = put_in_order(&nodes);
    order.is_partial = is_partial;
    let mut relations: BTreeMap<MediaId, String> = BTreeMap::new();
    for (id, relation) in links_of(&nodes, &ASIDE) {
        if relations.len() < MAX_EXTRAS {
            relations.entry(id).or_insert(relation);
        }
    }
    if !relations.is_empty() {
        let ids: Vec<_> = relations.keys().copied().collect();
        let (got, _) = fetch(&ids);
        order.extras = got
            .into_values()
            .map(|linked| {
                let part = if relations[&linked.media.id] == "SPIN_OFF" {
                    Part::SpinOff
                } else {
                    Part::Alternative
                };
                entry(&linked.media, part)
            })
            .collect();
        order.extras.sort_by_key(|e| released(&e.media));
    }
    Ok(order)
}

fn is(kinds: &[&str], relation: &str) -> bool {
    kinds.contains(&relation)
}

fn entry(media: &Arc<Media>, part: Part) -> Entry {
    Entry {
        media: Arc::clone(media),
        part,
        is_by_date: false,
        is_unsure: false,
        is_hidden: false,
    }
}

/// Sorts anime by when they came out, those it isn't known of last.
fn released(media: &Media) -> (i32, u32, u32, MediaId) {
    let date = &media.start_date;
    (
        date.year.unwrap_or(i32::MAX),
        date.month.unwrap_or(13),
        date.day.unwrap_or(32),
        media.id,
    )
}

/// What each anime of a franchise is.
fn parts(nodes: &Nodes) -> HashMap<MediaId, Part> {
    let (mut story, mut recaps, mut sides) = (HashSet::new(), HashSet::new(), HashSet::new());
    for (id, node) in nodes {
        let links = node.links.iter();
        for link in links.filter(|l| l.id != *id && nodes.contains_key(&l.id)) {
            match link.relation.as_str() {
                "PREQUEL" | "SEQUEL" => story.extend([*id, link.id]),
                "SUMMARY" | "COMPILATION" => _ = recaps.insert(link.id),
                "SIDE_STORY" => _ = sides.insert(link.id),
                "PARENT" => _ = sides.insert(*id),
                _ => {}
            }
        }
    }
    let part = |id| match id {
        id if story.contains(id) => Part::Story,
        id if recaps.contains(id) => Part::Recap,
        id if sides.contains(id) => Part::SideStory,
        _ => Part::Story,
    };
    nodes.keys().map(|id| (*id, part(id))).collect()
}

/// Which anime come right after which in the story.
fn followers(
    nodes: &Nodes,
    parts: &HashMap<MediaId, Part>,
) -> BTreeMap<MediaId, BTreeSet<MediaId>> {
    let mut after: BTreeMap<MediaId, BTreeSet<MediaId>> = BTreeMap::new();
    for (id, node) in nodes {
        for link in node.links.iter().filter(|l| l.id != *id) {
            let Some(part) = parts.get(&link.id) else {
                continue;
            };
            let (first, second) = match link.relation.as_str() {
                "SEQUEL" => (*id, link.id),
                "PREQUEL" => (link.id, *id),
                // One with prequels or sequels of its own goes by those.
                "SIDE_STORY" if *part == Part::SideStory => (*id, link.id),
                "PARENT" if parts[id] == Part::SideStory => (link.id, *id),
                "SUMMARY" | "COMPILATION" if *part == Part::Recap => (*id, link.id),
                _ => continue,
            };
            after.entry(first).or_default().insert(second);
        }
    }
    after
}

fn put_in_order(nodes: &Nodes) -> WatchOrder {
    let parts = parts(nodes);
    let after = followers(nodes, &parts);
    let mut waits_for: BTreeMap<MediaId, usize> = nodes.keys().map(|id| (*id, 0)).collect();
    for second in after.values().flatten() {
        *waits_for.entry(*second).or_default() += 1;
    }
    let is_linked = |id: &MediaId| after.contains_key(id) || after.values().any(|s| s.contains(id));

    let mut story = Vec::new();
    while !waits_for.is_empty() {
        let earliest = |ids: &mut dyn Iterator<Item = &MediaId>| {
            ids.min_by_key(|id| released(&nodes[id].media)).copied()
        };
        let free = earliest(&mut waits_for.iter().filter(|(_, n)| **n == 0).map(|(id, _)| id));
        // Links that go round in a circle: the earliest released goes first.
        let Some(id) = free.or_else(|| earliest(&mut waits_for.keys())) else {
            break;
        };
        waits_for.remove(&id);
        for next in after.get(&id).into_iter().flatten() {
            if let Some(n) = waits_for.get_mut(next) {
                *n = n.saturating_sub(1);
            }
        }
        story.push(Entry {
            is_by_date: nodes.len() > 1 && !is_linked(&id),
            is_unsure: free.is_none(),
            ..entry(&nodes[&id].media, parts[&id])
        });
    }

    let all = nodes.values().map(|n| entry(&n.media, parts[&n.media.id]));
    let mut release: Vec<Entry> = all.collect();
    release.sort_by_key(|e| released(&e.media));
    WatchOrder {
        key: nodes.keys().next().copied().unwrap_or_default(),
        story,
        release,
        ..WatchOrder::default()
    }
}

/// Puts the story in the user's order. What came out since goes after what
/// it would have come after.
fn apply(order: &mut WatchOrder, edit: &Edit) {
    if *edit == Edit::default() {
        return;
    }
    order.is_edited = true;
    let found: Vec<MediaId> = order.story.iter().map(|e| e.media.id).collect();
    let mut wanted: Vec<MediaId> = Vec::new();
    for id in &edit.order {
        if found.contains(id) && !wanted.contains(id) {
            wanted.push(*id);
        }
    }
    for (index, id) in found.iter().enumerate() {
        if !wanted.contains(id) {
            let before = index.checked_sub(1).map(|i| found[i]);
            let at = before.and_then(|b| wanted.iter().position(|id| *id == b));
            wanted.insert(at.map_or(0, |at| at + 1), *id);
        }
    }
    let place = |e: &Entry| wanted.iter().position(|id| *id == e.media.id);
    order.story.sort_by_key(place);
    for entry in order.story.iter_mut().chain(&mut order.release) {
        entry.is_hidden = edit.hidden.contains(&entry.media.id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anilist::Link;

    fn node(id: MediaId, year: i32, format: &str, links: &[(MediaId, &str)]) -> Linked {
        let mut media = Media {
            id,
            format: format.to_owned(),
            ..Media::default()
        };
        media.start_date.year = Some(year);
        let link = |(id, relation): &(MediaId, &str)| Link {
            id: *id,
            relation: (*relation).to_owned(),
        };
        Linked {
            media: Arc::new(media),
            links: links.iter().map(link).collect(),
        }
    }

    fn order_from(root: MediaId, all: &[Linked]) -> WatchOrder {
        let fetch = |ids: &[MediaId]| {
            let wanted = all.iter().filter(|n| ids.contains(&n.media.id));
            (wanted.map(|n| (n.media.id, n.clone())).collect(), Ok(()))
        };
        build(root, fetch).unwrap()
    }

    #[test]
    fn reports_the_order_found_and_the_users_own() {
        let all = [
            node(1, 2000, "TV", &[(2, "SEQUEL")]),
            node(2, 2002, "TV", &[(1, "PREQUEL")]),
        ];
        let edit = Edit {
            order: vec![2, 1],
            hidden: vec![1],
        };
        let at = DateTime::from_timestamp(0, 0).unwrap();
        let report = report(&order_from(2, &all), 2, &edit, " Wrong ", at);
        assert_eq!(report["key"], 1);
        assert_eq!(report["at"], "1970-01-01T00:00:00Z");
        assert_eq!(report["note"], "Wrong");
        assert_eq!(report["story"][1]["id"], 2);
        assert_eq!(report["edit"]["order"], json!([2, 1]));
    }

    fn ids(entries: &[Entry]) -> Vec<MediaId> {
        entries.iter().map(|e| e.media.id).collect()
    }

    #[test]
    fn goes_by_the_story() {
        // A prequel that came out last, a recap, a side story, a movie with
        // only a loose link, and a spin-off.
        let all = [
            node(
                1,
                2000,
                "TV",
                &[(2, "SEQUEL"), (3, "SUMMARY"), (5, "OTHER")],
            ),
            node(
                2,
                2002,
                "TV",
                &[(1, "PREQUEL"), (6, "SIDE_STORY"), (7, "SPIN_OFF")],
            ),
            node(3, 2001, "MOVIE", &[(1, "PARENT")]),
            node(4, 2010, "MOVIE", &[(1, "SEQUEL")]),
            node(5, 2005, "MOVIE", &[(1, "OTHER")]),
            node(6, 2003, "OVA", &[(2, "PARENT")]),
            node(7, 2004, "TV", &[]),
        ];
        let mut linked = all.clone();
        linked[0].links.push(Link {
            id: 4,
            relation: "PREQUEL".to_owned(),
        });
        let order = order_from(2, &linked);
        assert_eq!(ids(&order.story), [5, 4, 1, 3, 2, 6]);
        assert_eq!(ids(&order.release), [1, 3, 2, 6, 5, 4]);
        assert_eq!(ids(&order.extras), [7]);
        assert_eq!(order.story[3].part, Part::Recap);
        assert_eq!(order.story[5].part, Part::SideStory);
        assert!(order.story[0].is_by_date);
    }

    #[test]
    fn survives_links_in_a_circle() {
        let all = [
            node(1, 2000, "TV", &[(2, "SEQUEL")]),
            node(2, 2001, "TV", &[(1, "SEQUEL")]),
        ];
        let order = order_from(1, &all);
        assert_eq!(ids(&order.story), [1, 2]);
        assert!(order.story[0].is_unsure);
    }

    #[test]
    fn keeps_the_users_order() {
        let all = [
            node(1, 2000, "TV", &[(2, "SEQUEL")]),
            node(2, 2001, "TV", &[(3, "SEQUEL")]),
            node(3, 2002, "TV", &[]),
        ];
        let mut order = order_from(1, &all);
        let edit = Edit {
            order: vec![2, 1],
            hidden: vec![1],
        };
        apply(&mut order, &edit);
        assert_eq!(ids(&order.story), [2, 3, 1]);
        assert!(order.story[2].is_hidden && order.release[0].is_hidden);
    }
}
