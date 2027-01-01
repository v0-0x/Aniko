//! How far every episode was watched, so each resumes where it was left.

use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::{Row, ToSql, params};
use serde::{Deserialize, Serialize};

use crate::anilist::MediaId;
use crate::db::Db;
use crate::util::{Result, unix_now};

/// Watching less than this isn't remembered: opening an episode by accident
/// mustn't lose the place it was left at.
const MIN_POSITION: f64 = 5.0;

/// The part of an episode after which it counts as watched.
const FINISHED: f64 = 0.85;

/// How far the clock of another computer may be ahead of this one's: what it
/// watched later than that would stay over everything watched here.
const MAX_AHEAD: i64 = 5 * 60;

/// Up to when what was watched is cleared.
const CLEARED: &str = "history:cleared";

/// Where a file was played from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    Local,
    Online,
}

impl Source {
    /// The name the database has for it, which is Aniko's.
    fn as_str(self) -> &'static str {
        match self {
            Self::Local => "local",
            Self::Online => "anicli",
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Watched {
    pub media_id: MediaId,
    pub episode: i32,
    /// Seconds, like `duration`.
    pub position: f64,
    pub duration: f64,
    pub updated_at: i64,
}

impl Watched {
    /// How much of it was watched, 0 to 1.
    pub fn share(&self) -> f64 {
        if self.duration > 0.0 {
            (self.position / self.duration).min(1.0)
        } else {
            0.0
        }
    }

    /// Where to go on; 0 for an episode that's finished or barely started.
    pub fn resume_at(&self) -> f64 {
        let at_the_end =
            self.duration > 0.0 && (self.share() > 0.95 || self.duration - self.position < 30.0);
        if self.position < MIN_POSITION || at_the_end {
            0.0
        } else {
            self.position
        }
    }
}

/// The same as other computers know it, and what it was played from.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Entry {
    pub media_id: MediaId,
    pub episode: i32,
    pub position: f64,
    pub duration: f64,
    pub source: String,
    pub updated_at: i64,
    /// Goes up with everything that's stored where it's from.
    pub seq: i64,
}

impl Entry {
    /// Whether it was watched to its end, or nearly.
    pub fn is_finished(&self) -> bool {
        self.duration > 0.0 && self.position / self.duration >= FINISHED
    }

    fn is_possible(&self) -> bool {
        self.media_id > 0
            && self.episode >= 0
            && self.updated_at > 0
            && self.position >= 0.0
            && self.duration >= 0.0
    }
}

pub struct History {
    db: Arc<Db>,
}

impl History {
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    pub fn save(
        &self,
        (media_id, episode): (MediaId, i32),
        position: f64,
        duration: f64,
        source: Source,
    ) -> Result<Option<Entry>> {
        if media_id == 0 || position < MIN_POSITION {
            return Ok(None);
        }
        self.db.conn().execute(
            "INSERT INTO watch_history(media_id, episode, position, duration, source, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(media_id, episode) DO UPDATE SET
                 position = excluded.position,
                 duration = CASE WHEN excluded.duration > 0 THEN excluded.duration
                                 ELSE watch_history.duration END,
                 source = excluded.source,
                 updated_at = excluded.updated_at",
            params![
                media_id,
                episode,
                position,
                duration,
                source.as_str(),
                unix_now()
            ],
        )?;
        let saved = self.entries(
            "WHERE media_id = ?1 AND episode = ?2",
            &[&media_id, &episode],
        );
        Ok(saved.into_iter().next())
    }

    /// The same for what was watched at `time`, unless something newer is
    /// known.
    pub fn save_late(
        &self,
        (media_id, episode): (MediaId, i32),
        position: f64,
        duration: f64,
        source: Source,
        time: i64,
    ) -> Result<Option<Entry>> {
        if position < MIN_POSITION {
            return Ok(None);
        }
        let entry = Entry {
            media_id,
            episode,
            position,
            duration,
            source: source.as_str().to_owned(),
            updated_at: time,
            ..Entry::default()
        };
        Ok(self.merge(vec![entry])?.pop())
    }

    /// Up to `limit` stored after what had this number, in the order they
    /// were.
    pub fn after(&self, seq: i64, limit: i64) -> Vec<Entry> {
        self.entries("WHERE seq > ?1 ORDER BY seq LIMIT ?2", &[&seq, &limit])
    }

    /// The same by when they were watched.
    pub fn since(&self, time: i64, limit: i64) -> Vec<Entry> {
        let condition = "WHERE updated_at > ?1 ORDER BY updated_at LIMIT ?2";
        self.entries(condition, &[&time, &limit])
    }

