//! The settings that are the same on all devices of an AniList account: how
//! things look and play, not what depends on the computer. A hub keeps them,
//! in Aniko's words.

use data_encoding::HEXLOWER;
use egui::Color32;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::remote::{from_word, word};
use crate::db::{Db, to_json};
use crate::settings::Settings;
use crate::ui::theme::{THEMES, Theme};
use crate::util::Result;

const CHANGED: &str = "share:prefs-at";
const TAKEN: &str = "share:prefs";

/// Aniko's name for the theme that goes by another one here.
const ANIKO: &str = "aniko";
const RUST: &str = "rust";

/// What Aniko has as the accent of who never chose one.
const NO_ACCENT: &str = "#ff7eb6";

/// The settings as a hub has them.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Prefs {
    pub data: Value,
    /// When they were changed, in milliseconds.
    pub updated_at: i64,
}

/// When they last changed here, and which ones those are: saved as they came
/// from a hub, they didn't change here.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Changed {
    at: i64,
    hash: String,
}

/// What came from a hub, and what that is here: it knows of settings and
/// themes that Sabiko doesn't have, which stay as they are.
#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Taken {
    hub: Value,
    here: Value,
}

fn known_theme(id: &str) -> Option<&'static Theme> {
    THEMES.iter().find(|theme| theme.id == id)
}

