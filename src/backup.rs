//! The user's own data as one file, and back, on this computer or another.
//! Those of the Electron Aniko are read too: they're the same but for the
//! settings.
//!
//! Putting one back merges: what's newer here stays, and so does what the
//! backup doesn't have.

pub mod schedule;

use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use chrono::Local;
use rusqlite::{OptionalExtension, Transaction, params};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::backend::Backend;
use crate::db::{Db, to_json};
use crate::import;
use crate::paths;
use crate::settings::Settings;
use crate::updates::VERSION;
use crate::util::format::count;
use crate::util::{Error, Result, unix_now};

const FORMAT: u32 = 1;

/// Extensions make most of a backup.
pub const LARGEST: usize = 256 << 20;

/// How many copies of what was here before a backup was put back are kept.
const KEPT_COPIES: usize = 3;

const TOKEN: &str = "anilist_token";
const HIDDEN: &str = "continue-hidden";

/// What else is kept of the small things.
const KV: &str = "key = 'continue-hidden' OR key LIKE 'playlist:%'
    OR key LIKE 'watch-order:%' OR key LIKE 'manga-position:%'";

/// Which of a row here and one of a backup's stays.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Merge {
    /// The one that was changed last.
    Newer,
    /// The one that's here.
    Here,
    /// The backup's, unless something was decided here by hand.
    Matches,
}

struct Table {
    name: &'static str,
    key: &'static str,
    /// The other columns.
    columns: &'static str,
    /// Which rows a backup has.
    rows: &'static str,
    merge: Merge,
}

const TABLES: [Table; 6] = [
    Table {
        name: "track_prefs",
        key: "media_id",
        columns: "audio_lang, audio_title, audio_index, sub_lang, sub_title, sub_index, sub_off, stream_mode, updated_at",
        rows: "1",
        merge: Merge::Newer,
    },
    Table {
        name: "local_list",
        key: "media_id",
        columns: "type, status, progress, score, repeat, media, updated_at",
        rows: "1",
        merge: Merge::Newer,
    },
    Table {
        name: "stream_mappings",
        key: "provider, media_id, mode",
        columns: "value",
        rows: "1",
        merge: Merge::Here,
    },
    Table {
        name: "extensions",
        key: "id",
        columns: "manifest, payload, enabled, user_config, installed_at, updated_at",
        rows: "1",
        merge: Merge::Here,
    },
    Table {
        name: "extension_storage",
        key: "ext_id, key",
        columns: "value",
        rows: "1",
        merge: Merge::Here,
    },
    Table {
        name: "local_files",
        key: "path",
        columns: "dir, name, size, mod_time, parsed, media_id, episode, aired_episode, kind, locked, ignored, match_score",
        rows: "locked = 1 OR ignored = 1",
        merge: Merge::Matches,
    },
];

const RULES: &str = "autodownload_rules";
const GRABBED: &str = "autodownload_items";

