//! What the page asks for: the same the window shows and does, as JSON.

mod anime;
mod app;
mod auto;
mod browse;
mod cards;
mod manga;
mod online;
mod pictures;
mod playlists;
mod settings;
mod stats;
mod torrents;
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
        .merge(torrents::routes())
        .merge(auto::routes())
        .merge(manga::routes())
        .merge(playlists::routes())
        .merge(stats::routes())
        .merge(settings::routes())
        .merge(pictures::routes())
        .merge(video::routes())
}
