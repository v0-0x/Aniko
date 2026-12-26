//! What pages get to work with, and what they can ask for.

use std::sync::Arc;

use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::images::Images;
use crate::player::Play;
use crate::settings::Settings;
use crate::views::Home;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    Home,
    Search,
    /// The search page, with a genre chosen.
    Genre(String),
    Discover,
    Library,
    Lists,
    Schedule,
    Settings,
    Anime(MediaId),
    Downloads,
    Torrents,
    AutoDownloader,
    Extensions,
    Manga,
    /// A manga's own page.
    MangaEntry(MediaId),
    /// The reader, at a chapter of a manga.
    MangaReader {
        id: MediaId,
        provider: String,
        chapter: String,
    },
}

/// Something for the window to do once the page is drawn.
#[derive(Debug, Clone)]
pub enum Action {
    Open(Route),
    Play(Play),
    LogIn,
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
}
