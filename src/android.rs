//! Sabiko inside its app for Android, which shows the page: everything but the
//! window. The rest of the app is in `android/`.

mod anicli;
mod anilist;
mod aniskip;
mod backend;
mod backup;
mod changes;
mod cleanup;
mod db;
mod desktop;
mod discord;
mod discover;
mod downloads;
mod episodes;
mod extensions;
mod filler;
mod folders;
mod history;
mod holidays;
mod images;
mod import;
mod jobs;
mod kept;
mod languages;
mod library;
mod manga;
mod notifications;
mod online;
mod paths;
mod player;
mod playlists;
mod programs;
mod providers;
mod recommended;
mod removed;
mod routes;
mod saved;
mod searches;
mod serve;
mod server;
mod settings;
mod share;
mod shelf;
mod sources;
mod stats;
mod theme;
mod torrents;
mod updates;
mod util;
mod views;
mod watch_order;

use std::env;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = env::args_os().skip(1);
    match arguments.next().as_ref().and_then(|first| first.to_str()) {
        Some(serve::COMMAND) => serve::run(arguments),
        // What the app asks for to know whether this runs at all.
        _ => {
            println!("Sabiko {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
    }
}
