//! Sabiko: Aniko rebuilt as one native program.

// Without a terminal's window behind its own.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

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
mod searches;
mod serve;
mod server;
mod settings;
mod share;
mod shelf;
mod stats;
mod theme;
mod torrents;
#[cfg(not(target_os = "android"))]
mod ui;
mod updates;
mod util;
mod views;
mod watch_order;
#[cfg(not(target_os = "android"))]
mod window;

use std::env;

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut arguments = env::args_os().skip(1);
    let first = arguments.next();
    match first.as_ref().and_then(|a| a.to_str()) {
        Some("--version") => {
            println!("Sabiko {}", env!("CARGO_PKG_VERSION"));
            Ok(())
        }
        Some(serve::COMMAND) => serve::run(arguments),
        _ => run(),
    }
}

#[cfg(not(target_os = "android"))]
use window::run;

#[cfg(target_os = "android")]
fn run() -> Result<(), Box<dyn std::error::Error>> {
    Err("Sabiko has no window here: start it with `serve`.".into())
}
