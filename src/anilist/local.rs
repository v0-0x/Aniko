//! The lists without an account, as they go between devices.

use rusqlite::params;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::service::AniList;
use super::types::{Media, MediaId, MediaKind};
use crate::db::to_json;
use crate::util::{Error, Result};

/// An anime or manga on the list.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LocalEntry {
    #[serde(rename = "type")]
    pub kind: String,
    pub status: String,
    pub progress: i32,
    pub score: f64,
    pub repeat: i32,
    /// As it's kept: another device may know more of it.
    pub media: Value,
}

impl AniList {
    /// Every one, with when it changed, in seconds.
    pub fn local_entries(&self) -> Result<Vec<(MediaId, i64, LocalEntry)>> {
        let conn = self.db.conn();
        let mut stmt = conn.prepare(
            "SELECT media_id, updated_at, type, status, progress, score, repeat, media
             FROM local_list",
        )?;
        let rows = stmt.query_map([], |r| {
            let media: String = r.get(7)?;
            let entry = LocalEntry {
                kind: r.get(2)?,
                status: r.get(3)?,
                progress: r.get(4)?,
                score: r.get(5)?,
                repeat: r.get(6)?,
                media: serde_json::from_str(&media).unwrap_or_default(),
            };
            Ok((r.get(0)?, r.get(1)?, entry))
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Takes one from another device.
    pub fn put_local_entry(&self, id: MediaId, at: i64, entry: &LocalEntry) -> Result<()> {
        let media: Media = serde_json::from_value(entry.media.clone())
            .map_err(|_| Error::new("that isn't an entry of a list"))?;
        let kinds = [MediaKind::Anime, MediaKind::Manga].map(MediaKind::as_str);
        if media.id != id || !kinds.contains(&entry.kind.as_str()) {
            return Err(Error::new("that isn't an entry of a list"));
        }
        self.db.conn().execute(
            "INSERT OR REPLACE INTO local_list
                 (media_id, type, status, progress, score, repeat, media, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![
                id,
                entry.kind,
                entry.status,
                entry.progress,
                entry.score,
                entry.repeat,
                to_json(&entry.media),
                at,
            ],
        )?;
        Ok(())
    }

    pub fn remove_local_entry(&self, id: MediaId) -> Result<()> {
        let conn = self.db.conn();
        conn.execute("DELETE FROM local_list WHERE media_id = ?1", [id])?;
        Ok(())
    }

    /// Shows them as they are now, when it's them that are shown.
    pub fn reload_local(&self) {
        if self.viewer().is_none() {
            self.show_local_lists();
        }
    }
}
