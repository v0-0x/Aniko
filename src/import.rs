//! Brings a library over from the Electron Aniko, once, on the first start.
//!
//! That one's database is only read: who goes back to it finds everything as
//! it was.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::Value;

use crate::db::Db;
use crate::settings::{Holiday, LibrarySettings, ServerSettings, Settings, UiSettings};
use crate::util::{Error, Result};

const IMPORTED: &str = "aniko-import";

/// Set once what the first beta left behind was copied too.
const IMPORTED_REST: &str = "aniko-import-2";

/// The same for what the second had no use for.
const IMPORTED_LISTS: &str = "aniko-import-3";

/// A table's columns to copy, and which of its rows.
type Table = (&'static str, &'static str, &'static str);

const TABLES: [Table; 7] = [
    (
        "kv",
        "key, value",
        "key IN ('anilist_token', 'anilist_viewer', 'continue-hidden')
            OR key LIKE 'anilist_pending:%'
            OR key IN ('share:identity', 'share:peers', 'share:account', 'parental:received')",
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

/// What the first beta had no use for.
const REST: [Table; 7] = [
    (
        "local_list",
        "media_id, type, status, progress, score, repeat, media, updated_at",
        "type = 'MANGA'",
    ),
    (
        "stream_mappings",
        "provider, media_id, mode, value",
        "provider != 'ani-cli'",
    ),
    (
        "extensions",
        "id, manifest, payload, enabled, user_config, installed_at, updated_at",
        "1",
    ),
    ("extension_storage", "ext_id, key, value", "1"),
    ("autodownload_rules", "id, data", "1"),
    ("autodownload_items", "key, rule_id, title, created_at", "1"),
    // Where reading manga stopped.
    ("kv", "key, value", "key LIKE 'manga-position:%'"),
];

/// What came after that.
const LISTS: [Table; 1] = [(
    "kv",
    "key, value",
    "key LIKE 'playlist:%' OR key LIKE 'watch-order:%'",
)];

/// Whether there's something of the user's here that the other's would replace.
fn is_used(db: &Db) -> Result<bool> {
    let has_rows = "SELECT EXISTS(SELECT 1 FROM watch_history)
        OR EXISTS(SELECT 1 FROM local_files) OR EXISTS(SELECT 1 FROM local_list)
        OR EXISTS(SELECT 1 FROM kv WHERE key = 'anilist_token')";
    let has_rows = db.conn().query_row(has_rows, [], |r| r.get(0))?;
    Ok(has_rows || Settings::are_saved(db))
}

/// Copies the other Aniko's data on the first start, if there is any. Says
/// whether it did. One installed later is left alone: its data would replace
/// what's here by then.
pub fn import_once(db: &Db, aniko_db: Option<&Path>) -> Result<bool> {
    let is_first = db.get_kv::<bool>(IMPORTED).is_none();
    let Some(aniko_db) = aniko_db.filter(|_| !is_first || !is_used(db).unwrap_or(true)) else {
        for done in [IMPORTED, IMPORTED_REST, IMPORTED_LISTS] {
            db.set_kv(done, &true)?;
        }
        return Ok(false);
    };
    let mut has_copied = false;
    if is_first {
        if let Some(settings) = import(db, aniko_db, &TABLES)? {
            settings.save(db)?;
        }
        db.set_kv(IMPORTED, &true)?;
        has_copied = true;
    }
    if db.get_kv::<bool>(IMPORTED_REST).is_none() {
        if let Some(aniko) = import(db, aniko_db, &REST)? {
            // What the first beta had settings for may have been changed here.
            let here = Settings::load(db);
            let settings = Settings {
                library: LibrarySettings {
                    download_dir: aniko.library.download_dir,
                    ..here.library
                },
                playback: here.playback,
                ani_cli: here.ani_cli,
                desktop: here.desktop,
                updates: here.updates,
                ui: here.ui,
                ..aniko
            };
            settings.save(db)?;
        }
        db.set_kv(IMPORTED_REST, &true)?;
        has_copied = true;
    }
    if db.get_kv::<bool>(IMPORTED_LISTS).is_none() {
        import(db, aniko_db, &LISTS)?;
        db.set_kv(IMPORTED_LISTS, &true)?;
        has_copied = true;
    }
    Ok(has_copied)
}

/// Copies tables, and returns the other's settings as they'd be here.
fn import(db: &Db, aniko_db: &Path, tables: &[Table]) -> Result<Option<Settings>> {
    let settings = {
        let mut conn = db.conn();
        let path = aniko_db
            .to_str()
            .ok_or_else(|| Error::new("Aniko's data folder has a name that isn't text"))?;
        conn.execute("ATTACH DATABASE ?1 AS aniko", [path])?;
        let copied = copy_tables(&mut conn, tables);
        conn.execute_batch("DETACH DATABASE aniko")?;
        copied?
    };
    Ok(settings
        .and_then(|raw| serde_json::from_str(&raw).ok())
        .map(convert_settings))
}

/// Copies the rows in one transaction, and returns the other's settings.
fn copy_tables(conn: &mut rusqlite::Connection, tables: &[Table]) -> Result<Option<String>> {
    let tx = conn.transaction()?;
    for (table, columns, rows) in tables {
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

/// Most settings have the same names in both; these don't.
pub fn convert_settings(aniko: Value) -> Settings {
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
    let ui = aniko["ui"].clone();
    let offline = aniko["server"]["offline"] == Value::Bool(true);
    let is_beta = aniko["updates"]["channel"] == "beta";
    let mut settings = Settings::from_json(aniko);
    // It was for browsers.
    settings.server = ServerSettings::default();
    settings.updates.beta = is_beta;
    settings.library.folders = folders;
    settings.offline |= offline;
    convert_look(&ui, &mut settings.ui);
    settings.sanitized()
}

fn convert_look(aniko: &Value, ui: &mut UiSettings) {
    /// Saved as the default: not a choice.
    const NOT_CHOSEN: [&str; 2] = ["#7c6cf2", "#ff7eb6"];
    if let Some(theme) = aniko["colorTheme"].as_str() {
        ui.theme = theme.to_owned();
    }
    if let Some(accent) = aniko["accentColor"].as_str() {
        let accent = accent.to_lowercase();
        if !NOT_CHOSEN.contains(&accent.as_str()) {
            ui.accent = accent;
        }
    }
    if let Some(shows) = aniko["showAdult"].as_bool() {
        ui.hide_adult = !shows;
    }
    if let Some(moves) = aniko["seasonalEffects"].as_bool() {
        ui.holiday_effects = moves;
    }
    let holiday = Holiday::deserialize(&aniko["seasonal"]).ok();
    // By the date is the default.
    if let Some(holiday) = holiday.filter(|h| *h != Holiday::Auto) {
        ui.holiday = holiday;
    }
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
    fn copies_what_aniko_uses_once() {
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
                    "updates": {"channel": "stable"},
                    "ui": {
                        "colorTheme": "black",
                        "accentColor": "#7c6cf2",
                        "titleLanguage": "romaji",
                        "showAdult": true,
                        "seasonal": "halloween",
                        "seasonalEffects": false,
                    },
                }),
            )
            .unwrap();
        aniko.set_kv("anilist_token", "secret").unwrap();
        aniko.set_kv("share:identity", "known to others").unwrap();
        aniko.set_kv("session_secret", "not ours").unwrap();
        aniko.set_kv("playlist:a1", "a playlist").unwrap();
        aniko
            .conn()
            .execute(
                "INSERT INTO watch_history VALUES(1, 2, 300, 1400, 'local', 5, 0)",
                [],
            )
            .unwrap();

        let db = Db::in_memory();
        assert_eq!(import_once(&db, Some(&aniko_path)), Ok(true));
        assert_eq!(import_once(&db, Some(&aniko_path)), Ok(false));

        let settings = Settings::load(&db);
        assert_eq!(
            settings.library.folders,
            [PathBuf::from("/anime"), "/more".into()]
        );
        assert!(settings.playback.auto_play_next);
        assert!(!settings.updates.beta);
        assert!(!settings.ui.hide_adult);
        let ui = &settings.ui;
        assert_eq!((ui.theme.as_str(), ui.accent.as_str()), ("black", ""));
        let holiday = (ui.holiday, ui.holiday_effects);
        assert_eq!(holiday, (Holiday::Halloween, false));
        assert_eq!(settings.ani_cli.default_mode, StreamMode::Dub);
        assert_eq!(
            db.get_kv::<String>("anilist_token").as_deref(),
            Some("secret")
        );
        assert!(db.get_kv::<String>("share:identity").is_some());
        assert_eq!(db.get_kv::<String>("session_secret"), None);
        assert!(db.get_kv::<String>("playlist:a1").is_some());
        let rows: i64 = db
            .conn()
            .query_row("SELECT COUNT(*) FROM watch_history", [], |r| r.get(0))
            .unwrap();
        assert_eq!(rows, 1);
    }

    #[test]
    fn leaves_what_is_here_when_aniko_comes_later() {
        let dir = tempfile::tempdir().unwrap();
        let aniko_path = dir.path().join("aniko.db");
        let aniko = Db::open(&aniko_path).unwrap();
        aniko.set_kv("anilist_token", "of aniko").unwrap();
        let token = |db: &Db| db.get_kv::<String>("anilist_token");

        // Used since before this was noted.
        let used = Db::in_memory();
        used.set_kv("anilist_token", "of here").unwrap();
        assert_eq!(import_once(&used, Some(&aniko_path)), Ok(false));
        assert_eq!(token(&used).as_deref(), Some("of here"));

        // Installed after the first start.
        let new = Db::in_memory();
        assert_eq!(import_once(&new, None), Ok(false));
        assert_eq!(import_once(&new, Some(&aniko_path)), Ok(false));
        assert_eq!(token(&new), None);
    }
}
