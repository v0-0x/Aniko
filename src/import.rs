//! Brings a library over from the Electron Aniko, once, on the first start.
//!
//! Aniko's database is only read. Both apps keep their own copy afterwards,
//! so they can be used side by side.

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::db::Db;
use crate::settings::Settings;
use crate::util::{Error, Result};

const IMPORTED: &str = "aniko-import";

/// What's copied: each table's columns, and which of its rows.
const TABLES: [(&str, &str, &str); 7] = [
    (
        "kv",
        "key, value",
        "key IN ('anilist_token', 'anilist_viewer', 'continue-hidden')",
    ),
    (
        "cache",
        "key, value, expires_at",
        "key = 'collection:ANIME' OR key LIKE 'media:%' OR key LIKE 'media-lite:%' OR key LIKE 'anizip:%'",
    ),
    (
        "local_files",
        "path, dir, name, size, mod_time, parsed, media_id, episode, aired_episode, kind, locked, ignored, match_score",
        "1",
    ),
    (
        "watch_history",
        "media_id, episode, position, duration, source, updated_at",
        "1",
    ),
    (
        "track_prefs",
        "media_id, audio_lang, audio_title, audio_index, sub_lang, sub_title, sub_index, sub_off, stream_mode, updated_at",
        "1",
    ),
    (
        "local_list",
        "media_id, type, status, progress, score, repeat, media, updated_at",
        "type = 'ANIME'",
    ),
    (
        "stream_mappings",
        "provider, media_id, mode, value",
        "provider = 'ani-cli'",
    ),
];

/// Copies Aniko's data unless that was done before. Says whether it did.
pub fn import_once(db: &Db, aniko_db: &Path) -> Result<bool> {
    if db.get_kv::<bool>(IMPORTED).is_some() {
        return Ok(false);
    }
    import(db, aniko_db)?;
    db.set_kv(IMPORTED, &true)?;
    Ok(true)
}

fn import(db: &Db, aniko_db: &Path) -> Result<()> {
    let settings = {
        let mut conn = db.conn();
        let path = aniko_db
            .to_str()
            .ok_or_else(|| Error::new("Aniko's data folder has a name that isn't text"))?;
        conn.execute("ATTACH DATABASE ?1 AS aniko", [path])?;
        let copied = copy_tables(&mut conn);
        conn.execute_batch("DETACH DATABASE aniko")?;
        copied?
    };
    if let Some(raw) = settings.and_then(|raw| serde_json::from_str(&raw).ok()) {
        convert_settings(raw).save(db)?;
    }
    Ok(())
}

/// Copies the rows in one transaction, and returns Aniko's settings.
fn copy_tables(conn: &mut rusqlite::Connection) -> Result<Option<String>> {
    let tx = conn.transaction()?;
    for (table, columns, rows) in TABLES {
        tx.execute(
            &format!(
                "INSERT OR REPLACE INTO main.{table}({columns})
                 SELECT {columns} FROM aniko.{table} WHERE {rows}"
            ),
            [],
        )?;
    }
    let settings = tx
        .query_row(
            "SELECT value FROM aniko.kv WHERE key = 'settings'",
            [],
            |r| r.get(0),
        )
        .ok();
    tx.commit()?;
    Ok(settings)
}

/// Most settings have the same names in both apps; these don't.
fn convert_settings(aniko: Value) -> Settings {
    let library = &aniko["library"];
    let mut folders: Vec<PathBuf> = Vec::new();
    if library["off"] != Value::Bool(true) {
        let extra = library["extraDirs"].as_array().into_iter().flatten();
        for dir in std::iter::once(&library["dir"]).chain(extra) {
            let dir = dir.as_str().map(expand_home).unwrap_or_default();
            if !dir.as_os_str().is_empty() && !folders.contains(&dir) {
                folders.push(dir);
            }
        }
    }
    let hide_adult = aniko["anilist"]["hideAdult"].as_bool();
    let mut settings: Settings = serde_json::from_value(aniko).unwrap_or_default();
    settings.library.folders = folders;
    if let Some(hide) = hide_adult {
        settings.ui.hide_adult = hide;
    }
    settings.sanitized()
}

fn expand_home(path: &str) -> PathBuf {
    match path.strip_prefix("~/") {
        Some(rest) => crate::paths::home().join(rest),
        None => PathBuf::from(path),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::StreamMode;

    #[test]
    fn copies_what_sabiko_uses_once() {
        let dir = tempfile::tempdir().unwrap();
        let aniko_path = dir.path().join("aniko.db");
        let aniko = Db::open(&aniko_path).unwrap();
        aniko
            .set_kv(
                "settings",
                &serde_json::json!({
                    "library": {"dir": "/anime", "extraDirs": ["/more", "/anime"]},
                    "playback": {"defaultPlayer": "mpv", "autoPlayNext": true},
                    "aniCli": {"defaultMode": "dub"},
                    "anilist": {"hideAdult": false},
                    "ui": {"colorTheme": "black", "titleLanguage": "romaji"},
                }),
            )
            .unwrap();
        aniko.set_kv("anilist_token", "secret").unwrap();
        aniko.set_kv("share_key", "not ours").unwrap();
        aniko
            .conn()
            .execute(
                "INSERT INTO watch_history VALUES(1, 2, 300, 1400, 'local', 5)",
                [],
            )
            .unwrap();

        let db = Db::in_memory();
        assert_eq!(import_once(&db, &aniko_path), Ok(true));
        assert_eq!(import_once(&db, &aniko_path), Ok(false));

        let settings = Settings::load(&db);
        assert_eq!(
            settings.library.folders,
            [PathBuf::from("/anime"), "/more".into()]
        );
        assert!(settings.playback.auto_play_next);
        assert!(!settings.ui.hide_adult);
        assert_eq!(settings.ani_cli.default_mode, StreamMode::Dub);
        assert_eq!(
            db.get_kv::<String>("anilist_token").as_deref(),
            Some("secret")
        );
        assert_eq!(db.get_kv::<String>("share_key"), None);
        let rows: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM watch_history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }
}
