//! The SQLite database behind everything Sabiko remembers.
//!
//! The tables have the same columns as the Electron Aniko's, which keeps the
//! import (see [`crate::import`]) a plain copy.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;

use crate::util::{Error, Result, unix_now};

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS kv (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS cache (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    expires_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS local_files (
    path TEXT PRIMARY KEY,
    dir TEXT NOT NULL,
    name TEXT NOT NULL,
    size INTEGER NOT NULL DEFAULT 0,
    mod_time INTEGER NOT NULL DEFAULT 0,
    parsed TEXT NOT NULL DEFAULT '{}',
    media_id INTEGER NOT NULL DEFAULT 0,
    episode INTEGER NOT NULL DEFAULT 0,
    aired_episode INTEGER NOT NULL DEFAULT 0,
    kind TEXT NOT NULL DEFAULT 'main',
    locked INTEGER NOT NULL DEFAULT 0,
    ignored INTEGER NOT NULL DEFAULT 0,
    match_score REAL NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS watch_history (
    media_id INTEGER NOT NULL,
    episode INTEGER NOT NULL,
    position REAL NOT NULL DEFAULT 0,
    duration REAL NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL,
    seq INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (media_id, episode)
);
CREATE TABLE IF NOT EXISTS track_prefs (
    media_id INTEGER PRIMARY KEY,
    audio_lang TEXT NOT NULL DEFAULT '',
    audio_title TEXT NOT NULL DEFAULT '',
    audio_index INTEGER NOT NULL DEFAULT 0,
    sub_lang TEXT NOT NULL DEFAULT '',
    sub_title TEXT NOT NULL DEFAULT '',
    sub_index INTEGER NOT NULL DEFAULT 0,
    sub_off INTEGER NOT NULL DEFAULT 0,
    stream_mode TEXT NOT NULL DEFAULT '',
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS local_list (
    media_id INTEGER PRIMARY KEY,
    type TEXT NOT NULL DEFAULT 'ANIME',
    status TEXT NOT NULL DEFAULT 'PLANNING',
    progress INTEGER NOT NULL DEFAULT 0,
    score REAL NOT NULL DEFAULT 0,
    repeat INTEGER NOT NULL DEFAULT 0,
    media TEXT NOT NULL DEFAULT '{}',
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS forgotten_files (
    path TEXT PRIMARY KEY,
    media_id INTEGER NOT NULL,
    episode INTEGER NOT NULL,
    kind TEXT NOT NULL,
    locked INTEGER NOT NULL,
    ignored INTEGER NOT NULL,
    match_score REAL NOT NULL,
    forgotten_at INTEGER NOT NULL,
    size INTEGER NOT NULL DEFAULT 0,
    mod_time INTEGER NOT NULL DEFAULT 0
);
CREATE TABLE IF NOT EXISTS library_folders (
    path TEXT PRIMARY KEY,
    real TEXT NOT NULL,
    changed INTEGER,
    is_drive INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS stream_mappings (
    provider TEXT NOT NULL,
    media_id INTEGER NOT NULL,
    mode TEXT NOT NULL DEFAULT '',
    value TEXT NOT NULL,
    PRIMARY KEY (provider, media_id, mode)
);
CREATE TABLE IF NOT EXISTS extensions (
    id TEXT PRIMARY KEY,
    manifest TEXT NOT NULL,
    payload TEXT NOT NULL,
    enabled INTEGER NOT NULL DEFAULT 1,
    user_config TEXT NOT NULL DEFAULT '{}',
    installed_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS extension_storage (
    ext_id TEXT NOT NULL,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (ext_id, key)
);
CREATE TABLE IF NOT EXISTS parental_watched (
    device TEXT NOT NULL,
    media_id INTEGER NOT NULL,
    episode INTEGER NOT NULL,
    position REAL NOT NULL DEFAULT 0,
    duration REAL NOT NULL DEFAULT 0,
    source TEXT NOT NULL DEFAULT '',
    at INTEGER NOT NULL,
    PRIMARY KEY (device, media_id, episode)
);
CREATE TABLE IF NOT EXISTS downloads (
    id TEXT PRIMARY KEY,
    data TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS autodownload_rules (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    data TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS autodownload_items (
    key TEXT PRIMARY KEY,
    rule_id INTEGER NOT NULL,
    title TEXT NOT NULL,
    created_at INTEGER NOT NULL
);";

/// Numbers what's watched in the order it's stored, whoever stores it: the
/// other computers it's kept in step with ask for what came after what they
/// have. A number is the time in microseconds, or one more than the last: they
/// never start again from the beginning, not even once it's all cleared. Those
/// from before that was so are moved up to them.
const SEQUENCE: &str = "
CREATE INDEX IF NOT EXISTS watch_history_seq ON watch_history(seq);
DROP TRIGGER IF EXISTS watch_history_added;
DROP TRIGGER IF EXISTS watch_history_changed;
UPDATE watch_history SET seq = seq + CAST((julianday('now') - 2440587.5) * 86400000000 AS INTEGER)
WHERE seq < 1000000000000;
CREATE TRIGGER IF NOT EXISTS watch_history_stored AFTER INSERT ON watch_history BEGIN
    UPDATE watch_history SET seq = MAX(
        (SELECT MAX(seq) + 1 FROM watch_history),
        CAST((julianday('now') - 2440587.5) * 86400000000 AS INTEGER))
    WHERE media_id = NEW.media_id AND episode = NEW.episode;
END;
CREATE TRIGGER IF NOT EXISTS watch_history_stored_again
AFTER UPDATE OF position, duration, source, updated_at ON watch_history BEGIN
    UPDATE watch_history SET seq = MAX(
        (SELECT MAX(seq) + 1 FROM watch_history),
        CAST((julianday('now') - 2440587.5) * 86400000000 AS INTEGER))
    WHERE media_id = NEW.media_id AND episode = NEW.episode;
END;";

/// For a database from before that.
const ADD_SEQUENCE: &str = "
ALTER TABLE watch_history ADD COLUMN seq INTEGER NOT NULL DEFAULT 0;
UPDATE watch_history SET seq = numbered.n FROM (
    SELECT media_id, episode, ROW_NUMBER() OVER (ORDER BY updated_at) AS n FROM watch_history
) AS numbered
WHERE numbered.media_id = watch_history.media_id AND numbered.episode = watch_history.episode;";

/// The same for files the library forgot.
const ADD_IDENTITY: &str = "
ALTER TABLE forgotten_files ADD COLUMN size INTEGER NOT NULL DEFAULT 0;
ALTER TABLE forgotten_files ADD COLUMN mod_time INTEGER NOT NULL DEFAULT 0;";

/// How long an expired cache entry is kept to stand in while offline.
const KEEP_STALE: Duration = Duration::from_secs(60 * 24 * 3600);

pub struct Db {
    conn: Mutex<Connection>,
}

fn has_column(conn: &Connection, table: &str, column: &str) -> Result<bool> {
    let sql = "SELECT COUNT(*) FROM pragma_table_info(?1) WHERE name = ?2";
    let found: i64 = conn.query_row(sql, [table, column], |r| r.get(0))?;
    Ok(found > 0)
}

impl Db {
    pub fn open(path: &Path) -> Result<Self> {
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.busy_timeout(Duration::from_secs(5))?;
        Self::prepare(conn)
    }

    #[cfg(test)]
    pub fn in_memory() -> Self {
        Connection::open_in_memory()
            .map_err(Into::into)
            .and_then(Self::prepare)
            .expect("an in-memory database")
    }

    fn prepare(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA)?;
        if !has_column(&conn, "watch_history", "seq")? {
            conn.execute_batch(ADD_SEQUENCE)?;
        }
        conn.execute_batch(SEQUENCE)?;
        if !has_column(&conn, "forgotten_files", "size")? {
            conn.execute_batch(ADD_IDENTITY)?;
        }
        Ok(Self {
            conn: Mutex::new(conn),
        })
    }

    /// The connection. Statements are short: never hold it across a request.
    pub fn conn(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn get_kv<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        let raw: String = self
            .conn()
            .query_row("SELECT value FROM kv WHERE key = ?1", [key], |r| r.get(0))
            .optional()
            .ok()??;
        serde_json::from_str(&raw).ok()
    }

    pub fn set_kv<T: Serialize + ?Sized>(&self, key: &str, value: &T) -> Result<()> {
        let raw =
            serde_json::to_string(value).map_err(|e| Error(format!("That can't be saved: {e}")))?;
        self.conn().execute(
            "INSERT INTO kv(key, value) VALUES(?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            [key, &raw],
        )?;
        Ok(())
    }

    pub fn delete_kv(&self, key: &str) -> Result<()> {
        self.conn()
            .execute("DELETE FROM kv WHERE key = ?1", [key])?;
        Ok(())
    }

    /// Every value whose key starts with `prefix`.
    pub fn kv_with_prefix<T: DeserializeOwned>(&self, prefix: &str) -> Vec<T> {
        let entries = self.kv_entries(prefix).into_iter();
        entries.map(|(_, value)| value).collect()
    }

    /// The same, with what comes after the prefix in each key.
    pub fn kv_entries<T: DeserializeOwned>(&self, prefix: &str) -> Vec<(String, T)> {
        let conn = self.conn();
        let Ok(mut stmt) = conn.prepare_cached(
            "SELECT substr(key, ?1 + 1), value FROM kv WHERE substr(key, 1, ?1) = ?2",
        ) else {
            return Vec::new();
        };
        stmt.query_map(params![prefix.chars().count() as i64, prefix], |r| {
            Ok((r.get(0)?, r.get::<_, String>(1)?))
        })
        .map(|rows| {
            rows.flatten()
                .filter_map(|(key, raw)| Some((key, serde_json::from_str(&raw).ok()?)))
                .collect()
        })
        .unwrap_or_default()
    }

    /// A cached value that hasn't expired.
    pub fn cached<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.read_cache(key, unix_now())
    }

    /// A cached value however old: what's shown while offline.
    pub fn cached_stale<T: DeserializeOwned>(&self, key: &str) -> Option<T> {
        self.read_cache(key, 0)
    }

    fn read_cache<T: DeserializeOwned>(&self, key: &str, valid_at: i64) -> Option<T> {
        let raw: String = self
            .conn()
            .query_row(
                "SELECT value FROM cache WHERE key = ?1 AND (expires_at = 0 OR expires_at >= ?2)",
                params![key, valid_at],
                |r| r.get(0),
            )
            .optional()
            .ok()??;
        serde_json::from_str(&raw).ok()
    }

    /// Caches a value. Losing one only costs a request, so failures are
    /// logged and nothing more.
    pub fn cache<T: Serialize + ?Sized>(&self, key: &str, value: &T, keep: Duration) {
        self.cache_all([(key.to_owned(), value)], keep);
    }

    /// Caches many values in one transaction.
    pub fn cache_all<'a, T: Serialize + ?Sized + 'a>(
        &self,
        entries: impl IntoIterator<Item = (String, &'a T)>,
        keep: Duration,
    ) {
        let expires_at = unix_now() + keep.as_secs() as i64;
        let entries: Vec<_> = entries
            .into_iter()
            .map(|(key, value)| (key, to_json(value)))
            .collect();
        let write = || -> rusqlite::Result<()> {
            let mut conn = self.conn();
            let tx = conn.transaction()?;
            {
                let mut stmt = tx.prepare_cached(
                    "INSERT INTO cache(key, value, expires_at) VALUES(?1, ?2, ?3)
                     ON CONFLICT(key) DO UPDATE
                     SET value = excluded.value, expires_at = excluded.expires_at",
                )?;
                for (key, raw) in &entries {
                    stmt.execute(params![key, raw, expires_at])?;
                }
            }
            tx.commit()
        };
        if let Err(e) = write() {
            crate::log!("cache: {e}");
        }
    }

    pub fn forget_cached(&self, key: &str) -> Result<()> {
        self.conn()
            .execute("DELETE FROM cache WHERE key = ?1", [key])?;
        Ok(())
    }

    pub fn count_cached(&self) -> usize {
        let count: rusqlite::Result<i64> =
            self.conn()
                .query_row("SELECT COUNT(*) FROM cache", [], |r| r.get(0));
        count.map_or(0, |n| n as usize)
    }

    pub fn clear_cache(&self) -> Result<()> {
        self.conn().execute("DELETE FROM cache", [])?;
        Ok(())
    }

    /// Drops what expired too long ago to be worth showing offline.
    pub fn prune_cache(&self) {
        let before = unix_now() - KEEP_STALE.as_secs() as i64;
        let pruned = self.conn().execute(
            "DELETE FROM cache WHERE expires_at > 0 AND expires_at < ?1",
            [before],
        );
        if let Err(e) = pruned {
            crate::log!("cache: {e}");
        }
    }
}

/// Our own types always serialize: they're plain data with string keys.
pub fn to_json<T: Serialize + ?Sized>(value: &T) -> String {
    serde_json::to_string(value).expect("plain data serializes")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cache_expires_but_stays_for_offline_use() {
        let db = Db::in_memory();
        db.cache("fresh", "a", Duration::from_secs(60));
        db.conn()
            .execute(
                "INSERT INTO cache VALUES('old', '\"b\"', ?1)",
                [unix_now() - 10],
            )
            .unwrap();
        assert_eq!(db.cached::<String>("fresh").as_deref(), Some("a"));
        assert_eq!(db.cached::<String>("old"), None);
        assert_eq!(db.cached_stale::<String>("old").as_deref(), Some("b"));
    }

    #[test]
    fn takes_on_a_database_from_before_files_were_told_apart() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("old.db");
        let old = Connection::open(&path).unwrap();
        old.execute_batch(
            "CREATE TABLE forgotten_files (
                 path TEXT PRIMARY KEY, media_id INTEGER NOT NULL, episode INTEGER NOT NULL,
                 kind TEXT NOT NULL, locked INTEGER NOT NULL, ignored INTEGER NOT NULL,
                 match_score REAL NOT NULL, forgotten_at INTEGER NOT NULL);
             INSERT INTO forgotten_files VALUES('/a/1.mkv', 7, 3, 'episode', 1, 0, 1.0, 5);",
        )
        .unwrap();
        drop(old);
        for _ in 0..2 {
            let db = std::sync::Arc::new(Db::open(&path).unwrap());
            let files = crate::library::Store::new(db).forgotten().unwrap();
            assert_eq!(
                (files[0].media_id, files[0].episode, files[0].size),
                (7, 3, 0)
            );
        }
    }

    #[test]
    fn finds_keys_by_prefix() {
        let db = Db::in_memory();
        db.set_kv("pending:1", &1).unwrap();
        db.set_kv("pending:2", &2).unwrap();
        db.set_kv("pendingX", &3).unwrap();
        assert_eq!(db.kv_with_prefix::<i32>("pending:").len(), 2);
        db.delete_kv("pending:1").unwrap();
        assert_eq!(db.kv_with_prefix::<i32>("pending:"), [2]);
    }
}
