//! What the user can change, kept as one JSON document.

use std::path::PathBuf;

use chrono::Datelike;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::{Value, json};

use crate::anilist::{MediaKind, Status};
use crate::db::Db;
use crate::util::{Result, files};

const KEY: &str = "settings";

/// AniList's public client for Aniko; its login page shows a token to paste.
const ANILIST_CLIENT_ID: &str = "13985";
/// Not the one Aniko has: both can run.
pub const PORT: u16 = 43311;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub library: LibrarySettings,
    pub playback: PlaybackSettings,
    pub mpv: MpvSettings,
    pub ani_cli: AniCliSettings,
    pub online_stream: OnlineStreamSettings,
    pub torrent: TorrentSettings,
    pub qbittorrent: TorrentClientConfig,
    pub transmission: TorrentClientConfig,
    pub manga: MangaSettings,
    pub extensions: ExtensionSettings,
    pub anilist: AnilistSettings,
    pub notify: NotifySettings,
    pub discord: DiscordSettings,
    pub desktop: DesktopSettings,
    pub updates: UpdateSettings,
    pub server: ServerSettings,
    pub sharing: SharingSettings,
    pub transcode: TranscodeSettings,
    pub backup: BackupSettings,
    /// Nothing goes to the internet.
    pub offline: bool,
    pub ui: UiSettings,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            library: LibrarySettings::default(),
            playback: PlaybackSettings::default(),
            mpv: MpvSettings::default(),
            ani_cli: AniCliSettings::default(),
            online_stream: OnlineStreamSettings::default(),
            torrent: TorrentSettings::default(),
            qbittorrent: TorrentClientConfig {
                port: 8081,
                username: "admin".into(),
                executable: if cfg!(target_os = "macos") {
                    "/Applications/qbittorrent.app/Contents/MacOS/qbittorrent"
                } else {
                    "qbittorrent"
                }
                .into(),
                ..TorrentClientConfig::default()
            },
            transmission: TorrentClientConfig {
                port: 9091,
                executable: if cfg!(windows) {
                    "transmission-qt"
                } else if cfg!(target_os = "macos") {
                    "/Applications/Transmission.app/Contents/MacOS/Transmission"
                } else {
                    "transmission-gtk"
                }
                .into(),
                ..TorrentClientConfig::default()
            },
            manga: MangaSettings::default(),
            extensions: ExtensionSettings::default(),
            anilist: AnilistSettings::default(),
            notify: NotifySettings::default(),
            discord: DiscordSettings::default(),
            desktop: DesktopSettings::default(),
            updates: UpdateSettings::default(),
            server: ServerSettings::default(),
            sharing: SharingSettings::default(),
            transcode: TranscodeSettings::default(),
            backup: BackupSettings::default(),
            offline: false,
            ui: UiSettings::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct LibrarySettings {
    /// This computer has no library: its folders are kept, but not looked at.
    pub off: bool,
    pub folders: Vec<PathBuf>,
    /// Which of the folders new downloads go to; empty for the first.
    pub download_dir: PathBuf,
    /// Watch the folders, and look into those where something changes.
    pub auto_refresh: bool,
    /// Look at the start for what changed since the last time.
    pub refresh_on_startup: bool,
    /// How alike (0 to 1) a file's title and an anime's must be to match.
    pub match_threshold: f64,
    /// Look for anime that aren't on the user's list on all of AniList.
    pub match_outside_list: bool,
    /// File and folder names the scanner skips (`*` and `?` wildcards).
    pub ignore_patterns: Vec<String>,
}

impl Default for LibrarySettings {
    fn default() -> Self {
        Self {
            off: false,
            folders: Vec::new(),
            download_dir: PathBuf::new(),
            auto_refresh: true,
            refresh_on_startup: true,
            match_threshold: 0.5,
            match_outside_list: true,
            ignore_patterns: ["*sample*", "*.part", "*NCOP*", "*NCED*"]
                .map(String::from)
                .to_vec(),
        }
    }
}

impl LibrarySettings {
    /// Adds a folder, unless it's one of them already, maybe by another path.
    pub fn add_folder(&mut self, folder: PathBuf) -> bool {
        let is_same = |other: &PathBuf| *other == folder || files::is_same(other, &folder);
        let is_new = !self.folders.iter().any(is_same);
        if is_new {
            self.folders.push(folder);
        }
        is_new
    }
}