type Rows = Vec<Value>;

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Backup {
    /// The version of this format, by the name this program had first.
    #[serde(rename = "sabiko", skip_serializing_if = "is_zero")]
    format: u32,
    /// The same of the Electron Aniko's.
    #[serde(rename = "kumo", skip_serializing_if = "is_zero")]
    electron: u32,
    version: String,
    pub created_at: i64,
    /// Whether it has the AniList login and the torrent clients' passwords.
    logins: bool,
    settings: Value,
    kv: BTreeMap<String, Value>,
    history: Rows,
    tables: BTreeMap<String, Rows>,
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

impl Backup {
    /// Of what's here now.
    pub fn new(db: &Db, settings: &Settings, logins: bool) -> Result<Self> {
        let mut settings = settings.clone();
        if !logins {
            settings.qbittorrent.password.clear();
            settings.transmission.password.clear();
        }
        let mut conn = db.conn();
        // All of it as it is at one moment.
        let tx = conn.transaction()?;
        let kv = read(&tx, "kv", "key, value", KV)?.into_iter();
        let kv = kv.filter_map(|row| {
            let value = serde_json::from_str(row["value"].as_str()?).ok()?;
            Some((row["key"].as_str()?.to_owned(), value))
        });
        let mut kv: BTreeMap<String, Value> = kv.collect();
        if logins {
            let token = read(&tx, "kv", "value", "key = 'anilist_token'")?;
            let token = token.first().and_then(|row| row["value"].as_str());
            let token = token.and_then(|token| serde_json::from_str(token).ok());
            kv.extend(token.map(|token| (TOKEN.to_owned(), token)));
        }
        let watched = "media_id AS mediaId, episode, position, duration, source,
                       updated_at AS updatedAt";
        let mut tables = BTreeMap::new();
        for table in &TABLES {
            let columns = format!("{}, {}", table.key, table.columns);
            let rows = read(&tx, table.name, &columns, table.rows)?;
            tables.insert(table.name.to_owned(), rows);
        }
        let columns = "key, rule_id, title, created_at";
        tables.insert(RULES.to_owned(), read(&tx, RULES, "id, data", "1")?);
        tables.insert(GRABBED.to_owned(), read(&tx, GRABBED, columns, "1")?);
        Ok(Self {
            format: FORMAT,
            version: VERSION.to_owned(),
            created_at: unix_now(),
            logins,
            settings: serde_json::to_value(settings).unwrap_or_default(),
            kv,
            history: read(&tx, "watch_history", watched, "1")?,
            tables,
            ..Self::default()
        })
    }

    pub fn open(path: &Path) -> Result<Self> {
        if fs::metadata(path)?.len() > LARGEST as u64 {
            return Err(Error::new("That file is too big to be a backup."));
        }
        Self::read(&fs::read(path)?)
    }

    pub fn read(file: &[u8]) -> Result<Self> {
        let not_one = || Error::new("That isn't a backup of Aniko.");
        let backup: Self = serde_json::from_slice(file).map_err(|_| not_one())?;
        match backup.format.max(backup.electron) {
            0 => Err(not_one()),
            1..=FORMAT => Ok(backup),
            _ => Err(Error(format!(
                "That backup was made by a newer version ({}): update Aniko first.",
                backup.version
            ))),
        }
    }

    /// Writes it to a file that only the user can read.
    pub fn save(&self, path: &Path) -> Result<()> {
        let dir = path.parent().unwrap_or(Path::new("."));
        // Next to it first: a full disk leaves an older one as it was.
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(to_json(self).as_bytes())?;
        file.persist(path).map_err(|e| Error(e.to_string()))?;
        Ok(())
    }

    /// Which app it's from.
    pub fn origin(&self) -> String {
        format!("Aniko {}", self.version)
    }

    /// What's in it, in words.
    pub fn contents(&self) -> Vec<String> {
        let table = |name: &str| self.tables.get(name).map_or(0, Vec::len);
        let playlists = self.kv.keys().filter(|key| key.starts_with("playlist:"));
        let counts = [
            (self.history.len(), "watched episode"),
            (playlists.count(), "playlist"),
            (table("extensions"), "extension"),
            (table(RULES), "auto download rule"),
        ];
        let mut contents = vec!["Your settings".to_owned()];
        for (n, noun) in counts.into_iter().filter(|(n, _)| *n > 0) {
            contents.push(count(n, noun));
        }
        if let n @ 1.. = table("local_list") {
            contents.push(format!("{} on your list here", count(n, "title")));
        }
        if self.logins {
            contents.push("Your logins".to_owned());
        }
        contents
    }

    /// Merges it into what's here, but for the settings and the login.
    fn restore(&self, db: &Db) -> Result<()> {
        let mut conn = db.conn();
        let tx = conn.transaction()?;
        for (key, value) in &self.kv {
            if key == HIDDEN || is_kept(key) {
                // Those hidden here and there both stay hidden.
                let merged = if key == HIDDEN {
                    "UPDATE SET value = json_patch(excluded.value, value)"
                } else {
                    "NOTHING"
                };
                let sql = format!(
                    "INSERT INTO kv(key, value) VALUES(?1, ?2) ON CONFLICT(key) DO {merged}"
                );
                tx.execute(&sql, params![key, value.to_string()])?;
            }
        }
        let history = Table {
            name: "watch_history",
            key: "media_id, episode",
            columns: "position, duration, source, updated_at",
            rows: "1",
            merge: Merge::Newer,
        };
        let rename = |row: &Value| {
            let mut row = row.clone();
            row["media_id"] = row["mediaId"].take();
            row["updated_at"] = row["updatedAt"].take();
            row
        };
        write(
            &tx,
            &history,
            &self.history.iter().map(rename).collect::<Rows>(),
        )?;
        for table in &TABLES {
            let Some(rows) = self.tables.get(table.name) else {
                continue;
            };
            if table.merge == Merge::Matches {
                // One that isn't on this computer would only be a ghost.
                let is_here = |row: &&Value| row["path"].as_str().is_some_and(is_file);
                let rows: Rows = rows.iter().filter(is_here).cloned().collect();
                write(&tx, table, &rows)?;
            } else {
                write(&tx, table, rows)?;
            }
        }
        self.restore_rules(&tx)?;
        tx.commit()?;
        Ok(())
    }

    /// A rule that's the same as one here is that one; the others get numbers
    /// of their own, which what they downloaded follows.
    fn restore_rules(&self, tx: &Transaction<'_>) -> Result<()> {
        let rows = |name| self.tables.get(name).into_iter().flatten();
        let mut ids: HashMap<i64, i64> = HashMap::new();
        for rule in rows(RULES) {
            let (Some(id), Some(data)) = (rule["id"].as_i64(), rule["data"].as_str()) else {
                continue;
            };
            let same = "SELECT id FROM autodownload_rules WHERE data = ?1";
            let same: Option<i64> = tx.query_row(same, [data], |row| row.get(0)).optional()?;
            let here = if let Some(same) = same {
                same
            } else {
                tx.execute("INSERT INTO autodownload_rules(data) VALUES(?1)", [data])?;
                tx.last_insert_rowid()
            };
            ids.insert(id, here);
        }
        for item in rows(GRABBED) {
            let Some(rule) = item["rule_id"].as_i64().and_then(|id| ids.get(&id)) else {
                continue;
            };
            tx.execute(
                "INSERT OR IGNORE INTO autodownload_items(key, rule_id, title, created_at)
                 VALUES(?1, ?2, ?3, ?4)",
                params![
                    item["key"].as_str(),
                    rule,
                    item["title"].as_str(),
                    item["created_at"].as_i64()
                ],
            )?;
        }
        Ok(())
    }

    /// Its settings, with those of `here` that belong to this computer, or
    /// that it doesn't have.
    fn settings(&self, here: &Settings) -> Settings {
        let mut settings = if self.format > 0 {
            serde_json::from_value(self.settings.clone()).unwrap_or_else(|_| here.clone())
        } else {
            import::convert_settings(self.settings.clone())
        };
        let library = &mut settings.library;
        library.folders.retain(|folder| folder.is_dir());
        for folder in &here.library.folders {
            library.add_folder(folder.clone());
        }
        if !library.download_dir.is_dir() {
            library.download_dir.clone_from(&here.library.download_dir);
        }
        if !schedule::dir(&settings.backup).is_dir() {
            settings.backup.dir.clone_from(&here.backup.dir);
        }
        for (client, here) in [
            (&mut settings.qbittorrent, &here.qbittorrent),
            (&mut settings.transmission, &here.transmission),
        ] {
            if client.password.is_empty() {
                client.password.clone_from(&here.password);
            }
        }
        settings.sanitized()
    }
}

/// Whether a backup has it, as [`KV`] says.
fn is_kept(key: &str) -> bool {
    let kept = ["playlist:", "watch-order:", "manga-position:"];
    kept.iter().any(|start| key.starts_with(start))
}

fn is_file(path: &str) -> bool {
    Path::new(path).is_file()
}

/// The rows of a table as objects.
fn read(tx: &Transaction<'_>, table: &str, columns: &str, rows: &str) -> Result<Rows> {
    let mut stmt = tx.prepare(&format!("SELECT {columns} FROM {table} WHERE {rows}"))?;
    let names: Vec<String> = stmt.column_names().map(str::to_owned).collect();
    let rows = stmt.query_map([], |row| {
        let values = names.iter().enumerate().map(|(index, name)| {
            use rusqlite::types::Value as Sql;
            let value = match row.get::<_, Sql>(index)? {
                Sql::Null | Sql::Blob(_) => Value::Null,
                Sql::Integer(n) => n.into(),
                Sql::Real(n) => n.into(),
                Sql::Text(text) => text.into(),
            };
            Ok((name.clone(), value))
        });
        values.collect::<rusqlite::Result<serde_json::Map<_, _>>>()
    })?;
    let rows = rows.map(|row| row.map(Value::Object));
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// Merges rows into a table. Those that lack something are left out.
fn write(tx: &Transaction<'_>, table: &Table, rows: &[Value]) -> Result<()> {
    let Table {
        name, key, columns, ..
    } = table;
    let all = format!("{key}, {columns}");
    let from: Vec<String> = all
        .split(", ")
        .map(|column| format!("json_extract(row.value, '$.{column}')"))
        .collect();
    let updates: Vec<String> = columns
        .split(", ")
        .map(|column| format!("{column} = excluded.{column}"))
        .collect();
    let updates = updates.join(", ");
    let merge = match table.merge {
        Merge::Here => "NOTHING".to_owned(),
        Merge::Newer => {
            format!("UPDATE SET {updates} WHERE excluded.updated_at > {name}.updated_at")
        }
        Merge::Matches => {
            format!("UPDATE SET {updates} WHERE {name}.locked = 0 AND {name}.ignored = 0")
        }
    };
    let sql = format!(
        "INSERT OR IGNORE INTO {name}({all})
         SELECT {} FROM json_each(?1) AS row WHERE true
         ON CONFLICT({key}) DO {merge}",
        from.join(", ")
    );
    tx.execute(&sql, [to_json(rows)])?;
    Ok(())
}

/// A name for a backup made today.
pub fn file_name() -> String {
    format!("aniko-backup-{}.json", Local::now().format("%Y-%m-%d"))
}

/// Where what was here before a backup was put back is kept.
fn copies_dir() -> PathBuf {
    paths::data_dir().join("backups")
}

/// Puts a backup back, after keeping what's here now. Aniko has to start
/// again after.
pub fn restore(backend: &std::sync::Arc<Backend>, backup: &Backup) -> Result<()> {
    let dir = copies_dir();
    paths::create_private_dir(&dir)?;
    let name = format!("before-{}.json", Local::now().format("%Y-%m-%d-%H%M%S"));
    let here = backend.settings();
    Backup::new(&backend.db, &here, true)?.save(&dir.join(name))?;
    forget_old(&dir, "before-", KEPT_COPIES)?;

    backup.restore(&backend.db)?;
    if let Some(token) = backup.kv.get(TOKEN).and_then(Value::as_str)
        && backend.anilist.viewer().is_none()
    {
        // Not worth stopping for: logging in by hand does the same.
        if let Err(e) = backend.anilist.login(token) {
            crate::log!("backup: login: {e}");
        }
    }
    backend.save_settings(backup.settings(&here));
    Ok(())
}

/// Keeps so many of the files whose names begin like this and end with their
/// date.
fn forget_old(dir: &Path, name: &str, kept: usize) -> Result<()> {
    let entries = fs::read_dir(dir)?.flatten().map(|entry| entry.path());
    let is_copy = |path: &PathBuf| {
        let file = path.file_name().unwrap_or_default().to_string_lossy();
        file.starts_with(name) && file.ends_with(".json")
    };
    let mut copies: Vec<PathBuf> = entries.filter(is_copy).collect();
    copies.sort();
    let old = copies.len().saturating_sub(kept);
    for path in &copies[..old] {
        fs::remove_file(path)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watched(db: &Db, episode: i32, position: f64, updated_at: i64) {
        let sql = "INSERT INTO watch_history VALUES(1, ?1, ?2, 1400, 'local', ?3, 0)";
        let row = params![episode, position, updated_at];
        db.conn().execute(sql, row).unwrap();
    }

    fn position(db: &Db, episode: i32) -> f64 {
        let sql = "SELECT position FROM watch_history WHERE episode = ?1";
        db.conn().query_row(sql, [episode], |r| r.get(0)).unwrap()
    }

    fn count_of(db: &Db, table: &str) -> i64 {
        let sql = format!("SELECT COUNT(*) FROM {table}");
        db.conn().query_row(&sql, [], |r| r.get(0)).unwrap()
    }

    /// Through a file, as it would go.
    fn saved(backup: &Backup) -> Backup {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("backup.json");
        backup.save(&path).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&path).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        Backup::open(&path).unwrap()
    }

    #[test]
    fn merges_with_what_is_here() {
        let there = Db::in_memory();
        watched(&there, 1, 100.0, 10);
        watched(&there, 2, 200.0, 30);
        watched(&there, 3, 300.0, 5);
        there.set_kv("playlist:a", "list").unwrap();
        there
            .set_kv(HIDDEN, &serde_json::json!({ "1": { "episode": 2 } }))
            .unwrap();
        there.set_kv("notify:aired", "not kept").unwrap();
        let rules = "INSERT INTO autodownload_rules(id, data) VALUES(4, 'same'), (5, 'new');
            INSERT INTO autodownload_items VALUES('grabbed', 5, 'Show', 1);";
        there.conn().execute_batch(rules).unwrap();
        let backup = saved(&Backup::new(&there, &Settings::default(), false).unwrap());

        let here = Db::in_memory();
        watched(&here, 1, 111.0, 20);
        watched(&here, 2, 222.0, 20);
        here.set_kv(HIDDEN, &serde_json::json!({ "7": { "episode": 1 } }))
            .unwrap();
        let rules = "INSERT INTO autodownload_rules(id, data) VALUES(1, 'same'), (5, 'mine')";
        here.conn().execute_batch(rules).unwrap();
        // The second time changes nothing.
        for _ in 0..2 {
            backup.restore(&here).unwrap();
            let positions = [1, 2, 3].map(|episode| position(&here, episode));
            assert_eq!(positions, [111.0, 200.0, 300.0]);
            assert!(here.get_kv::<String>("playlist:a").is_some());
            assert!(here.get_kv::<String>("notify:aired").is_none());
            let hidden: Value = here.get_kv(HIDDEN).unwrap();
            assert_eq!(hidden.as_object().unwrap().len(), 2);
            assert_eq!(count_of(&here, RULES), 3);
            let rule = "SELECT data FROM autodownload_items JOIN autodownload_rules
                ON rule_id = id";
            let rule: String = here.conn().query_row(rule, [], |r| r.get(0)).unwrap();
            assert_eq!(rule, "new");
        }
    }

    #[test]
    fn keeps_passwords_only_when_asked() {
        let db = Db::in_memory();
        db.set_kv(TOKEN, "secret").unwrap();
        let mut settings = Settings::default();
        settings.qbittorrent.password = "secret".into();
        let without = Backup::new(&db, &settings, false).unwrap();
        assert!(!to_json(&without).contains("secret"));
        let with = Backup::new(&db, &settings, true).unwrap();
        assert_eq!(with.kv[TOKEN], "secret");
        // Without them, those here stay.
        assert_eq!(without.settings(&settings).qbittorrent.password, "secret");
    }

    #[test]
    fn restores_one_of_when_there_was_a_page_for_browsers() {
        for shares in [true, false] {
            let mut backup = Backup::new(&Db::in_memory(), &Settings::default(), false).unwrap();
            backup.settings["server"] = serde_json::json!({
                "webUi": true, "allowLan": true, "port": 5000, "password": "secret",
            });
            backup.settings["sharing"]["enabled"] = shares.into();
            backup.settings["ui"]["theme"] = "black".into();
            let settings = backup.settings(&Settings::default());
            assert_eq!(settings.server.port, 5000);
            assert_eq!(settings.sharing.enabled, shares);
            assert_eq!(settings.ui.theme, "black");
        }
    }

    #[test]
    fn reads_what_aniko_saves() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("aniko.json");
        let file = serde_json::json!({
            "kumo": 1, "version": "3.0.69", "createdAt": 5, "logins": false,
            "settings": { "library": { "dir": dir.path() }, "ui": { "titleLanguage": "romaji" } },
            "kv": {},
            "history": [{
                "mediaId": 1, "episode": 2, "position": 3.5, "duration": 9,
                "source": "local", "updatedAt": 7, "seq": 3,
            }],
            "tables": {
                "extensions": [{ "id": "x" }],
                "manga_progress": [{ "media_id": 1 }],
            },
        });
        fs::write(&path, file.to_string()).unwrap();
        let backup = Backup::open(&path).unwrap();
        assert_eq!(backup.origin(), "Aniko 3.0.69");
        let db = Db::in_memory();
        backup.restore(&db).unwrap();
        assert_eq!(position(&db, 2), 3.5);
        // It lacks what an extension needs.
        assert_eq!(count_of(&db, "extensions"), 0);
        let settings = backup.settings(&Settings::default());
        assert_eq!(settings.library.folders, [dir.path()]);

        fs::write(&path, "{}").unwrap();
        assert!(Backup::open(&path).is_err());
    }
}
