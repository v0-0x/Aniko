//! The app's pages.

mod discover;
mod entry;
mod home;
mod library;
mod lists;
mod schedule;
mod search;
mod settings;

use super::cx::{Page, Route};
use super::widgets::{BAR_HEIGHT, PAGE_MARGIN};

pub fn open(route: &Route) -> Box<dyn Page> {
    match route {
        Route::Home => Box::<home::HomePage>::default(),
        Route::Search => Box::<search::SearchPage>::default(),
        Route::Genre(genre) => Box::new(search::SearchPage::with_genre(genre)),
        Route::Discover => Box::<discover::DiscoverPage>::default(),
        Route::Library => Box::<library::LibraryPage>::default(),
        Route::Lists => Box::<lists::ListsPage>::default(),
        Route::Schedule => Box::<schedule::SchedulePage>::default(),
        Route::Settings => Box::<settings::SettingsPage>::default(),
        Route::Anime(id) => Box::new(entry::EntryPage::new(*id)),
    }
}

/// Lays a page's content out between the window's edges, below the bar.
fn content<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let margin = egui::Margin {
        left: PAGE_MARGIN as i8,
        right: PAGE_MARGIN as i8,
        top: BAR_HEIGHT as i8 + 24,
        bottom: 60,
    };
    egui::Frame::new().inner_margin(margin).show(ui, add).inner
}