/// How often a backup is made without being asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BackupEvery {
    Never,
    Day,
    #[default]
    Week,
    Month,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct BackupSettings {
    #[serde(deserialize_with = "known")]
    pub every: BackupEvery,
    /// Where they go. Empty: in Sabiko's own folder.
    pub dir: PathBuf,
}

/// Where videos play.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Screen {
    /// In Sabiko's window.
    #[default]
    Here,
    /// In an mpv of its own, set up as the user has it.
    Mpv,
}

/// Where other computers and TVs find this one.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ServerSettings {
    pub port: u16,
}

impl Default for ServerSettings {
    fn default() -> Self {
        Self { port: PORT }
    }
}

/// When a video is converted for another device.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TranscodeMode {
    /// Only what it can't play itself.
    #[default]
    Auto,
    /// Never.
    Direct,
    /// Always.
    Transcode,
}

/// What in the computer converts video. The names are ffmpeg's.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HwAccel {
    #[default]
    #[serde(rename = "")]
    Off,
    Vaapi,
    Nvenc,
    Qsv,
    /// AMD's, on Windows.
    Amf,
    Videotoolbox,
    /// A Raspberry Pi's.
    V4l2m2m,
}

impl HwAccel {
    const NAMES: [(Self, &str); 7] = [
        (Self::Off, "None (processor)"),
        (Self::Vaapi, "VA-API (AMD, Intel)"),
        (Self::Nvenc, "NVENC (Nvidia)"),
        (Self::Qsv, "Quick Sync (Intel)"),
        (Self::Amf, "AMF (AMD)"),
        (Self::Videotoolbox, "VideoToolbox"),
        (Self::V4l2m2m, "V4L2 (Raspberry Pi)"),
    ];

    /// Those to choose from on this system with their names, and the `chosen`.
    pub fn choices(chosen: Self) -> Vec<(Self, &'static str)> {
        let all = Self::NAMES.into_iter();
        all.filter(|(kind, _)| kind.is_here() || *kind == chosen)
            .collect()
    }

    /// Whether this system can have it.
    fn is_here(self) -> bool {
        match self {
            Self::Vaapi | Self::V4l2m2m => cfg!(target_os = "linux"),
            Self::Amf => cfg!(windows),
            Self::Videotoolbox => cfg!(target_os = "macos"),
            Self::Nvenc | Self::Qsv => cfg!(not(target_os = "macos")),
            Self::Off => true,
        }
    }
}

/// How videos are converted for what can't play them as they are.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct TranscodeSettings {
    pub ffmpeg_path: String,
    pub ffprobe_path: String,
    #[serde(deserialize_with = "known")]
    pub mode: TranscodeMode,
    #[serde(deserialize_with = "known")]
    pub hw_accel: HwAccel,
    pub vaapi_node: String,
    /// One of [`Self::PRESETS`].
    pub preset: String,
}

impl TranscodeSettings {
    /// How much time the processor takes for a smaller file, the fastest
    /// first.
    pub const PRESETS: [&str; 6] = [
        "ultrafast",
        "superfast",
        "veryfast",
        "faster",
        "fast",
        "medium",
    ];
}

impl Default for TranscodeSettings {
    fn default() -> Self {
        Self {
            ffmpeg_path: "ffmpeg".into(),
            ffprobe_path: "ffprobe".into(),
            mode: TranscodeMode::Auto,
            hw_accel: HwAccel::Off,
            vaapi_node: "/dev/dri/renderD128".into(),
            preset: "veryfast".into(),
        }
    }
}

/// Sharing the library with other computers and TVs at home.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct SharingSettings {
    pub enabled: bool,
    /// What the others call this computer. Empty: its own name.
    pub name: String,
    /// Which of the others downloads go to. Empty: they stay here.
    pub download_to: String,
    /// Don't sleep while others play from here.
    pub keep_awake: bool,
    /// Keep what's watched in step with the others.
    pub auto_sync: bool,
    /// The same for the look of it, on a hub.
    pub sync_prefs: bool,
    /// The same for the local list and changes to the watch order.
    pub sync_lists: bool,
    /// What's saved here of the others' libraries goes once it's watched.
    pub remove_watched: bool,
}

impl Default for SharingSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            name: String::new(),
            download_to: String::new(),
            keep_awake: true,
            auto_sync: true,
            sync_prefs: true,
            sync_lists: true,
            remove_watched: false,
        }
    }
}