fn hex(color: Color32) -> String {
    let [r, g, b, _] = color.to_array();
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Those there are here, in Aniko's words.
fn own(settings: &Settings) -> Value {
    let (ui, playback) = (&settings.ui, &settings.playback);
    let theme = known_theme(&ui.theme);
    let accent = if !ui.accent.is_empty() {
        ui.accent.clone()
    } else if ui.theme == RUST {
        NO_ACCENT.to_owned()
    } else {
        theme.map_or(NO_ACCENT.to_owned(), |theme| hex(theme.accent))
    };
    json!({
        "ui": {
            "accentColor": accent,
            "colorTheme": if ui.theme == RUST { ANIKO } else { &ui.theme },
            "seasonal": word(&ui.holiday),
            "seasonalEffects": ui.holiday_effects,
            "titleLanguage": word(&ui.title_language),
            "blurUnwatched": ui.blur_unwatched,
        },
        "playback": {
            "autoPlayNext": playback.auto_play_next,
            "preferredAudioLang": playback.preferred_audio_lang,
            "preferredSubLang": playback.preferred_sub_lang,
            "skipIntroAniSkip": playback.skip_intro_ani_skip,
            "skipOutroAniSkip": playback.skip_outro_ani_skip,
            "skipRecapAniSkip": playback.skip_recap_ani_skip,
            "skipFiller": playback.skip_filler,
        },
    })
}

/// These settings with a hub's.
fn with(settings: &Settings, data: &Value) -> Settings {
    let mut settings = settings.clone();
    let (look, play) = (&data["ui"], &data["playback"]);
    let ui = &mut settings.ui;
    let theme = match look["colorTheme"].as_str() {
        Some(ANIKO) => known_theme(RUST),
        Some(id) => known_theme(id),
        None => None,
    };
    if let Some(theme) = theme {
        theme.id.clone_into(&mut ui.theme);
        let accent = look["accentColor"].as_str().unwrap_or_default();
        let is_own = ![NO_ACCENT, "#7c6cf2", &hex(theme.accent)].contains(&accent);
        ui.accent = if is_own && Color32::from_hex(accent).is_ok() {
            accent.to_owned()
        } else {
            String::new()
        };
    }
    if let Some(holiday) = look["seasonal"].as_str() {
        ui.holiday = from_word(holiday);
    }
    if let Some(language) = look["titleLanguage"].as_str() {
        ui.title_language = from_word(language);
    }
    let set = |setting: &mut bool, value: &Value| {
        *setting = value.as_bool().unwrap_or(*setting);
    };
    set(&mut ui.holiday_effects, &look["seasonalEffects"]);
    set(&mut ui.blur_unwatched, &look["blurUnwatched"]);
    let playback = &mut settings.playback;
    set(&mut playback.auto_play_next, &play["autoPlayNext"]);
    set(&mut playback.skip_intro_ani_skip, &play["skipIntroAniSkip"]);
    set(&mut playback.skip_outro_ani_skip, &play["skipOutroAniSkip"]);
    set(&mut playback.skip_recap_ani_skip, &play["skipRecapAniSkip"]);
    set(&mut playback.skip_filler, &play["skipFiller"]);
    let set_text = |setting: &mut String, value: &Value| {
        if let Some(text) = value.as_str().filter(|text| text.len() <= 200) {
            text.clone_into(setting);
        }
    };
    set_text(
        &mut playback.preferred_audio_lang,
        &play["preferredAudioLang"],
    );
    set_text(&mut playback.preferred_sub_lang, &play["preferredSubLang"]);
    settings
}

/// What came from the hub, with what was changed here since.
fn merged(taken: Taken, own: &Value) -> Value {
    let mut data = if taken.hub.is_object() {
        taken.hub
    } else {
        // What Aniko has before anyone chose: it has no word for "not said".
        json!({ "ui": { "bannerType": "episode", "showEpisodeTitle": true } })
    };
    for part in ["ui", "playback"] {
        for (name, value) in own[part].as_object().into_iter().flatten() {
            if taken.here[part].get(name) != Some(value) {
                data[part][name] = value.clone();
            }
        }
    }
    data
}

fn hash(own: &Value) -> String {
    HEXLOWER.encode(&Sha256::digest(to_json(own))[..8])
}

/// The settings to give a hub, and when they changed here: never, when that's
/// 0.
pub fn told(db: &Db, settings: &Settings) -> Prefs {
    let taken: Taken = db.get_kv(TAKEN).unwrap_or_default();
    let changed: Changed = db.get_kv(CHANGED).unwrap_or_default();
    Prefs {
        data: merged(taken, &own(settings)),
        updated_at: changed.at,
    }
}

/// Notes when they changed here. Says whether they did since it was called
/// last.
pub fn note_change(db: &Db, settings: &Settings, now: i64) -> Result<bool> {
    let hash = hash(&own(settings));
    let known: Option<Changed> = db.get_kv(CHANGED);
    if known.as_ref().is_some_and(|known| known.hash == hash) {
        return Ok(false);
    }
    // The first time they're only what they are.
    let is_change = known.is_some();
    let at = if is_change { now } else { 0 };
    db.set_kv(CHANGED, &Changed { at, hash })?;
    Ok(is_change)
}

/// These settings with a hub's, when those are newer.
pub fn take(db: &Db, settings: &Settings, prefs: &Prefs) -> Result<Option<Settings>> {
    let changed: Changed = db.get_kv(CHANGED).unwrap_or_default();
    if prefs.updated_at <= changed.at || !prefs.data.is_object() {
        return Ok(None);
    }
    let settings = with(settings, &prefs.data);
    let here = own(&settings);
    // Before they're saved: that's no change of the user's.
    let changed = Changed {
        at: prefs.updated_at,
        hash: hash(&here),
    };
    db.set_kv(CHANGED, &changed)?;
    let hub = prefs.data.clone();
    db.set_kv(TAKEN, &Taken { hub, here })?;
    Ok(Some(settings))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_hubs_settings_and_leaves_what_it_doesnt_know() {
        let db = Db::in_memory();
        let settings = Settings::default();
        assert!(!note_change(&db, &settings, 5).unwrap());
        assert_eq!(told(&db, &settings).updated_at, 0);
        assert_eq!(told(&db, &settings).data["ui"]["colorTheme"], "aniko");

        let prefs = Prefs {
            data: json!({
                "ui": { "colorTheme": "ice", "accentColor": "#a9d8ff", "bannerType": "none",
                        "seasonal": "christmas" },
                "playback": { "autoPlayNext": true },
            }),
            updated_at: 10,
        };
        let taken = take(&db, &settings, &prefs).unwrap().unwrap();
        assert_eq!(
            (taken.ui.theme.as_str(), taken.ui.accent.as_str()),
            ("ice", "")
        );
        assert!(taken.playback.auto_play_next);
        // Saving those is no change, and they aren't taken twice.
        assert!(!note_change(&db, &taken, 20).unwrap());
        assert!(take(&db, &taken, &prefs).unwrap().is_none());

        let mut changed = taken;
        changed.playback.skip_filler = true;
        assert!(note_change(&db, &changed, 30).unwrap());
        let told = told(&db, &changed);
        assert_eq!(told.updated_at, 30);
        assert_eq!(told.data["ui"]["bannerType"], "none");
        assert_eq!(told.data["playback"]["skipFiller"], true);
    }

    #[test]
    fn keeps_a_theme_that_isnt_here_for_the_others() {
        let db = Db::in_memory();
        let settings = Settings::default();
        let prefs = Prefs {
            data: json!({ "ui": { "colorTheme": "forest", "accentColor": "#00ff00" } }),
            updated_at: 10,
        };
        let mut taken = take(&db, &settings, &prefs).unwrap().unwrap();
        assert_eq!(taken.ui.theme, settings.ui.theme);
        taken.ui.blur_unwatched = true;
        assert_eq!(told(&db, &taken).data["ui"]["colorTheme"], "forest");
        taken.ui.theme = "black".into();
        assert_eq!(told(&db, &taken).data["ui"]["colorTheme"], "black");
    }
}
