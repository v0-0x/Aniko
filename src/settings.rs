//! What the user can change, kept as one JSON document.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::util::Result;

const KEY: &str = "settings";

/// AniList's public client for Aniko; its login page shows a token to paste.
pub const ANILIST_CLIENT_ID: &str = "13985";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub library: LibrarySettings,
    pub playback: PlaybackSettings,
    pub ani_cli: AniCliSettings,
    pub online_stream: OnlineStreamSettings,
    pub torrent: TorrentSettings,
    pub qbittorrent: TorrentClientConfig,
    pub transmission: TorrentClientConfig,
    pub manga: MangaSettings,
    pub extensions: ExtensionSettings,
    pub ui: UiSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library: LibrarySettings::default(),
            playback: PlaybackSettings::default(),
            ani_cli: AniCliSettings::default(),
            online_stream: OnlineStreamSettings::default(),
            torrent: TorrentSettings::default(),
            qbittorrent: TorrentClientConfig {
                port: 8081,
                username: "admin".into(),
                executable: "qbittorrent".into(),
                ..TorrentClientConfig::default()
            },
            transmission: TorrentClientConfig {
                port: 9091,
                executable: "transmission-gtk".into(),
                ..TorrentClientConfig::default()
            },
            manga: MangaSettings::default(),
            extensions: ExtensionSettings::default(),
            ui: UiSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LibrarySettings {
    pub folders: Vec<PathBuf>,
    /// Which of the folders new downloads go to; empty for the first.
    pub download_dir: PathBuf,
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
            download_dir: PathBuf::new(),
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
    pub downloader: Downloader,
}

impl Default for AniCliSettings {
    fn default() -> Self {
        Self {
            path: "ani-cli".into(),
            default_mode: StreamMode::Sub,
            quality: "best".into(),
            downloader: Downloader::Auto,
        }
    }
}

/// The program that saves streams.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Downloader {
    #[serde(rename = "yt-dlp")]
    YtDlp,
    #[serde(rename = "ffmpeg")]
    Ffmpeg,
    /// yt-dlp if it's there, or else ffmpeg.
    #[default]
    #[serde(rename = "auto", other)]
    Auto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OnlineStreamSettings {
    /// `ani-cli`, or an extension's id.
    pub default_provider: String,
}

impl Default for OnlineStreamSettings {
    fn default() -> Self {
        Self {
            default_provider: "ani-cli".into(),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TorrentClientKind {
    #[default]
    Qbittorrent,
    Transmission,
    None,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TorrentSettings {
    pub default_client: TorrentClientKind,
    /// `nyaa`, `animetosho`, or an extension's id.
    pub default_provider: String,
    /// Show how many are downloading next to the page's name.
    pub show_active_count: bool,
    /// Put each anime in a folder of its own.
    pub create_subfolder: bool,
    /// A height such as `1080`, or `any`.
    pub preferred_resolution: String,
    pub auto_downloader: bool,
    pub auto_download_minutes: u32,
}

impl Default for TorrentSettings {
    fn default() -> Self {
        Self {
            default_client: TorrentClientKind::Qbittorrent,
            default_provider: "nyaa".into(),
            show_active_count: true,
            create_subfolder: true,
            preferred_resolution: "1080".into(),
            auto_downloader: false,
            auto_download_minutes: 20,
        }
    }
}

/// How to reach a torrent client's web interface.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TorrentClientConfig {
    pub host: String,
    pub port: u16,
    pub username: String,
    pub password: String,
    /// What starts it.
    pub executable: String,
    pub tags: String,
    pub category: String,
    pub use_https: bool,
}

impl Default for TorrentClientConfig {
    fn default() -> Self {
        Self {
            host: "127.0.0.1".into(),
            port: 0,
            username: String::new(),
            password: String::new(),
            executable: String::new(),
            tags: String::new(),
            category: String::new(),
            use_https: false,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ReadingMode {
    #[serde(rename = "long-strip")]
    LongStrip,
    #[serde(rename = "paged")]
    Paged,
    /// Two pages side by side, like the open book.
    #[default]
    #[serde(rename = "double", other)]
    Double,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReadingDirection {
    Ltr,
    #[default]
    Rtl,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MangaSettings {
    /// Show manga in the app at all.
    pub enabled: bool,
    /// An extension's id; empty for the first there is.
    pub default_provider: String,
    pub reading_mode: ReadingMode,
    pub direction: ReadingDirection,
    /// Where downloaded manga go; empty for `~/Manga`.
    pub dir: PathBuf,
}

impl Default for MangaSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            default_provider: String::new(),
            reading_mode: ReadingMode::default(),
            direction: ReadingDirection::default(),
            dir: PathBuf::new(),
        }
    }
}

const MARKETPLACE: &str = "https://raw.githubusercontent.com/Bas1874/Seanime-Marketplace/refs/heads/main/Marketplace/Main.json";

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ExtensionSettings {
    pub marketplace_url: String,
    pub auto_update: bool,
}

impl Default for ExtensionSettings {
    fn default() -> Self {
        Self {
            marketplace_url: MARKETPLACE.into(),
            auto_update: false,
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

    pub fn other(self) -> Self {
        match self {
            Self::Sub => Self::Dub,
            Self::Dub => Self::Sub,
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
