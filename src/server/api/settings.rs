//! The settings the page shows. Other devices can't change how this computer
//! is set up, or see its password.

use std::sync::Arc;

use axum::extract::State;
use axum::http::StatusCode;
use axum::routing::get;
use axum::{Extension, Json, Router};
use serde_json::{Map, Value, json};

use super::Of;
use crate::backend::Backend;
use crate::server::guard::Caller;
use crate::server::home;
use crate::server::reply::{Answer, Failure, json, only_here};
use crate::server::transcode;
use crate::settings::Settings;
use crate::ui::theme::THEMES;
use crate::util::Error;
use crate::{online, torrents};

/// A section of the settings with what the page has of it.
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
        ],
    ),
    ("aniCli", &["defaultMode", "quality"]),
    ("onlineStream", &["enabled", "defaultProvider"]),
    (
        "torrent",
        &[
            "defaultProvider",
            "preferredResolution",
            "createSubfolder",
            "autoDownloader",
            "autoDownloadMinutes",
        ],
    ),
    (
        "manga",
        &["enabled", "defaultProvider", "readingMode", "direction"],
    ),
    ("notify", &["newEpisodes", "downloads"]),
    ("library", &["autoRefresh", "refreshOnStartup"]),
    ("transcode", &["mode", "hwAccel", "preset"]),
];

/// What can only be changed at this computer. That it has a page isn't there:
/// it couldn't be turned on again from it.
const HERE: &[Section] = &[
    ("server", &["allowLan", "port", "password"]),
    ("transcode", &["ffmpegPath", "ffprobePath", "vaapiNode"]),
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
        let part = shown.entry(*section).or_insert_with(|| json!({}));
        for key in *keys {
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
        for (key, value) in part.as_object().ok_or_else(odd)? {
            let has = |sections: &[Section]| {
                let mut of_name = sections.iter().filter(|(name, _)| name == section);
                of_name.any(|(_, keys)| keys.contains(&key.as_str()))
            };
            if !has(OPEN) {
                if !has(HERE) {
                    return Err(Failure::missing("There's no such setting."));
                }
                only_here(caller)?;
            }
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
        Ok(json!({
            "settings": shown(&b.settings(), caller.is_here()),
            "themes": THEMES.map(|theme| json!({"id": theme.id, "name": theme.name})),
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
) -> Answer<Json<Value>> {
    let settings = changed(&backend.settings(), &changes, caller)?;
    json(backend, move |b| {
        b.save_settings(settings);
        Ok(shown(&b.settings(), caller.is_here()))
    })
    .await
}

/// Where the page is for other devices, and what there's to convert videos
/// with.
async fn network(State(backend): Of, Extension(caller): Extension<Caller>) -> Answer<Json<Value>> {
    only_here(caller)?;
    json(backend, |b| {
        let port = b.settings().server.port;
        Ok(json!({
            "addresses": home::addresses(port),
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
        let folders = json!({"library": {"folders": ["/"]}});
        assert_eq!(change(folders, here).unwrap_err(), 404);
        assert!(shown(&settings, false).get("server").is_none());
        assert_eq!(shown(&settings, true)["server"]["port"], 43311);
    }
}
