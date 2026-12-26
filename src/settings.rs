//! What the user can change, kept as one JSON document.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::util::Result;

const KEY: &str = "settings";

/// AniList's public client for Aniko; its login page shows a token to paste.
pub const ANILIST_CLIENT_ID: &str = "13985";

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub library: LibrarySettings,
    pub playback: PlaybackSettings,
    pub ani_cli: AniCliSettings,
    pub ui: UiSettings,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LibrarySettings {
    pub folders: Vec<PathBuf>,
    /// Watch the folders and rescan when something changes in them.
    pub auto_refresh: bool,
    pub refresh_on_startup: bool,
    /// How alike (0 to 1) a file's title and an anime's must be to match.
    pub match_threshold: f64,
    /// File and folder names the scanner skips (`*` and `?` wildcards).
    pub ignore_patterns: Vec<String>,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            folders: Vec::new(),
            auto_refresh: true,
            refresh_on_startup: true,
            match_threshold: 0.5,
            ignore_patterns: ["*sample*", "*.part", "*NCOP*", "*NCED*"]
                .map(String::from)
                .to_vec(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlaybackSettings {
    pub auto_update_progress: bool,
    /// How much of an episode (0 to 1) counts as having watched it.
    pub completion_threshold: f64,
    pub resume_playback: bool,
    pub auto_play_next: bool,
    pub remember_tracks: bool,
    /// Comma-separated, most wanted first: `jpn,ja`.
    pub preferred_audio_lang: String,
    pub preferred_sub_lang: String,
    pub skip_intro_ani_skip: bool,
    pub skip_outro_ani_skip: bool,
    pub skip_recap_ani_skip: bool,
    pub hardware_decoding: bool,
    pub volume: f64,
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            auto_update_progress: true,
            completion_threshold: 0.85,
            resume_playback: true,
            auto_play_next: false,
            remember_tracks: true,
            preferred_audio_lang: "jpn,ja".into(),
            preferred_sub_lang: "eng,en".into(),
            skip_intro_ani_skip: false,
            skip_outro_ani_skip: false,
            skip_recap_ani_skip: false,
            hardware_decoding: true,
            volume: 100.0,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AniCliSettings {
    pub path: String,
    pub default_mode: StreamMode,
    /// `best`, `worst`, or a height such as `1080`.
    pub quality: String,
}

impl Default for AniCliSettings {
    fn default() -> Self {
        Self {
            path: "ani-cli".into(),
            default_mode: StreamMode::Sub,
            quality: "best".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StreamMode {
    #[default]
    Sub,
    Dub,
}

impl StreamMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Sub => "sub",
            Self::Dub => "dub",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiSettings {
    pub theme: String,
    pub title_language: TitleLanguage,
    /// Hide the pictures and names of episodes not watched yet.
    pub blur_unwatched: bool,
    pub hide_adult: bool,
    pub scale: f32,
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: "rust".into(),
            title_language: TitleLanguage::English,
            blur_unwatched: false,
            hide_adult: true,
            scale: 1.0,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TitleLanguage {
    #[default]
    English,
    Romaji,
}

impl Settings {
    pub fn load(db: &Db) -> Self {
        db.get_kv::<Self>(KEY).unwrap_or_default().sanitized()
    }

    pub fn save(&self, db: &Db) -> Result<()> {
        db.set_kv(KEY, self)
    }

    /// Puts values that can't work back to their defaults.
    pub fn sanitized(mut self) -> Self {
        let defaults = Self::default();
        let valid_share = |v: f64| v > 0.0 && v <= 1.0;
        if !valid_share(self.library.match_threshold) {
            self.library.match_threshold = defaults.library.match_threshold;
        }
        if !valid_share(self.playback.completion_threshold) {
            self.playback.completion_threshold = defaults.playback.completion_threshold;
        }
        self.playback.volume = self.playback.volume.clamp(0.0, 130.0);
        self.ui.scale = self.ui.scale.clamp(0.7, 2.0);
        if self.ani_cli.path.trim().is_empty() {
            self.ani_cli.path = defaults.ani_cli.path;
        }
        if self.ani_cli.quality.trim().is_empty() {
            self.ani_cli.quality = defaults.ani_cli.quality;
        }
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_repairs() {
        let db = Db::in_memory();
        let mut settings = Settings::default();
        settings.playback.completion_threshold = 7.0;
        settings.ani_cli.default_mode = StreamMode::Dub;
        settings.save(&db).unwrap();
        let loaded = Settings::load(&db);
        assert_eq!(loaded.playback.completion_threshold, 0.85);
        assert_eq!(loaded.ani_cli.default_mode, StreamMode::Dub);
    }
}
