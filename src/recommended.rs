//! "Because you watched X": AniList's recommendations for something on the
//! user's list, another one each time.

use std::cmp::Reverse;
use std::collections::HashSet;
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::anilist::{Collection, ListEntry, Media, MediaId, Status};
use crate::backend::Backend;

/// The row for the next time.
const NEXT: &str = "recommended";
const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 3600);

/// How many there have to be for a row.
const FEWEST: usize = 4;
/// How many anime are asked about for one row.
const TRIES: usize = 4;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Recommended {
    /// What they're recommended for.
    pub because: Arc<Media>,
    pub media: Vec<Arc<Media>>,
    /// Which of the user's anime comes after that one.
    next: usize,
}

/// The row that was kept for now, or a new one; `None` if there's nothing to
/// recommend.
pub fn row(backend: &Backend) -> Option<Recommended> {
    let list = backend.anilist.list();
    let kept: Option<Recommended> = backend.db.cached(NEXT);
    let still_fits = |mut row: Recommended| {
        // The list may be another by now.
        list.find(row.because.id)?;
        row.media = not_listed(row.media.iter(), &list, hides_adult(backend));
        (row.media.len() >= FEWEST).then_some(row)
    };
    kept.and_then(still_fits).or_else(|| find(backend, 0))
}

/// Finds the row for the next time ahead.
pub fn prepare(backend: &Backend, shown: &Recommended) {
    if let Some(next) = find(backend, shown.next) {
        backend.db.cache(NEXT, &next, KEPT_FOR);
    }
}

fn hides_adult(backend: &Backend) -> bool {
    backend.settings().ui.hide_adult
}

fn find(backend: &Backend, start: usize) -> Option<Recommended> {
    let list = backend.anilist.list();
    let seeds = seeds(&list);
    (0..TRIES.min(seeds.len())).find_map(|n| {
        let at = (start + n) % seeds.len();
        let media = backend.anilist.details(seeds[at].media_id, false).ok()?;
        let all = media.recommendations.nodes.iter();
        let all = all.filter_map(|node| node.media_recommendation.as_ref());
        let found = not_listed(all, &list, hides_adult(backend));
        (found.len() >= FEWEST).then(|| Recommended {
            because: Arc::clone(&seeds[at].media),
            media: found,
            next: (at + 1) % seeds.len(),
        })
    })
}

/// What was finished or is being watched, the last touched first.
fn seeds(list: &Collection) -> Vec<&ListEntry> {
    let is_seen = |e: &&ListEntry| e.status == Status::Completed || e.status.is_watching();
    let mut seeds: Vec<_> = list.entries().iter().filter(is_seen).collect();
    seeds.sort_by_key(|e| Reverse(e.updated_at));
    seeds
}

fn not_listed<'a>(
    media: impl Iterator<Item = &'a Arc<Media>>,
    list: &Collection,
    hides_adult: bool,
) -> Vec<Arc<Media>> {
    let mut seen: HashSet<MediaId> = HashSet::new();
    media
        .filter(|media| !(hides_adult && media.is_adult))
        .filter(|media| list.find(media.id).is_none() && seen.insert(media.id))
        .cloned()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(id: MediaId, status: Status, updated_at: i64) -> ListEntry {
        ListEntry {
            media_id: id,
            status,
            updated_at,
            media: Arc::new(Media {
                id,
                ..Media::default()
            }),
            ..ListEntry::default()
        }
    }

    #[test]
    fn recommends_what_isnt_listed() {
        let list = Collection::new([
            entry(1, Status::Completed, 5),
            entry(2, Status::Planning, 9),
            entry(3, Status::Current, 7),
        ]);
        let ids: Vec<_> = seeds(&list).iter().map(|e| e.media_id).collect();
        assert_eq!(ids, [3, 1]);
        let media = [2, 4, 4, 5].map(|id| entry(id, Status::Current, 0).media);
        let mut adult = Media::clone(&media[3]);
        adult.is_adult = true;
        let media = [&media[0], &media[1], &media[2], &Arc::new(adult)];
        let found = not_listed(media.into_iter(), &list, true);
        assert_eq!(found.iter().map(|m| m.id).collect::<Vec<_>>(), [4]);
        assert_eq!(not_listed(media.into_iter(), &list, false).len(), 2);
    }
}
