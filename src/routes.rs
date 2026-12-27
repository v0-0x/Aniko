//! The places in the window that something can lead to.

use crate::anilist::{MediaId, MediaKind, Status};
use crate::manga::Start;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Home,
    Search,
    SearchManga,
    /// The search page, with a genre chosen.
    Genre(MediaKind, String),
    /// The same with any search, as its address has it.
    Find(String),
    Discover,
    Library,
    /// Putting the library in order.
    LibraryTools(ToolsTab),
    Lists,
    /// The same, open at one of them.
    List(MediaKind, Status),
    Schedule,
    Settings,
    /// The same, open at one of their parts.
    SettingsAt(Section),
    /// What a user of AniList does there, by their name; or the one who's
    /// logged in.
    Profile(Option<String>),
    Anime(MediaId),
    /// The same, open at what it's about.
    AnimeDetails(MediaId),
    /// An anime's page, looking for torrents of an episode.
    AnimeTorrents(MediaId, i32),
    Downloads,
    Torrents,
    AutoDownloader,
    Extensions,
    /// The same, open at those that can be installed.
    Marketplace,
    Playlists,
    /// One of them, by its id.
    Playlist(String),
    Stats,
    /// The hub at home.
    Server,
    /// What was watched in a year; the one that's running without one.
    Year(Option<i32>),
    Manga,
    /// A manga's own page.
    MangaEntry(MediaId),
    /// The reader, open at a chapter of a manga.
    MangaReader(MediaId, Start),
    /// A plugin's own web page, by their ids.
    Plugin {
        plugin: String,
        page: String,
    },
}

/// The parts of the library's tools.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolsTab {
    Folders,
    Unmatched,
    Missing,
    CleanUp,
    Files,
    Ignored,
}

/// The parts of the settings.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Section {
    #[default]
    Account,
    Alerts,
    Appearance,
    Playback,
    Discord,
    Mpv,
    /// Of videos, for browsers and TVs.
    Conversion,
    Library,
    /// Watching online.
    Online,
    Torrents,
    Manga,
    Extensions,
    Devices,
    Network,
    Desktop,
    /// Backups, and where everything is kept.
    Data,
    Logs,
    Updates,
}
