//! Extensions: sources of torrents, streams and manga written in JavaScript,
//! from a marketplace.

use std::sync::Arc;

use crate::db::Db;
use crate::providers::{MangaProvider, OnlineProvider, TorrentProvider};

pub struct Extensions {
    db: Arc<Db>,
}

impl Extensions {
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    /// The ones that are on, by name; so are those below.
    pub fn torrent_providers(&self) -> Vec<Arc<dyn TorrentProvider>> {
        Vec::new()
    }

    pub fn online_providers(&self) -> Vec<Arc<dyn OnlineProvider>> {
        Vec::new()
    }

    pub fn manga_providers(&self) -> Vec<Arc<dyn MangaProvider>> {
        Vec::new()
    }
}
