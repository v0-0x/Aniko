//! The app's pages.

mod auto_downloader;
mod discover;
mod downloads;
mod entry;
mod extensions;
mod hero;
mod home;
mod library;
mod library_tools;
mod lists;
mod manga;
mod manga_entry;
mod manga_reader;
mod media_head;
mod playlists;
mod plugin;
mod profile;
mod schedule;
mod search;
mod server;
pub mod settings;
mod stats;
mod torrents;
mod year;

use super::cx::{Page, Route};
use super::widgets::{BAR_HEIGHT, page_margin};

pub fn open(route: &Route) -> Box<dyn Page> {
    match route {
        Route::Home => Box::<home::HomePage>::default(),
        Route::Search => Box::<search::SearchPage>::default(),
        Route::SearchManga => Box::new(search::SearchPage::for_manga()),
        Route::Genre(kind, genre) => Box::new(search::SearchPage::with_genre(*kind, genre)),
        Route::Find(address) => Box::new(search::SearchPage::at(address)),
        Route::Discover => Box::<discover::DiscoverPage>::default(),
        Route::Library => Box::<library::LibraryPage>::default(),
        Route::LibraryTools(tab) => Box::new(library_tools::LibraryToolsPage::new(*tab)),
        Route::Lists => Box::<lists::ListsPage>::default(),
        Route::List(kind, status) => Box::new(lists::ListsPage::at(*kind, *status)),
        Route::Schedule => Box::<schedule::SchedulePage>::default(),
        Route::Settings => Box::<settings::SettingsPage>::default(),
        Route::SettingsAt(section) => Box::new(settings::SettingsPage::at(*section)),
        Route::Profile(name) => Box::new(profile::ProfilePage::new(name.clone())),
        Route::Anime(id) => Box::new(entry::EntryPage::new(*id)),
        Route::AnimeDetails(id) => Box::new(entry::EntryPage::at_details(*id)),
        Route::AnimeTorrents(id, episode) => {
            Box::new(entry::EntryPage::with_torrents(*id, *episode))
        }
        Route::Downloads => Box::<downloads::DownloadsPage>::default(),
        Route::Torrents => Box::<torrents::TorrentsPage>::default(),
        Route::AutoDownloader => Box::<auto_downloader::AutoDownloaderPage>::default(),
        Route::Extensions => Box::<extensions::ExtensionsPage>::default(),
        Route::Marketplace => Box::new(extensions::ExtensionsPage::at_marketplace()),
        Route::Playlists => Box::<playlists::PlaylistsPage>::default(),
        Route::Playlist(id) => Box::new(playlists::PlaylistPage::new(id)),
        Route::Server => Box::<server::ServerPage>::default(),
        Route::Stats => Box::<stats::StatsPage>::default(),
        Route::Year(year) => Box::new(year::YearPage::new(*year)),
        Route::Manga => Box::<manga::MangaPage>::default(),
        Route::MangaEntry(id) => Box::new(manga_entry::MangaEntryPage::new(*id)),
        Route::MangaReader(id, start) => {
            Box::new(manga_reader::MangaReaderPage::new(*id, start.clone()))
        }
        Route::Plugin { plugin, page } => Box::new(plugin::PluginPage::new(plugin, page)),
    }
}

/// Lays a page's content out between the window's edges, below the bar.
fn content<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let side = page_margin(ui.ctx()) as i8;
    let margin = egui::Margin {
        left: side,
        right: side,
        top: BAR_HEIGHT as i8 + 32,
        bottom: 96,
    };
    egui::Frame::new().inner_margin(margin).show(ui, add).inner
}
