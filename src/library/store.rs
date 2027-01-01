//! The library's files in the database.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, Row, params};

use super::look::{Known, Memory};
use super::{Kind, LocalFile};
use crate::db::{Db, to_json};
use crate::util::{Result, unix_now};

/// How long it's remembered what the user made of files that are gone, in
/// seconds: they may only be on a drive that isn't connected.
const REMEMBER: i64 = 365 * 24 * 3600;

/// What to do with a file that's known already: put all of it in its place.
const REPLACE: &str = "UPDATE SET size = excluded.size, mod_time = excluded.mod_time,
    parsed = excluded.parsed, media_id = excluded.media_id,
    episode = excluded.episode, aired_episode = excluded.aired_episode,
    kind = excluded.kind, locked = excluded.locked,
    ignored = excluded.ignored, match_score = excluded.match_score";

/// A file as it is on the disk, not matched yet.
pub struct Found<'a> {
    pub file: LocalFile,
    /// The same one where it was before, or is too: what it was matched to
    /// goes on.
    pub origin: Option<&'a LocalFile>,
}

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

    /// The files the user made something of that are gone.
    pub fn forgotten(&self) -> Result<Vec<LocalFile>> {
        let conn = self.db.conn();
        let mut stmt = conn.prepare_cached(
            "SELECT path, size, mod_time, '{}', media_id, episode, kind, locked, ignored, match_score
             FROM forgotten_files ORDER BY forgotten_at DESC",
        )?;
        let files = stmt.query_map([], read_file)?.collect::<Result<_, _>>()?;
        Ok(files)
    }

    /// What's remembered of the library's folders.
    pub fn folders(&self) -> Result<Memory> {
        let conn = self.db.conn();
        let mut stmt =
            conn.prepare_cached("SELECT path, real, changed, is_drive FROM library_folders")?;
        let folders = stmt.query_map([], |row| {
            let known = Known {
                real: row.get::<_, String>(1)?.into(),
                changed: row.get(2)?,
                is_drive: row.get(3)?,
            };
            Ok((row.get::<_, String>(0)?.into(), known))
        })?;
        Ok(folders.collect::<Result<_, _>>()?)
    }

    /// Remembers what the folders look like now, instead of `before`.
    pub fn save_folders(&self, folders: &Memory, before: &Memory) -> Result<()> {
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        for path in before.keys().filter(|path| !folders.contains_key(*path)) {
            tx.prepare_cached("DELETE FROM library_folders WHERE path = ?1")?
                .execute([path_text(path)])?;
        }
        for (path, known) in folders {
            if before.get(path) != Some(known) {
                tx.prepare_cached("INSERT OR REPLACE INTO library_folders VALUES(?1, ?2, ?3, ?4)")?
                    .execute(params![
                        path_text(path),
                        path_text(&known.real),
                        known.changed,
                        known.is_drive
                    ])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Adds files. What's known of those that were here before stays.
    pub fn add(&self, files: &[LocalFile]) -> Result<()> {
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        for file in files {
            insert(&tx, &as_before(&tx, file)?, "NOTHING")?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Takes in what's different on the disk: files that are new, or were
    /// written to, and those that are gone.
    pub fn save_found(&self, found: &[Found<'_>], gone: &[PathBuf]) -> Result<()> {
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        let mut moved = HashSet::new();
        let mut files = Vec::with_capacity(found.len());
        for Found { file, origin } in found {
            let Some(origin) = origin else {
                files.push(as_before(&tx, file)?);
                continue;
            };
            // The user may have matched it meanwhile.
            let now = "SELECT path, size, mod_time, parsed, media_id, episode, kind, locked,
                              ignored, match_score
                       FROM local_files WHERE path = ?1";
            let mut now = tx.prepare_cached(now)?;
            let now = now.query_row([path_text(&origin.path)], read_file);
            let now = now.optional()?;
            files.push(file.clone().or_as(now.as_ref().unwrap_or(origin)));
            moved.insert(&origin.path);
        }
        for path in gone {
            if !moved.contains(path) {
                remember(&tx, path)?;
            }
            tx.prepare_cached("DELETE FROM local_files WHERE path = ?1")?
                .execute([path_text(path)])?;
        }
        let forget = "DELETE FROM forgotten_files WHERE path = ?1";
        for path in moved.into_iter().chain(files.iter().map(|f| &f.path)) {
            tx.prepare_cached(forget)?.execute([path_text(path)])?;
        }
        for (file, Found { origin, .. }) in files.iter().zip(found) {
            let otherwise = if origin.is_some() {
                REPLACE
            } else {
                "UPDATE SET size = excluded.size, mod_time = excluded.mod_time"
            };
            insert(&tx, file, otherwise)?;
        }
        let too_old = unix_now() - REMEMBER;
        tx.execute(
            "DELETE FROM forgotten_files WHERE forgotten_at < ?1",
            [too_old],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Stores what files were matched to. Matching can take minutes: those the
    /// user matched or ignored meanwhile, which differ from `before`, stay as
    /// they are now.
    pub fn save_matches(
        &self,
        files: &[LocalFile],
        before: &HashMap<PathBuf, LocalFile>,
    ) -> Result<()> {
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        for f in files {
            let Some(old) = before.get(&f.path) else {
                continue;
            };
            tx.prepare_cached(
                "UPDATE local_files
                 SET parsed = ?2, media_id = ?3, episode = ?4, aired_episode = ?5, kind = ?6,
                     match_score = ?7
                 WHERE path = ?1 AND media_id = ?8 AND episode = ?9 AND kind = ?10
                       AND locked = ?11 AND ignored = ?12",
            )?
            .execute(params![
                path_text(&f.path),
                to_json(&f.parsed),
                f.media_id,
                f.episode,
                f.parsed.episode,
                f.kind.as_str(),
                f.match_score,
                old.media_id,
                old.episode,
                old.kind.as_str(),
                old.locked,
                old.ignored,
            ])?;
        }
        tx.commit()?;
        Ok(())
    }

    /// Adds files, or replaces what's known of them.
    pub fn save(&self, files: &[LocalFile]) -> Result<()> {
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        for file in files {
            insert(&tx, file, REPLACE)?;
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

/// Remembers what the user made of a file that's going.
fn remember(conn: &Connection, path: &Path) -> rusqlite::Result<()> {
    conn.prepare_cached(
        "INSERT OR REPLACE INTO forgotten_files(path, media_id, episode, kind, locked, ignored,
                                                match_score, forgotten_at, size, mod_time)
         SELECT path, media_id, episode, kind, locked, ignored, match_score, ?2, size, mod_time
         FROM local_files WHERE path = ?1 AND (locked OR ignored)",
    )?
    .execute(params![path_text(path), unix_now()])?;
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
        store.add(&[file("/a", 0), file("/b", 0)]).unwrap();
        let before: HashMap<_, _> = store
            .all()
            .unwrap()
            .into_iter()
            .map(|f| (f.path.clone(), f))
            .collect();
        store.save(&[file("/a", 0).matched(9, 4)]).unwrap();
        store
            .save_matches(&[file("/a", 5), file("/b", 5)], &before)
            .unwrap();
        let files = store.all().unwrap();
        assert_eq!(
            (files[0].media_id, files[0].episode, files[0].locked),
            (9, 4, true)
        );
        assert_eq!((files[1].media_id, files[1].locked), (5, false));
    }
}
