//! How watching an episode changes the list.

use chrono::{Datelike, Local};

use super::types::{EntryUpdate, FuzzyDate, ListEntry, MediaId, Status};

pub fn today() -> FuzzyDate {
    let now = Local::now();
    FuzzyDate {
        year: Some(now.year()),
        month: Some(now.month()),
        day: Some(now.day()),
    }
}

/// The update for having finished `episode` of an anime with `total` episodes
/// (0 when unknown), given its list entry; `None` when nothing changes.
///
/// Progress only moves forward, except that finishing an episode of a
/// completed anime starts a rewatch from there:
///
/// - not on the list, planned, paused or dropped: watching
/// - completed, before the last episode: rewatching
/// - reaching the last episode: completed (a rewatch is counted)
pub fn finished_episode(
    entry: Option<&ListEntry>,
    media_id: MediaId,
    episode: i32,
    total: i32,
    today: FuzzyDate,
) -> Option<EntryUpdate> {
    if episode <= 0 {
        return None;
    }
    let (mut status, mut progress) = (Status::Current, episode);
    if let Some(entry) = entry {
        match entry.status {
            Status::Completed if total == 0 || episode >= total => return None,
            Status::Completed => status = Status::Repeating,
            Status::Planning => progress = episode.max(entry.progress),
            _ if episode <= entry.progress => return None,
            Status::Repeating => status = Status::Repeating,
            Status::Current | Status::Paused | Status::Dropped => {}
        }
    }
    let mut update = EntryUpdate {
        media_id,
        started_at: needs_start_date(entry).then_some(today),
        ..EntryUpdate::default()
    };
    if total > 0 && progress >= total {
        progress = total;
        if status == Status::Repeating {
            update.repeat = entry.map(|e| e.repeat + 1);
        }
        status = Status::Completed;
        if entry.is_none_or(|e| e.completed_at.year.is_none()) {
            update.completed_at = Some(today);
        }
    }
    update.status = Some(status);
    update.progress = Some(progress);
    Some(update)
}

/// The update for having started to play an anime: one that isn't on the
/// list, or is planned, paused or dropped, is now being watched.
pub fn started_watching(
    entry: Option<&ListEntry>,
    media_id: MediaId,
    today: FuzzyDate,
) -> Option<EntryUpdate> {
    if entry.is_some_and(|e| e.status.is_watching() || e.status == Status::Completed) {
        return None;
    }
    Some(EntryUpdate {
        media_id,
        status: Some(Status::Current),
        started_at: needs_start_date(entry).then_some(today),
        ..EntryUpdate::default()
    })
}

/// Progress without a start date means it started on an unknown day.
fn needs_start_date(entry: Option<&ListEntry>) -> bool {
    entry.is_none_or(|e| {
        e.started_at.year.is_none() && (e.status == Status::Planning || e.progress == 0)
    })
}

