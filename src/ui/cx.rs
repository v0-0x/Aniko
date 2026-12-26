//! What pages get to work with, and what they can ask for.

use std::sync::Arc;

use super::dialogs::Question;
use super::plugins::Plugins;
use crate::anilist::{Media, MediaId, MediaKind, Status};
use crate::backend::Backend;
use crate::images::Images;
use crate::library::{LocalFile, Missing};
use crate::manga::Start;
use crate::player::{Once, Play};
use crate::playlists::Item;
use crate::settings::Settings;
use crate::views::Home;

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
    Library,
    Playback,
    Online,
    Downloads,
    Torrents,
    Manga,
    Extensions,
    Appearance,
    Desktop,
    Network,
    Account,
    Devices,
    Data,
    Updates,
}

/// Something for the window to do once the page is drawn.
#[derive(Debug, Clone)]
pub enum Action {
    Open(Route),
    /// Instead of the page that's open.
    Replace(Route),
    Back,
    Play(Play),
    LogIn,
    /// Asks which playlist to put these in.
    AddToPlaylist(Vec<Item>),
    /// Finds the anime of files.
    MatchFiles(Vec<LocalFile>),
    /// Finds files of an anime in the library's folders.
    AddFiles(Arc<Media>),
    /// Downloads episodes missing from the library.
    DownloadMissing(Arc<Media>, Missing),
    Ask(Question),
    /// Sends files to another computer's library, or any that takes them.
    Upload(Option<String>),
    /// Says what the device of this id and name may watch.
    Control(String, String),
    /// Picks an anime to watch.
    PickAnime,
    /// Shows what's new in Sabiko.
    ShowNews,
}

pub struct Cx<'a> {
    pub backend: &'a Arc<Backend>,
    pub images: &'a mut Images,
    pub settings: &'a Settings,
    /// The user's own anime; `None` until they're read.
    pub mine: Option<&'a Home>,
    pub actions: &'a mut Vec<Action>,
    pub plugins: &'a mut Plugins,
}

impl Cx<'_> {
    pub fn open(&mut self, route: Route) {
        self.actions.push(Action::Open(route));
    }

    /// Opens the page of an anime or manga.
    pub fn open_media(&mut self, media: &Media) {
        self.open(match media.kind() {
            MediaKind::Anime => Route::Anime(media.id),
            MediaKind::Manga => Route::MangaEntry(media.id),
        });
    }

    pub fn play(&mut self, play: Play) {
        self.actions.push(Action::Play(play));
    }

    /// The same another way, if there is one.
    pub fn play_once(&mut self, play: Play, once: Option<Once>) {
        self.play(match once {
            Some(once) => Play::Once(Box::new(play), once),
            None => play,
        });
    }

    /// An anime's name, in the language the user wants.
    pub fn title<'m>(&self, media: &'m Media) -> &'m str {
        media.title(self.settings.ui.title_language)
    }
}

/// One of the app's pages. It lives as long as it's in the history, so going
/// back finds it as it was.
pub trait Page {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>);

    /// Whether it takes the whole window, without the bar.
    fn is_full(&self) -> bool {
        false
    }
}