    /// Those stored last.
    pub fn latest(&self, limit: i64) -> Vec<Entry> {
        self.entries("ORDER BY seq DESC LIMIT ?1", &[&limit])
    }

    /// Takes what was watched on another computer where it's newer than here
    /// and than when this was cleared, and returns that.
    pub fn merge(&self, entries: Vec<Entry>) -> Result<Vec<Entry>> {
        let latest = unix_now() + MAX_AHEAD;
        let cleared: i64 = self.db.get_kv(CLEARED).unwrap_or(0);
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        let mut taken = Vec::new();
        let is_wanted = |entry: &Entry| entry.is_possible() && entry.updated_at > cleared;
        for mut entry in entries.into_iter().filter(is_wanted) {
            entry.updated_at = entry.updated_at.min(latest);
            let changed = tx
                .prepare_cached(
                    "INSERT INTO watch_history(media_id, episode, position, duration, source,
                                               updated_at)
                     VALUES(?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(media_id, episode) DO UPDATE SET
                         position = excluded.position, duration = excluded.duration,
                         source = excluded.source, updated_at = excluded.updated_at
                     WHERE excluded.updated_at > watch_history.updated_at",
                )?
                .execute(params![
                    entry.media_id,
                    entry.episode,
                    entry.position,
                    entry.duration,
                    entry.source,
                    entry.updated_at
                ])?;
            if changed > 0 {
                taken.push(entry);
            }
        }
        tx.commit()?;
        Ok(taken)
    }

    fn entries(&self, condition: &str, values: &[&dyn ToSql]) -> Vec<Entry> {
        let sql = format!(
            "SELECT media_id, episode, position, duration, source, updated_at, seq
             FROM watch_history {condition}"
        );
        let conn = self.db.conn();
        let rows = conn
            .prepare_cached(&sql)
            .and_then(|mut stmt| stmt.query_map(values, read_entry)?.collect());
        rows.unwrap_or_else(|e| {
            crate::log!("history: {e}");
            Vec::new()
        })
    }

    /// Everything watched of an anime, by episode.
    pub fn of(&self, id: MediaId) -> HashMap<i32, Watched> {
        self.query("WHERE media_id = ?1", id)
            .into_iter()
            .map(|w| (w.episode, w))
            .collect()
    }

    /// Everything watched, the latest first.
    pub fn all(&self) -> Vec<Watched> {
        self.query("WHERE ?1 = 0 ORDER BY updated_at DESC", 0)
    }

    /// Forgets everything watched. Other computers still have it, and don't
    /// bring it back.
    pub fn clear(&self) -> Result<()> {
        // Some of it may be from one whose clock is ahead.
        let latest = self.all().first().map_or(0, |watched| watched.updated_at);
        self.db.set_kv(CLEARED, &latest.max(unix_now()))?;
        self.db.conn().execute("DELETE FROM watch_history", [])?;
        Ok(())
    }