/// The mpv with a window of its own.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct MpvSettings {
    pub path: String,
    pub extra_args: String,
    pub fullscreen: bool,
}

impl Default for MpvSettings {
    fn default() -> Self {
        Self {
            path: "mpv".into(),
            extra_args: String::new(),
            fullscreen: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AnilistSettings {
    pub client_id: String,
}

impl Default for AnilistSettings {
    fn default() -> Self {
        Self {
            client_id: ANILIST_CLIENT_ID.into(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PlaybackSettings {
    /// For the library's files.
    pub screen: Screen,
    /// For what's online.
    pub stream_screen: Screen,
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
    /// Recaps and previews.
    pub skip_recap_ani_skip: bool,
    /// Go from one episode to the next that isn't filler.
    pub skip_filler: bool,
    pub hardware_decoding: bool,
    /// In percent.
    pub volume: f64,
    /// Let it be louder than the video is.
    pub volume_boost: bool,
    /// Show how the video is being played.
    pub stats: bool,
    pub subtitles: SubtitleStyle,
}

impl PlaybackSettings {
    pub fn max_volume(&self) -> f64 {
        if self.volume_boost { 300.0 } else { 100.0 }
    }
}

impl Default for PlaybackSettings {
    fn default() -> Self {
        Self {
            screen: Screen::Here,
            stream_screen: Screen::Here,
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
            skip_filler: false,
            hardware_decoding: true,
            volume: 100.0,
            volume_boost: false,
            stats: false,
            subtitles: SubtitleStyle::default(),
        }
    }
}

/// How subtitles look that don't say so themselves.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct SubtitleStyle {
    pub size: SubtitleSize,
    pub background: SubtitleBackground,
    pub position: SubtitlePosition,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum SubtitleSize {
    #[serde(rename = "s")]
    Small,
    #[serde(rename = "l")]
    Large,
    #[serde(rename = "xl")]
    ExtraLarge,
    #[default]
    #[serde(rename = "m", other)]
    Medium,
}

impl SubtitleSize {
    pub fn scale(self) -> f64 {
        match self {
            Self::Small => 0.8,
            Self::Medium => 1.0,
            Self::Large => 1.25,
            Self::ExtraLarge => 1.5,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitleBackground {
    /// Only a line around the letters.
    None,
    Solid,
    /// A box that can be seen through.
    #[default]
    #[serde(other)]
    Box,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubtitlePosition {
    Raised,
    #[default]
    #[serde(other)]
    Bottom,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct AniCliSettings {
    pub path: String,
    pub default_mode: StreamMode,
    /// `best`, `worst`, or a height such as `1080`.
    pub quality: String,
    pub downloader: Downloader,
    /// Where streams are saved; empty for the library.
    pub download_dir: PathBuf,
}

impl Default for AniCliSettings {
    fn default() -> Self {
        Self {
            path: "ani-cli".into(),
            default_mode: StreamMode::Sub,
            quality: "best".into(),
            downloader: Downloader::Auto,
            download_dir: PathBuf::new(),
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
    /// Sabiko itself, with ffmpeg to join what comes in parts. What it can't
    /// download is for yt-dlp if that's there, or else ffmpeg.
    #[default]
    #[serde(rename = "auto", other)]
    Auto,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct OnlineStreamSettings {
    /// Watch online at all.
    pub enabled: bool,
    /// `ani-cli`, or an extension's id.
    pub default_provider: String,
}

impl Default for OnlineStreamSettings {
    fn default() -> Self {
        Self {
            enabled: true,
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

/// Showing what's being watched on Discord.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DiscordSettings {
    pub rich_presence: bool,
    /// The user's own application on Discord's developer page.
    pub client_id: String,
}

/// What's said on the desktop while the window isn't in front.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NotifySettings {
    pub new_episodes: bool,
    pub downloads: bool,
}

impl Default for NotifySettings {
    fn default() -> Self {
        Self {
            new_episodes: true,
            downloads: true,
        }
    }
}

/// How large the covers are.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum CardSize {
    #[serde(rename = "sm")]
    Small,
    #[default]
    #[serde(rename = "md")]
    Medium,
    #[serde(rename = "lg")]
    Large,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UpdateSettings {
    pub beta: bool,
}

impl Default for UpdateSettings {
    fn default() -> Self {
        // Until there's a stable version, betas are all there is.
        Self { beta: true }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DesktopSettings {
    /// Go on in the tray once the window is closed.
    pub keep_running: bool,
    /// Let go of pictures and pages once the computer was locked for a while.
    pub free_when_locked: bool,
}

impl Default for DesktopSettings {
    fn default() -> Self {
        Self {
            keep_running: false,
            free_when_locked: true,
        }
    }
}

/// A theme for a time of the year.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Holiday {
    #[default]
    Off,
    /// The one the date is in.
    Auto,
    NewYear,
    Valentine,
    Sakura,
    Summer,
    Halloween,
    Christmas,
}

impl Holiday {
    /// Those with a look of their own.
    pub const THEMES: [Self; 6] = [
        Self::NewYear,
        Self::Valentine,
        Self::Sakura,
        Self::Summer,
        Self::Halloween,
        Self::Christmas,
    ];

    /// The one that's on today.
    pub fn now(self) -> Self {
        let today = chrono::Local::now();
        match self {
            Self::Auto => Self::at(today.month(), today.day()),
            other => other,
        }
    }

    fn at(month: u32, day: u32) -> Self {
        match (month, day) {
            (1, ..=7) => Self::NewYear,
            (2, _) => Self::Valentine,
            (4, _) => Self::Sakura,
            (8, _) => Self::Summer,
            (10, _) => Self::Halloween,
            (12, _) => Self::Christmas,
            _ => Self::Off,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiSettings {
    pub theme: String,
    /// Like `#ff6fae`; empty for the theme's own.
    pub accent: String,
    #[serde(deserialize_with = "known")]
    pub title_language: TitleLanguage,
    /// Hide the pictures and names of episodes not watched yet.
    pub blur_unwatched: bool,
    pub hide_adult: bool,
    pub scale: f32,
    #[serde(deserialize_with = "known")]
    pub card_size: CardSize,
    /// Nothing moves that doesn't have to.
    pub reduced_motion: bool,
    #[serde(deserialize_with = "known")]
    pub holiday: Holiday,
    /// Snow and the like: the window is drawn all the time then.
    pub holiday_effects: bool,
    /// Only what goes wrong is said in the window's corner.
    pub mute_notices: bool,
    /// Home's rows by their ids; those not in it come after.
    #[serde(deserialize_with = "ids")]
    home_order: Vec<String>,
    #[serde(deserialize_with = "ids")]
    home_hidden: Vec<String>,
}

/// A choice this version doesn't know is the default one: the other settings
/// aren't lost over it.
fn known<'de, D, T>(json: D) -> std::result::Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: DeserializeOwned + Default,
{
    let value = Value::deserialize(json)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// Aniko writes `null` for a list without anything in it.
fn ids<'de, D: Deserializer<'de>>(json: D) -> std::result::Result<Vec<String>, D::Error> {
    Option::deserialize(json).map(Option::unwrap_or_default)
}

impl Default for UiSettings {
    fn default() -> Self {
        Self {
            theme: "black".into(),
            accent: String::new(),
            title_language: TitleLanguage::English,
            blur_unwatched: false,
            hide_adult: true,
            scale: 1.0,
            card_size: CardSize::Medium,
            reduced_motion: false,
            holiday: Holiday::Off,
            holiday_effects: true,
            mute_notices: false,
            home_order: Vec::new(),
            home_hidden: Vec::new(),
        }
    }
}

impl UiSettings {
    /// Home's rows in the user's order, with those that are hidden.
    pub fn home_rows(&self) -> Vec<HomeRow> {
        let mut rows = HomeRow::ALL.to_vec();
        let place = |row: &HomeRow| self.home_order.iter().position(|id| id == row.id());
        rows.sort_by_key(|row| place(row).unwrap_or(usize::MAX));
        rows
    }

    pub fn shows_on_home(&self, row: HomeRow) -> bool {
        !self.home_hidden.iter().any(|id| id == row.id())
    }

    pub fn order_home(&mut self, rows: &[HomeRow]) {
        self.home_order = rows.iter().map(|row| row.id().to_owned()).collect();
    }

    pub fn show_on_home(&mut self, row: HomeRow, is_shown: bool) {
        self.home_hidden.retain(|id| id != row.id());
        if !is_shown {
            self.home_hidden.push(row.id().to_owned());
        }
    }
}

/// A row of Home, below its banner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HomeRow {
    ToContinue,
    Reading,
    /// Buttons that leave only a genre's anime in the lists.
    Genres,
    List(Status),
    /// What's only in the library.
    Library,
}

impl HomeRow {
    pub const ALL: [Self; 9] = [
        Self::ToContinue,
        Self::Reading,
        Self::Genres,
        Self::List(Status::Current),
        Self::List(Status::Planning),
        Self::List(Status::Completed),
        Self::List(Status::Paused),
        Self::List(Status::Dropped),
        Self::Library,
    ];

    /// What the settings call it.
    pub fn id(self) -> &'static str {
        match self {
            Self::ToContinue => "continue",
            Self::Reading => "reading",
            Self::Genres => "genres",
            Self::List(status) => status.as_str(),
            Self::Library => "LOCAL",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::ToContinue => "Continue watching",
            Self::Reading => "Continue reading",
            Self::Genres => "Genres",
            Self::List(Status::Current | Status::Repeating) => "Currently watching",
            Self::List(status) => status.label(MediaKind::Anime),
            Self::Library => "In your library",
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
        let saved = db.get_kv::<Value>(KEY);
        saved.map_or_else(Self::first, Self::from_json).sanitized()
    }

    /// Before the user changed any.
    fn first() -> Self {
        let mut settings = Self::default();
        if cfg!(target_os = "android") {
            // It plays what the computers at home share, and has no files.
            settings.library.off = true;
            settings.sharing.enabled = true;
            // A TV is slow at drawing them.
            settings.ui.holiday_effects = false;
        }
        settings
    }

    /// Those that can't be read are left out, not all the others with them.
    pub fn from_json(json: Value) -> Self {
        if let Ok(settings) = Self::deserialize(&json) {
            return settings;
        }
        let mut good = json!({});
        let mut keep = |section: &str, name: Option<&str>, value: &Value| {
            let mut with = good.clone();
            match name {
                Some(name) => with[section][name] = value.clone(),
                None => with[section] = value.clone(),
            }
            if Self::deserialize(&with).is_ok() {
                good = with;
            }
        };
        for (section, value) in json.as_object().into_iter().flatten() {
            match value.as_object() {
                Some(values) => {
                    for (name, value) in values {
                        keep(section, Some(name), value);
                    }
                }
                None => keep(section, None, value),
            }
        }
        serde_json::from_value(good).unwrap_or_default()
    }

    /// These with what's different in `edited`, a copy of `before`.
    pub fn with_edits(&self, before: &Self, edited: Self) -> Self {
        let merge = || {
            let mut now = serde_json::to_value(self)?;
            let before = serde_json::to_value(before)?;
            take_edits(&mut now, &before, serde_json::to_value(&edited)?);
            serde_json::from_value(now)
        };
        merge().unwrap_or(edited)
    }

    pub fn are_saved(db: &Db) -> bool {
        db.get_kv::<Value>(KEY).is_some()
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
        self.playback.volume = self.playback.volume.clamp(0.0, self.playback.max_volume());
        self.ui.scale = self.ui.scale.clamp(0.7, 2.0);
        if self.ani_cli.path.trim().is_empty() {
            self.ani_cli.path = defaults.ani_cli.path;
        }
        if self.mpv.path.trim().is_empty() {
            self.mpv.path = defaults.mpv.path;
        }
        if self.anilist.client_id.trim().is_empty() {
            self.anilist.client_id = defaults.anilist.client_id;
        }
        if self.ani_cli.quality.trim().is_empty() {
            self.ani_cli.quality = defaults.ani_cli.quality;
        }
        if self.server.port == 0 {
            self.server.port = defaults.server.port;
        }
        let (transcode, usual) = (&mut self.transcode, defaults.transcode);
        if transcode.ffmpeg_path.trim().is_empty() {
            transcode.ffmpeg_path = usual.ffmpeg_path;
        }
        if transcode.ffprobe_path.trim().is_empty() {
            transcode.ffprobe_path = usual.ffprobe_path;
        }
        if transcode.vaapi_node.trim().is_empty() {
            transcode.vaapi_node = usual.vaapi_node;
        }
        if !TranscodeSettings::PRESETS.contains(&transcode.preset.as_str()) {
            transcode.preset = usual.preset;
        }
        self
    }
}

/// Takes over what's different in `edited`, setting by setting.
fn take_edits(now: &mut Value, before: &Value, edited: Value) {
    match (now, edited) {
        (Value::Object(now), Value::Object(edited)) => {
            for (name, value) in edited {
                take_edits(
                    now.entry(&name).or_insert(Value::Null),
                    &before[&name],
                    value,
                );
            }
        }
        (now, edited) if *before != edited => *now = edited,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_unknown_here_leave_the_rest() {
        let json = r#"{"theme": "black", "cardSize": "xl", "titleLanguage": "romaji"}"#;
        let ui: UiSettings = serde_json::from_str(json).unwrap();
        assert_eq!(ui.card_size, CardSize::Medium);
        assert_eq!(ui.title_language, TitleLanguage::Romaji);
        assert_eq!(ui.theme, "black");
    }

    #[test]
    fn edits_leave_what_changed_meanwhile() {
        let before = Settings::default();
        let mut now = before.clone();
        now.ui.theme = "black".into();
        now.library.folders = vec!["/anime".into()];
        let mut edited = before.clone();
        edited.ui.accent = "#ffffff".into();
        edited.offline = true;
        let mut both = now.clone();
        both.ui.accent = "#ffffff".into();
        both.offline = true;
        assert_eq!(now.with_edits(&before, edited), both);
    }

    #[test]
    fn whats_unreadable_leaves_the_rest() {
        let json = json!({
            "offline": true,
            "library": {"folders": ["/anime"], "matchThreshold": "high"},
            "torrent": 5,
        });
        let settings = Settings::from_json(json);
        assert!(settings.offline);
        assert_eq!(settings.library.folders, [PathBuf::from("/anime")]);
        let defaults = Settings::default();
        assert_eq!(settings.torrent, defaults.torrent);
        let threshold = settings.library.match_threshold;
        assert_eq!(
            threshold.to_bits(),
            defaults.library.match_threshold.to_bits()
        );
    }

    #[test]
    fn reads_those_of_when_it_had_a_page_for_browsers() {
        for is_on in [true, false] {
            let json = json!({
                "server": {"webUi": is_on, "allowLan": is_on, "port": 5000, "password": "secret"},
                "sharing": {"enabled": !is_on},
                "offline": true,
            });
            let settings = Settings::from_json(json);
            assert_eq!(settings.server, ServerSettings { port: 5000 });
            assert_eq!(settings.sharing.enabled, !is_on);
            assert!(settings.offline);
        }
    }

    #[test]
    fn holidays_go_by_the_date() {
        assert_eq!(Holiday::at(1, 7), Holiday::NewYear);
        assert_eq!(Holiday::at(1, 8), Holiday::Off);
        assert_eq!(Holiday::at(12, 26), Holiday::Christmas);
        assert_eq!(Holiday::Halloween.now(), Holiday::Halloween);
    }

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

    #[test]
    fn repairs_how_videos_are_converted() {
        let json = r#"{"ffmpegPath": " ", "hwAccel": "v4l2m2m", "mode": "never", "preset": "placebo", "vaapiNode": ""}"#;
        let settings = Settings {
            transcode: serde_json::from_str(json).unwrap(),
            ..Settings::default()
        };
        let expected = TranscodeSettings {
            hw_accel: HwAccel::V4l2m2m,
            ..TranscodeSettings::default()
        };
        assert_eq!(settings.sanitized().transcode, expected);
    }

    #[test]
    fn orders_home() {
        // As Aniko writes it, with a row there isn't.
        let json = r#"{"homeOrder": ["LOCAL", "gone", "continue"], "homeHidden": null}"#;
        let mut ui: UiSettings = serde_json::from_str(json).unwrap();
        let mut rows = ui.home_rows();
        let start = [HomeRow::Library, HomeRow::ToContinue, HomeRow::Reading];
        assert_eq!(rows[..3], start);
        assert_eq!(rows.len(), HomeRow::ALL.len());
        rows.swap(0, 1);
        ui.order_home(&rows);
        ui.show_on_home(HomeRow::Library, false);
        assert_eq!(ui.home_rows(), rows);
        assert!(!ui.shows_on_home(HomeRow::Library));
        ui.show_on_home(HomeRow::Library, true);
        assert!(ui.shows_on_home(HomeRow::Library));
    }
}
