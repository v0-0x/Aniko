//! What the page asks for: the same the window shows and does, as JSON.

mod anime;
mod app;
mod auto;
mod browse;
mod cards;
mod computer;
mod data;
mod extensions;
mod manga;
mod online;
mod pictures;
mod playlists;
mod plugins;
mod profile;
mod saved;
mod settings;
mod sharing;
mod stats;
mod themes;
mod tools;
mod torrents;
mod updates;
mod uploads;
mod video;

use std::sync::Arc;

use axum::Router;

use crate::backend::Backend;

/// What every answer is made from.
type Of = axum::extract::State<Arc<Backend>>;

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .merge(app::routes())
        .merge(browse::routes())
        .merge(anime::routes())
        .merge(online::routes())
        .merge(tools::routes())
        .merge(torrents::routes())
        .merge(auto::routes())
        .merge(manga::routes())
        .merge(playlists::routes())
        .merge(stats::routes())
        .merge(profile::routes())
        .merge(themes::routes())
        .merge(extensions::routes())
        .merge(plugins::routes())
        .merge(saved::routes())
        .merge(settings::routes())
        .merge(sharing::routes())
        .merge(uploads::routes())
        .merge(computer::routes())
        .merge(data::routes())
        .merge(updates::routes())
        .merge(pictures::routes())
        .merge(video::routes())
}
