//! What pages get to work with, and what they can ask for.

use std::sync::Arc;

use crate::anilist::{Media, MediaId, MediaKind, Status};
use crate::backend::Backend;
use crate::images::Images;
use crate::manga::Start;
use crate::player::Play;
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
    /// What could go from the library.
    Cleanup,
    Lists,
    /// The same, open at one of them.
    List(MediaKind, Status),
    Schedule,
    Settings,
    /// The settings, open at their part about how Sabiko looks.
    Appearance,
    /// The same at the one about new versions.
    Updates,
    /// What a user of AniList does there, by their name; or the one who's
    /// logged in.
    Profile(Option<String>),
    Anime(MediaId),
    /// The same, open at what it's about.
    AnimeDetails(MediaId),
    Downloads,
    Torrents,
    AutoDownloader,
    Extensions,
    Playlists,
    /// One of them, by its id.
    Playlist(String),
    Stats,
    /// What was watched in a year; the one that's running without one.
    Year(Option<i32>),
    Manga,
    /// A manga's own page.
    MangaEntry(MediaId),
    /// The reader, open at a chapter of a manga.
    MangaReader(MediaId, Start),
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