/// A change that came from watching, without what would take the entry back
/// from where AniList has it now: finishing episode 5 mustn't undo finishing
/// the show on another device. `None` when nothing is left to send.
pub fn without_stale(mut update: EntryUpdate, current: Option<&ListEntry>) -> Option<EntryUpdate> {
    let Some(current) = current else {
        return Some(update).filter(|u| !u.is_empty());
    };
    let is_seen = current.status.is_watching() || current.status == Status::Completed;
    let is_stale = match update.progress {
        Some(progress) => {
            let starts_rewatch =
                update.status == Some(Status::Repeating) && current.status == Status::Completed;
            let counts_rewatch = update.repeat.is_some_and(|n| n > current.repeat);
            progress <= current.progress && !starts_rewatch && !counts_rewatch
        }
        None => update.status == Some(Status::Current) && is_seen,
    };
    if is_stale {
        update = EntryUpdate {
            media_id: update.media_id,
            score: update.score,
            ..EntryUpdate::default()
        };
    }
    if current.status == Status::Repeating {
        // It was begun again elsewhere.
        match update.status {
            Some(Status::Current) => update.status = None,
            Some(Status::Completed) => update.repeat = Some(current.repeat + 1),
            _ => {}
        }
    }
    let is_unknown = |date: &FuzzyDate| date.year.is_none();
    let unless_known = |date: Option<FuzzyDate>, known| date.filter(|_| is_unknown(known));
    update.started_at = unless_known(update.started_at, &current.started_at);
    update.completed_at = unless_known(update.completed_at, &current.completed_at);
    Some(update).filter(|u| !u.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;

    const TODAY: FuzzyDate = FuzzyDate {
        year: Some(2026),
        month: Some(12),
        day: Some(26),
    };

    fn entry(status: Status, progress: i32) -> ListEntry {
        ListEntry {
            status,
            progress,
            ..ListEntry::default()
        }
    }

    fn finish(entry: Option<&ListEntry>, episode: i32, total: i32) -> Option<(Status, i32)> {
        finished_episode(entry, 1, episode, total, TODAY)
            .map(|u| (u.status.unwrap(), u.progress.unwrap()))
    }

    #[test]
    fn progress_moves_forward() {
        use Status::{Completed, Current, Dropped, Planning, Repeating};
        assert_eq!(finish(None, 1, 12), Some((Current, 1)));
        assert_eq!(finish(None, 0, 12), None);
        assert_eq!(finish(Some(&entry(Current, 5)), 5, 12), None);
        assert_eq!(finish(Some(&entry(Dropped, 5)), 6, 12), Some((Current, 6)));
        assert_eq!(finish(Some(&entry(Planning, 3)), 1, 12), Some((Current, 3)));
        assert_eq!(
            finish(Some(&entry(Current, 11)), 12, 12),
            Some((Completed, 12))
        );
        assert_eq!(finish(Some(&entry(Completed, 12)), 12, 12), None);
        assert_eq!(
            finish(Some(&entry(Completed, 12)), 2, 12),
            Some((Repeating, 2))
        );
    }

    #[test]
    fn finishing_a_rewatch_counts_it() {
        let update = finished_episode(Some(&entry(Status::Repeating, 11)), 1, 12, 12, TODAY);
        assert_eq!(update.unwrap().repeat, Some(1));
    }

    #[test]
    fn dates_are_filled_in_once() {
        let first = finished_episode(None, 1, 1, 1, TODAY).unwrap();
        assert_eq!(
            (first.started_at, first.completed_at),
            (Some(TODAY), Some(TODAY))
        );
        let midway = finished_episode(Some(&entry(Status::Current, 4)), 1, 5, 12, TODAY);
        assert_eq!(midway.unwrap().started_at, None);
    }

    #[test]
    fn starting_only_changes_what_isnt_being_watched() {
        assert!(started_watching(None, 1, TODAY).is_some());
        assert!(started_watching(Some(&entry(Status::Paused, 2)), 1, TODAY).is_some());
        assert!(started_watching(Some(&entry(Status::Completed, 12)), 1, TODAY).is_none());
    }

    #[test]
    fn offline_changes_never_take_progress_back() {
        let update = EntryUpdate {
            media_id: 1,
            status: Some(Status::Current),
            progress: Some(5),
            score: Some(80.0),
            ..EntryUpdate::default()
        };
        let trimmed = without_stale(update.clone(), Some(&entry(Status::Completed, 12))).unwrap();
        assert_eq!(
            (trimmed.progress, trimmed.status, trimmed.score),
            (None, None, Some(80.0))
        );
        let behind = without_stale(update.clone(), Some(&entry(Status::Current, 4)));
        assert_eq!(behind, Some(update));
    }
    #[test]
    fn watching_never_takes_another_devices_entry_back() {
        let watched = |status, progress, repeat| EntryUpdate {
            media_id: 1,
            status: Some(status),
            progress,
            repeat,
            ..EntryUpdate::default()
        };
        use Status::{Completed, Current, Paused, Repeating};
        let started = watched(Current, None, None);
        assert_eq!(
            without_stale(started.clone(), Some(&entry(Completed, 12))),
            None
        );
        assert_eq!(
            without_stale(started.clone(), Some(&entry(Paused, 3))),
            Some(started)
        );
        // All of it was watched again since.
        let again = watched(Completed, Some(12), Some(1));
        let sent = without_stale(again.clone(), Some(&entry(Completed, 12)));
        assert_eq!(sent, Some(again.clone()));
        let counted = ListEntry {
            repeat: 1,
            ..entry(Completed, 12)
        };
        assert_eq!(without_stale(again, Some(&counted)), None);

        let rewatched = ListEntry {
            repeat: 2,
            ..entry(Repeating, 3)
        };
        let next = without_stale(watched(Current, Some(4), None), Some(&rewatched)).unwrap();
        assert_eq!((next.status, next.progress), (None, Some(4)));
        let last = without_stale(watched(Completed, Some(12), None), Some(&rewatched)).unwrap();
        assert_eq!(last.repeat, Some(3));
    }

    #[test]
    fn known_dates_stay() {
        let first = finished_episode(None, 1, 1, 12, TODAY).unwrap();
        let known = ListEntry {
            started_at: FuzzyDate {
                year: Some(2020),
                ..FuzzyDate::default()
            },
            ..entry(Status::Current, 0)
        };
        assert_eq!(without_stale(first, Some(&known)).unwrap().started_at, None);
    }
}