    fn query(&self, condition: &str, id: MediaId) -> Vec<Watched> {
        let sql = format!(
            "SELECT media_id, episode, position, duration, updated_at FROM watch_history {condition}"
        );
        let conn = self.db.conn();
        let rows = conn
            .prepare_cached(&sql)
            .and_then(|mut stmt| stmt.query_map([id], read_row)?.collect());
        rows.unwrap_or_else(|e| {
            crate::log!("history: {e}");
            Vec::new()
        })
    }
}

fn read_row(row: &Row<'_>) -> rusqlite::Result<Watched> {
    Ok(Watched {
        media_id: row.get(0)?,
        episode: row.get(1)?,
        position: row.get(2)?,
        duration: row.get(3)?,
        updated_at: row.get(4)?,
    })
}

fn read_entry(row: &Row<'_>) -> rusqlite::Result<Entry> {
    Ok(Entry {
        media_id: row.get(0)?,
        episode: row.get(1)?,
        position: row.get(2)?,
        duration: row.get(3)?,
        source: row.get(4)?,
        updated_at: row.get(5)?,
        seq: row.get(6)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_late_doesnt_undo_what_came_since() {
        let history = History::new(Arc::new(Db::in_memory()));
        let now = unix_now();
        let late = |position, time| {
            let saved = history.save_late((1, 1), position, 1400.0, Source::Online, time);
            saved.unwrap().map(|entry| entry.updated_at)
        };
        assert_eq!(late(300.0, now - 60), Some(now - 60));
        assert_eq!(late(200.0, now - 90), None);
        assert_eq!(late(1.0, now), None);
        history.save((1, 1), 900.0, 1400.0, Source::Local).unwrap();
        assert_eq!(late(400.0, now - 30), None);
        assert_eq!(history.latest(9)[0].position, 900.0);
    }

    #[test]
    fn keeps_in_step_with_another() {
        let here = History::new(Arc::new(Db::in_memory()));
        let there = History::new(Arc::new(Db::in_memory()));
        let watched = |episode, position, updated_at| Entry {
            media_id: 1,
            episode,
            position,
            duration: 1400.0,
            source: "local".into(),
            updated_at,
            seq: 0,
        };
        let all = vec![
            watched(1, 100.0, 10),
            watched(2, 200.0, 20),
            watched(3, 5.0, unix_now() + 9000),
            watched(4, -5.0, 1),
        ];
        assert_eq!(here.merge(all.clone()).unwrap().len(), 3);
        let sent = here.after(0, 10);
        assert!(sent.is_sorted_by(|a, b| a.seq < b.seq));
        assert!(sent[2].updated_at <= unix_now() + MAX_AHEAD);
        there.merge(sent).unwrap();
        let last = there.latest(1)[0].seq;
        // An older one doesn't come back over it, a newer one does.
        assert!(there.merge(vec![watched(1, 50.0, 9)]).unwrap().is_empty());
        assert_eq!(there.merge(vec![watched(1, 700.0, 11)]).unwrap().len(), 1);
        let news = there.after(last, 10);
        assert_eq!((news.len(), news[0].episode), (1, 1));
        assert_eq!(there.latest(1), news);
        assert_eq!(there.since(15, 10).len(), 2);
        let saved = there.save((1, 1), 1300.0, 0.0, Source::Local).unwrap();
        let saved = saved.unwrap();
        assert!(saved.is_finished() && saved.duration == 1400.0);
        assert!(saved.seq > news[0].seq);
    }

    #[test]
    fn stays_cleared() {
        let history = History::new(Arc::new(Db::in_memory()));
        let old = Entry {
            media_id: 1,
            episode: 1,
            position: 100.0,
            duration: 1400.0,
            source: "local".into(),
            updated_at: unix_now() + 60,
            seq: 0,
        };
        history.merge(vec![old.clone()]).unwrap();
        let sent = history.latest(1)[0].seq;
        history.clear().unwrap();
        // The numbers follow a clock that counts milliseconds.
        std::thread::sleep(std::time::Duration::from_millis(5));
        // Another computer still has it, but what's watched there now comes.
        assert!(history.merge(vec![old.clone()]).unwrap().is_empty());
        let later = Entry {
            updated_at: old.updated_at + 1,
            ..old
        };
        assert_eq!(history.merge(vec![later]).unwrap().len(), 1);
        // Who asks for what came after the old ones gets it.
        assert_eq!(history.after(sent, 10).len(), 1);
    }

    #[test]
    fn numbers_from_before_go_up() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("sabiko.db");
        let open = || History::new(Arc::new(Db::open(&path).unwrap()));
        // Cleared by an older version, which began again from 1.
        let before = open();
        before
            .db
            .conn()
            .execute_batch(
                "DROP TRIGGER watch_history_stored;
                 CREATE TRIGGER watch_history_added AFTER INSERT ON watch_history BEGIN
                     UPDATE watch_history SET seq = (SELECT MAX(seq) + 1 FROM watch_history)
                     WHERE media_id = NEW.media_id AND episode = NEW.episode;
                 END;",
            )
            .unwrap();
        for episode in [1, 2] {
            before
                .save((1, episode), 50.0, 100.0, Source::Local)
                .unwrap();
        }
        assert_eq!(before.after(0, 10)[1].seq, 2);
        drop(before);
        let known = 500;
        let after = open();
        let episodes: Vec<_> = after.after(known, 10).iter().map(|e| e.episode).collect();
        assert_eq!(episodes, [1, 2]);
        let last = after.latest(1)[0].seq;
        after.save((1, 1), 60.0, 100.0, Source::Local).unwrap();
        drop(after);
        assert_eq!(open().after(last, 10).len(), 1);
    }

    #[test]
    fn remembers_positions() {
        let history = History::new(Arc::new(Db::in_memory()));
        let save = |episode, position, duration| {
            history
                .save((1, episode), position, duration, Source::Local)
                .unwrap();
        };
        save(1, 600.0, 1400.0);
        save(1, 2.0, 1400.0);
        save(2, 1390.0, 1400.0);
        save(3, 100.0, 1400.0);
        save(3, 200.0, 0.0);
        let watched = history.of(1);
        assert_eq!(watched[&1].resume_at(), 600.0);
        assert_eq!(watched[&2].resume_at(), 0.0);
        assert_eq!(
            (watched[&3].position, watched[&3].duration),
            (200.0, 1400.0)
        );
        assert_eq!(history.all().len(), 3);
        history.clear().unwrap();
        assert!(history.all().is_empty());
    }
}
