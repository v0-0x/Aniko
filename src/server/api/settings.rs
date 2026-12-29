//! The settings the page shows. Other devices can't change how this computer
//! is set up, or see its password.

use std::sync::Arc;

use axum::extract::State;
use axum::http::header::SET_COOKIE;
use axum::http::{HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use axum::{Extension, Json, Router};
use qrcodegen::{QrCode, QrCodeEcc};
use serde_json::{Map, Value, json};

use super::Of;
use crate::backend::Backend;
use crate::downloads::{QUALITIES, download_dir};
use crate::server::guard::Caller;
use crate::server::home;
use crate::server::login::cookie;
use crate::server::reply::{Answer, Failure, json, only_here, work};
use crate::server::transcode;
use crate::settings::{HwAccel, Settings};
use crate::util::Error;
use crate::{online, torrents};

/// A section of the settings with what the page has of it; without any keys
/// it's a setting by itself.
type Section = (&'static str, &'static [&'static str]);

/// What everyone who may use the page can change.
const OPEN: &[Section] = &[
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
            "screen",
            "streamScreen",
            "hardwareDecoding",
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
    ("aniCli", &["defaultMode", "quality", "downloader"]),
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
    (
        "manga",
        &["enabled", "defaultProvider", "readingMode", "direction"],
    ),
    ("notify", &["newEpisodes", "downloads"]),
    (
        "library",
        &[
            "autoRefresh",
            "refreshOnStartup",
            "matchThreshold",
            "matchOutsideList",
            "ignorePatterns",
        ],
    ),
    ("transcode", &["mode", "hwAccel", "preset"]),
    ("mpv", &["fullscreen"]),
    ("discord", &["richPresence"]),
    ("extensions", &["autoUpdate"]),
];

const TORRENT_CLIENT: &[&str] = &[
    "host",
    "port",
    "useHttps",
    "username",
    "password",
    "executable",
    "tags",
    "category",
];

/// What can only be changed at this computer. That it has a page isn't there:
/// it couldn't be turned on again from it.
const HERE: &[Section] = &[
    ("server", &["allowLan", "port", "password"]),
    ("transcode", &["ffmpegPath", "ffprobePath", "vaapiNode"]),
    ("offline", &[]),
    (
        "sharing",
        &[
            "enabled",
            "name",
            "downloadTo",
            "keepAwake",
            "autoSync",
            "syncPrefs",
            "syncLists",
            "removeWatched",
        ],
    ),
    ("library", &["off", "folders", "downloadDir"]),
    ("mpv", &["path", "extraArgs"]),
    ("aniCli", &["path", "downloadDir"]),
    ("qbittorrent", TORRENT_CLIENT),
    ("transmission", TORRENT_CLIENT),
    ("manga", &["dir"]),
    ("extensions", &["marketplaceUrl"]),
    ("anilist", &["clientId"]),
    ("discord", &["clientId"]),
    ("updates", &["beta"]),
    ("desktop", &["keepRunning", "freeWhenLocked"]),
    (
        "sharing",
        &[
            "enabled",
            "name",
            "downloadTo",
            "keepAwake",
            "autoSync",
            "syncPrefs",
            "syncLists",
        ],
    ),
];

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route("/api/settings", get(show).post(change))
        .route("/api/network", get(network))
}

fn sections(is_here: bool) -> impl Iterator<Item = &'static Section> {
    OPEN.iter().chain(HERE.iter().filter(move |_| is_here))
}

/// The settings the page has.
fn shown(settings: &Settings, is_here: bool) -> Value {
    let all = json!(settings);
    let mut shown = Map::new();
    for (section, keys) in sections(is_here) {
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
fn changed(settings: &Settings, changes: &Value, caller: Caller) -> Answer<Settings> {
    let odd = || Error::new("Those aren't settings.");
    let mut all = json!(settings);
    for (section, part) in changes.as_object().ok_or_else(odd)? {
        let of_name = |sections: &'static [Section]| {
            let mut of_name = sections.iter().filter(|(name, _)| name == section);
            move |key: Option<&str>| {
                of_name.any(|(_, keys)| key.map_or(keys.is_empty(), |key| keys.contains(&key)))
            }
        };
        let check = |key: Option<&str>| {
            if of_name(OPEN)(key) {
                return Ok(());
            }
            if of_name(HERE)(key) {
                return only_here(caller);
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

async fn show(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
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
            "settings": shown(&settings, caller.is_here()),
            "homeRows": home_rows,
            "qualities": QUALITIES,
            "hardware": HwAccel::choices(settings.transcode.hw_accel),
            "downloadDir": download_dir(&settings.library),
            "onlineProviders": named(online::providers(b)),
            "torrentProviders": named(torrents::providers(b)),
            "mangaProviders": manga.collect::<Vec<_>>(),
        }))
    })
    .await
}

async fn change(
    State(backend): Of,
    Extension(caller): Extension<Caller>,
    Json(changes): Json<Value>,
) -> Answer<Response> {
    work(backend, move |b| {
        let before = b.settings();
        let mut answer = Ok(());
        b.change_settings(|settings| match changed(settings, &changes, caller) {
            Ok(new) => *settings = new,
            Err(e) => answer = Err(e),
        });
        answer?;
        let after = b.settings();
        let mut answer = Json(shown(&after, caller.is_here())).into_response();
        // Who chose the password needn't give it right away.
        if after.server.password != before.server.password
            && let Some(session) = b.server.session(b)
        {
            let cookie =
                HeaderValue::try_from(cookie(&session)).map_err(|e| Error(e.to_string()))?;
            answer.headers_mut().insert(SET_COOKIE, cookie);
        }
        Ok(answer)
    })
    .await
}

/// An address as a square of dots: how many are in a row, and the dark ones as
/// the path of an SVG.
fn code(address: &str) -> Option<Value> {
    // Only a text that's far too long has none.
    let code = QrCode::encode_text(address, QrCodeEcc::Medium).ok()?;
    let mut path = String::new();
    for (x, y) in (0..code.size()).flat_map(|y| (0..code.size()).map(move |x| (x, y))) {
        if code.get_module(x, y) {
            path += &format!("M{x} {y}h1v1h-1z");
        }
    }
    Some(json!({"size": code.size(), "path": path}))
}

/// Where the page is for other devices, and what there's to convert videos
/// with.
async fn network(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, |b| {
        let port = b.server.port(b);
        let addresses = home::addresses(port);
        Ok(json!({
            // For a phone's camera.
            "code": addresses.first().and_then(|address| code(address)),
            "addresses": addresses,
            "trouble": b.server.trouble(),
            "programs": transcode::programs(&b.settings().transcode),
        }))
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn has_only_settings_there_are() {
        let all = serde_json::to_value(Settings::default()).unwrap();
        for (section, keys) in OPEN.iter().chain(HERE) {
            assert!(all.get(section).is_some(), "{section}");
            for key in *keys {
                assert!(all[section].get(key).is_some(), "{section}.{key}");
            }
        }
    }

    #[test]
    fn keeps_this_computers_settings_from_others() {
        let settings = Settings::default();
        let here = Caller::Here([127, 0, 0, 1].into());
        let home = Caller::Home([192, 168, 1, 4].into());
        let change = |changes: Value, caller| changed(&settings, &changes, caller).map_err(|e| e.0);
        let volume = json!({"playback": {"volumeBoost": true}});
        assert!(change(volume, home).unwrap().playback.volume_boost);
        let port = || json!({"server": {"port": 5000}});
        assert_eq!(change(port(), here).unwrap().server.port, 5000);
        assert_eq!(change(port(), home).unwrap_err(), 403);
        let offline = || json!({"offline": true});
        assert!(change(offline(), here).unwrap().offline);
        assert_eq!(change(offline(), home).unwrap_err(), 403);
        let folders = json!({"library": {"folders": ["/"]}});
        assert_eq!(change(folders, home).unwrap_err(), 403);
        let page = json!({"server": {"webUi": false}});
        assert_eq!(change(page, here).unwrap_err(), 404);
        let all = json!({"playback": 1});
        assert_eq!(change(all, here).unwrap_err(), 404);
        for section in ["server", "offline", "qbittorrent", "transmission"] {
            assert!(shown(&settings, false).get(section).is_none(), "{section}");
        }
        assert_eq!(shown(&settings, true)["server"]["port"], 43311);
    }
}
