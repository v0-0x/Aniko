//! The library's files in the database.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::{Connection, Row, params};

use super::{Kind, LocalFile};
use crate::anilist::MediaId;
use crate::db::{Db, to_json};
use crate::util::Result;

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
                    insert(&tx, f, "NOTHING")?;
                }
            }
            let mut delete = tx.prepare_cached("DELETE FROM local_files WHERE path = ?1")?;
            for path in removed {
                delete.execute([path_text(path)])?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    /// Adds a file, or replaces what's known of it.
    pub fn add(&self, file: &LocalFile) -> Result<()> {
        let all = "UPDATE SET size = excluded.size, mod_time = excluded.mod_time,
                       parsed = excluded.parsed, media_id = excluded.media_id,
                       episode = excluded.episode, aired_episode = excluded.aired_episode,
                       kind = excluded.kind, locked = excluded.locked,
                       ignored = excluded.ignored, match_score = excluded.match_score";
        insert(&self.db.conn(), file, all)?;
        Ok(())
    }

    /// Matches files to an anime by hand, or to none (`media_id` 0) to have
    /// the next scan match them again.
    pub fn set_match(&self, paths: &[PathBuf], media_id: MediaId) -> Result<()> {
        let locked = media_id != 0;
        self.for_each(
            paths,
            "UPDATE local_files
             SET media_id = ?2, locked = ?3, match_score = ?3,
                 episode = CASE WHEN aired_episode > 0 THEN aired_episode
                                WHEN kind = 'main' AND ?3 THEN 1 ELSE 0 END
             WHERE path = ?1",
            |stmt, path| stmt.execute(params![path, media_id, locked]),
        )
    }

    /// Forgets a file that isn't in the library any more.
    pub fn forget(&self, path: &Path) -> Result<()> {
        let sql = "DELETE FROM local_files WHERE path = ?1";
        self.db.conn().execute(sql, [path_text(path)])?;
        Ok(())
    }

    /// Leaves files out of the library, on the disk as they are.
    pub fn ignore(&self, paths: &[PathBuf]) -> Result<()> {
        self.for_each(
            paths,
            "UPDATE local_files SET ignored = 1 WHERE path = ?1",
            |stmt, path| stmt.execute([path]),
        )
    }

    fn for_each(
        &self,
        paths: &[PathBuf],
        sql: &str,
        run: impl Fn(&mut rusqlite::CachedStatement<'_>, String) -> rusqlite::Result<usize>,
    ) -> Result<()> {
        let mut conn = self.db.conn();
        let tx = conn.transaction()?;
        for path in paths {
            run(&mut tx.prepare_cached(sql)?, path_text(path))?;
        }
        tx.commit()?;
        Ok(())
    }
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
    })
}

fn path_text(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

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
        store.set_match(&["/a".into()], 9).unwrap();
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
