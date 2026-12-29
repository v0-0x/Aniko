//! The settings the page shows.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Json, Router};
use serde_json::{Map, Value, json};

use super::Of;
use crate::backend::Backend;
use crate::downloads::{QUALITIES, download_dir};
use crate::server::reply::{Answer, Failure, json, work};
use crate::settings::Settings;
use crate::util::Error;
use crate::{online, torrents};

/// A section of the settings with what the page has of it; without any keys
/// it's a setting by itself.
type Section = (&'static str, &'static [&'static str]);

/// What the page can change: nothing that only computers have, and not where
/// it's served itself.
const SHOWN: &[Section] = &[
    (
        "playback",
        &[
            "autoUpdateProgress",
            "completionThreshold",
            "resumePlayback",
            "autoPlayNext",
            "rememberTracks",
            "preferredAudioLang",
            "preferredSubLang",
            "skipIntroAniSkip",
            "skipOutroAniSkip",
            "skipRecapAniSkip",
            "skipFiller",
            "volumeBoost",
            "stats",
            "subtitles",
        ],
    ),
    (
        "ui",
        &[
            "theme",
            "accent",
            "titleLanguage",
            "blurUnwatched",
            "hideAdult",
            "cardSize",
            "reducedMotion",
            "holiday",
            "holidayEffects",
            "homeOrder",
            "homeHidden",
            "muteNotices",
        ],
    ),
    ("offline", &[]),
    (
        "sharing",
        &[
            "enabled",
            "name",
            "downloadTo",
            "autoSync",
            "syncPrefs",
            "syncLists",
            "removeWatched",
        ],
    ),
    (
        "library",
        &[
            "off",
            "folders",
            "downloadDir",
            "autoRefresh",
            "refreshOnStartup",
            "matchThreshold",
            "matchOutsideList",
            "ignorePatterns",
        ],
    ),
    (
        "aniCli",
        &["defaultMode", "quality", "downloader", "downloadDir"],
    ),
    ("onlineStream", &["enabled", "defaultProvider"]),
    (
        "torrent",
        &[
            "defaultClient",
            "defaultProvider",
            "preferredResolution",
            "createSubfolder",
            "showActiveCount",
            "autoDownloader",
            "autoDownloadMinutes",
        ],
    ),
    ("qbittorrent", TORRENT_CLIENT),
    ("transmission", TORRENT_CLIENT),
    (
        "manga",
        &[
            "enabled",
            "defaultProvider",
            "readingMode",
            "direction",
            "dir",
        ],
    ),
    ("extensions", &["autoUpdate", "marketplaceUrl"]),
    ("anilist", &["clientId"]),
    ("notify", &["newEpisodes", "downloads"]),
    ("updates", &["beta"]),
];

const TORRENT_CLIENT: &[&str] = &[
    "host", "port", "useHttps", "username", "password", "tags", "category",
];

pub fn routes() -> Router<Arc<Backend>> {
    Router::new().route("/api/settings", get(show).post(change))
}

/// The settings the page has.
fn shown(settings: &Settings) -> Value {
    let all = json!(settings);
    let mut shown = Map::new();
    for (section, keys) in SHOWN {
        if keys.is_empty() {
            shown.insert((*section).to_owned(), all[section].clone());
        }
        for key in *keys {
            let part = shown.entry(*section).or_insert_with(|| json!({}));
            part[*key] = all[section][key].clone();
        }
    }
    shown.into()
}

/// The settings with what's changed in them.
fn changed(settings: &Settings, changes: &Value) -> Answer<Settings> {
    let odd = || Error::new("Those aren't settings.");
    let mut all = json!(settings);
    for (section, part) in changes.as_object().ok_or_else(odd)? {
        let check = |key: Option<&str>| {
            let mut of_name = SHOWN.iter().filter(|(name, _)| name == section);
            let is_it = |keys: &[&str]| key.map_or(keys.is_empty(), |key| keys.contains(&key));
            if of_name.any(|(_, keys)| is_it(keys)) {
                return Ok(());
            }
            Err(Failure::missing("There's no such setting."))
        };
        let Some(part) = part.as_object() else {
            check(None)?;
            all[section] = part.clone();
            continue;
        };
        for (key, value) in part {
            check(Some(key))?;
            all[section][key] = value.clone();
        }
    }
    let new: Settings = serde_json::from_value(all).map_err(|e| {
        let text = format!("That can't be set: {e}");
        Failure::new(StatusCode::BAD_REQUEST, text)
    })?;
    Ok(new.sanitized())
}

async fn show(State(backend): Of) -> Answer<Json<Value>> {
    json(backend, move |b| {
        let named = |all: Vec<(String, String)>| -> Vec<Value> {
            let all = all.into_iter();
            all.map(|(id, name)| json!({"id": id, "name": name}))
                .collect()
        };
        let manga = b.extensions.manga_providers();
        let manga = manga
            .iter()
            .map(|p| json!({"id": p.id(), "name": p.name()}));
        let settings = b.settings();
        let home_rows = settings.ui.home_rows().into_iter();
        let home_rows: Vec<_> = home_rows
            .map(|row| json!({"id": row.id(), "name": row.name()}))
            .collect();
        Ok(json!({
            "settings": shown(&settings),
            "homeRows": home_rows,
            "qualities": QUALITIES,
            "downloadDir": download_dir(&settings.library),
            "onlineProviders": named(online::providers(b)),
            "torrentProviders": named(torrents::providers(b)),
            "mangaProviders": manga.collect::<Vec<_>>(),
        }))
    })
    .await
}

async fn change(State(backend): Of, Json(changes): Json<Value>) -> Answer<Json<Value>> {
    work(backend, move |b| {
        let mut answer = Ok(());
        b.change_settings(|settings| match changed(settings, &changes) {
            Ok(new) => *settings = new,
            Err(e) => answer = Err(e),
        });
        answer?;
        Ok(Json(shown(&b.settings())))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_only_settings_there_are() {
        let all = serde_json::to_value(Settings::default()).unwrap();
        for (section, keys) in SHOWN {
            assert!(all.get(section).is_some(), "{section}");
            for key in *keys {
                assert!(all[section].get(key).is_some(), "{section}.{key}");
            }
        }
    }

    #[test]
    fn has_only_the_pages_settings() {
        let settings = Settings::default();
        let change = |changes: Value| changed(&settings, &changes).map_err(|e| e.0);
        let volume = json!({"playback": {"volumeBoost": true}});
        assert!(change(volume).unwrap().playback.volume_boost);
        assert!(change(json!({"offline": true})).unwrap().offline);
        for other in [
            json!({"server": {"port": 5000}}),
            json!({"transcode": {"ffmpegPath": "/bin/sh"}}),
            json!({"aniCli": {"path": "/bin/sh"}}),
            json!({"qbittorrent": {"executable": "/bin/sh"}}),
            json!({"playback": 1}),
        ] {
            assert_eq!(change(other.clone()).unwrap_err(), 404, "{other}");
        }
        let shown = shown(&settings);
        for section in ["server", "transcode", "mpv", "desktop"] {
            assert!(shown.get(section).is_none(), "{section}");
        }
    }
}
