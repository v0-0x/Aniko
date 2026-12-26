//! How far every episode was watched, so each resumes where it was left.

use std::collections::HashMap;
use std::sync::Arc;

use rusqlite::{Row, params};

use crate::anilist::MediaId;
use crate::db::Db;
use crate::util::{Result, unix_now};

/// Watching less than this isn't remembered: opening an episode by accident
/// mustn't lose the place it was left at.
const MIN_POSITION: f64 = 5.0;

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
    ) -> Result<()> {
        if media_id == 0 || position < MIN_POSITION {
            return Ok(());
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
        Ok(())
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

    fn query(&self, condition: &str, id: MediaId) -> Vec<Watched> {
        let sql = format!(
            "SELECT media_id, episode, position, duration, updated_at FROM watch_history {condition}"
        );
        let conn = self.db.conn();
        let rows = conn
            .prepare_cached(&sql)
            .and_then(|mut stmt| stmt.query_map([id], read_row)?.collect());
        rows.unwrap_or_else(|e| {
            eprintln!("history: {e}");
            Vec::new()
        })
    }

    /// Forgets how far an episode was watched.
    pub fn forget(&self, id: MediaId, episode: i32) -> Result<()> {
        self.db.conn().execute(
            "DELETE FROM watch_history WHERE media_id = ?1 AND episode = ?2",
            params![id, episode],
        )?;
        Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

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
        history.forget(1, 1).unwrap();
        assert!(!history.of(1).contains_key(&1));
    }
}
