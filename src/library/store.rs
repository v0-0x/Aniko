//! The library's files in the database.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::{Kind, LocalFile};
use crate::db::{Db, to_json};
use crate::util::{Result, unix_now};

/// How long it's remembered what the user made of files that are gone, in
/// seconds: they may only be on a drive that isn't connected.
const REMEMBER: i64 = 365 * 24 * 3600;

pub struct Store {
    db: Arc<Db>,
}

impl Store {
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    pub fn all(&self) -> Result<Vec<LocalFile>> {
        let conn = self.db.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT path, size, mod_time, parsed, media_id, episode, kind, locked, ignored, match_score
             FROM local_files ORDER BY path",
        )?;
        let files = stmt.query_map([], read_file)?.collect::<Result<_, _>>()?;
        Ok(files)
    }

    /// Stores a scan's results. A scan can take minutes: files the user
    /// matched or ignored meanwhile (they differ from `before`, what the scan
    /// started from) stay as they are now.
    pub fn save_scanned(
        &self,
        files: &[LocalFile],
        before: &HashMap<PathBuf, LocalFile>,
        removed: &[PathBuf],
    ) -> Result<()> {
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        {
            let mut update = tx.prepare_cached(
                "UPDATE local_files
                 SET size = ?2, mod_time = ?3, parsed = ?4, media_id = ?5, episode = ?6,
                     aired_episode = ?7, kind = ?8, match_score = ?9
                 WHERE path = ?1 AND media_id = ?10 AND episode = ?11 AND kind = ?12
                       AND locked = ?13 AND ignored = ?14",
            )?;
            for f in files {
                let path = path_text(&f.path);
                let parsed = to_json(&f.parsed);
                let kind = f.kind.as_str();
                if let Some(old) = before.get(&f.path) {
                    update.execute(params![
                        path,
                        f.size,
                        f.mod_time,
                        parsed,
                        f.media_id,
                        f.episode,
                        f.parsed.episode,
                        kind,
                        f.match_score,
                        old.media_id,
                        old.episode,
                        old.kind.as_str(),
                        old.locked,
                        old.ignored,
                    ])?;
                } else {
                    insert(&tx, &as_before(&tx, f)?, "NOTHING")?;
                }
            }
            for path in removed {
                remove(&tx, path)?;
            }
            let too_old = unix_now() - REMEMBER;
            tx.execute(
                "DELETE FROM forgotten_files WHERE forgotten_at < ?1",
                [too_old],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Adds files, or replaces what's known of them.
    pub fn save(&self, files: &[LocalFile]) -> Result<()> {
        let all = "UPDATE SET size = excluded.size, mod_time = excluded.mod_time,
                       parsed = excluded.parsed, media_id = excluded.media_id,
                       episode = excluded.episode, aired_episode = excluded.aired_episode,
                       kind = excluded.kind, locked = excluded.locked,
                       ignored = excluded.ignored, match_score = excluded.match_score";
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        for file in files {
            insert(&tx, file, all)?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Forgets a file that isn't in the library any more.
    pub fn forget(&self, path: &Path) -> Result<()> {
        let sql = "DELETE FROM local_files WHERE path = ?1";
        self.db.conn().execute(sql, [path_text(path)])?;
        Ok(())
    }
}

/// Takes a file out, and remembers what the user made of it.
fn remove(conn: &Connection, path: &Path) -> rusqlite::Result<()> {
    let path = path_text(path);
    conn.prepare_cached(
        "INSERT OR REPLACE INTO forgotten_files
         SELECT path, media_id, episode, kind, locked, ignored, match_score, ?2
         FROM local_files WHERE path = ?1 AND (locked OR ignored)",
    )?
    .execute(params![path, unix_now()])?;
    conn.prepare_cached("DELETE FROM local_files WHERE path = ?1")?
        .execute([path])?;
    Ok(())
}

/// A file that's new here as the user had it, if it was here before.
fn as_before(conn: &Connection, file: &LocalFile) -> rusqlite::Result<LocalFile> {
    let before = conn
        .prepare_cached(
            "DELETE FROM forgotten_files WHERE path = ?1
             RETURNING media_id, episode, kind, locked, ignored, match_score",
        )?
        .query_row([path_text(&file.path)], |row| {
            Ok(LocalFile {
                media_id: row.get(0)?,
                episode: row.get(1)?,
                kind: Kind::parse(&row.get::<_, String>(2)?),
                locked: row.get(3)?,
                ignored: row.get(4)?,
                match_score: row.get(5)?,
                ..file.clone()
            })
        })
        .optional()?;
    Ok(before.unwrap_or_else(|| file.clone()))
}

/// `otherwise` is what to do when the file is known already.
fn insert(conn: &Connection, f: &LocalFile, otherwise: &str) -> rusqlite::Result<usize> {
    let sql = format!(
        "INSERT INTO local_files(path, dir, name, size, mod_time, parsed, media_id,
                                 episode, aired_episode, kind, locked, ignored, match_score)
         VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)
         ON CONFLICT(path) DO {otherwise}"
    );
    conn.prepare_cached(&sql)?.execute(params![
        path_text(&f.path),
        path_text(&f.dir()),
        f.name(),
        f.size,
        f.mod_time,
        to_json(&f.parsed),
        f.media_id,
        f.episode,
        f.parsed.episode,
        f.kind.as_str(),
        f.locked,
        f.ignored,
        f.match_score,
    ])
}

fn read_file(row: &Row<'_>) -> rusqlite::Result<LocalFile> {
    let path: String = row.get(0)?;
    let parsed: String = row.get(3)?;
    let kind: String = row.get(6)?;
    Ok(LocalFile {
        path: PathBuf::from(path),
        size: row.get(1)?,
        mod_time: row.get(2)?,
        parsed: serde_json::from_str(&parsed).unwrap_or_default(),
        media_id: row.get(4)?,
        episode: row.get(5)?,
        kind: Kind::parse(&kind),
        locked: row.get(7)?,
        ignored: row.get(8)?,
        match_score: row.get(9)?,
        host: None,
        saved: None,
    })
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anilist::MediaId;

    fn file(path: &str, media_id: MediaId) -> LocalFile {
        LocalFile {
            path: path.into(),
            media_id,
            parsed: super::super::Parsed {
                episode: 4,
                ..Default::default()
            },
            ..LocalFile::default()
        }
    }

    #[test]
    fn a_scan_doesnt_undo_a_match_made_meanwhile() {
        let store = Store::new(Arc::new(Db::in_memory()));
        store
            .save_scanned(&[file("/a", 0), file("/b", 0)], &HashMap::new(), &[])
            .unwrap();
        let before: HashMap<_, _> = store
            .all()
            .unwrap()
            .into_iter()
            .map(|f| (f.path.clone(), f))
            .collect();
        store.save(&[file("/a", 0).matched(9, 4)]).unwrap();
        store
            .save_scanned(&[file("/a", 5), file("/b", 5)], &before, &[])
            .unwrap();
        let files = store.all().unwrap();
        assert_eq!(
            (files[0].media_id, files[0].episode, files[0].locked),
            (9, 4, true)
        );
        assert_eq!((files[1].media_id, files[1].locked), (5, false));
    }
}
