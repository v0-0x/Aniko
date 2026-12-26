//! What an extension keeps for good: values as JSON by their names.

use std::sync::Arc;

use rusqlite::{OptionalExtension, params};

use crate::db::Db;
use crate::util::Result;

pub struct Storage {
    db: Arc<Db>,
    /// The extension's id.
    owner: String,
}

impl Storage {
    pub fn new(db: Arc<Db>, owner: &str) -> Self {
        Self {
            db,
            owner: owner.to_owned(),
        }
    }

    pub fn get(&self, key: &str) -> Option<String> {
        let conn = self.db.conn();
        let sql = "SELECT value FROM extension_storage WHERE ext_id = ?1 AND key = ?2";
        let found = conn.query_row(sql, params![self.owner, key], |row| row.get(0));
        found.optional().ok()?
    }

    /// Nothing removes it.
    pub fn set(&self, key: &str, json: Option<&str>) -> Result<()> {
        let conn = self.db.conn();
        match json {
            Some(json) => conn.execute(
                "INSERT INTO extension_storage(ext_id, key, value) VALUES(?1, ?2, ?3)
                 ON CONFLICT(ext_id, key) DO UPDATE SET value = excluded.value",
                params![self.owner, key, json],
            ),
            None => conn.execute(
                "DELETE FROM extension_storage WHERE ext_id = ?1 AND key = ?2",
                params![self.owner, key],
            ),
        }?;
        Ok(())
    }

    pub fn keys(&self) -> Vec<String> {
        let conn = self.db.conn();
        let sql = "SELECT key FROM extension_storage WHERE ext_id = ?1 ORDER BY key";
        let read = |mut stmt: rusqlite::Statement<'_>| {
            let keys = stmt.query_map([&self.owner], |row| row.get(0))?;
            keys.collect()
        };
        conn.prepare(sql).and_then(read).unwrap_or_default()
    }

    pub fn clear(&self) -> Result<()> {
        let sql = "DELETE FROM extension_storage WHERE ext_id = ?1";
        self.db.conn().execute(sql, [&self.owner])?;
        Ok(())
    }
}
