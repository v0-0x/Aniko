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
mod downloads;
mod episodes;
mod extensions;
mod filler;
mod history;
mod images;
mod import;
mod jobs;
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
mod searches;
mod server;
mod settings;
mod shelf;
mod stats;
mod torrents;
mod ui;
mod updates;
mod util;
mod views;
mod watch_order;

use std::env;
use std::path::Path;
use std::sync::Arc;

use egui::{ColorImage, IconData, ViewportBuilder};

use anilist::{MediaId, MediaKind};
use backend::Backend;
use desktop::{IN_BACKGROUND, Instance, Request};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    start().inspect_err(|e| desktop::say_it_failed(&e.to_string()))
}

fn start() -> Result<(), Box<dyn std::error::Error>> {
    // Now, as an update puts another file in its place.
    let program = env::current_exe()?;
    let in_background = env::args().any(|arg| arg == IN_BACKGROUND);
    let dir = paths::data_dir();
    paths::create_private_dir(&dir)?;
    let Some(mut instance) = Instance::claim(&dir, !in_background)? else {
        return Ok(());
    };
    let backend = Backend::open()?;
    instance.answer(&backend);
    backend.start();
    run(&backend, in_background)?;
    backend.server.stop();
    backend.downloads.close();
    if backend.is_restarting() {
        // The next one is to be the one that runs.
        drop(instance);
        return Err(start_again(&program));
    }
    Ok(())
}

fn start_again(program: &Path) -> Box<dyn std::error::Error> {
    let e = desktop::start_again(program);
    format!("Sabiko couldn't start again: {e}").into()
}

/// Shows the window whenever it's wanted, until Sabiko is to end.
fn run(backend: &Arc<Backend>, in_background: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mut media = None;
    let mut has_window = !(in_background && backend.settings().desktop.keep_running);
    loop {
        if has_window {
            show_window(backend, media.take())?;
            if backend.is_ending() || !backend.settings().desktop.keep_running {
                return Ok(());
            }
            desktop::give_back_memory();
            desktop::say_it_goes_on(backend);
        }
        match backend.requests().wait() {
            Request::Open(wanted) => (has_window, media) = (true, wanted),
            Request::Quit => return Ok(()),
        }
    }
}

/// Shows the window until it's closed.
fn show_window(
    backend: &Arc<Backend>,
    media: Option<(MediaKind, MediaId)>,
) -> Result<(), Box<dyn std::error::Error>> {
    let logo = desktop::logo()?;
    let picture =
        ColorImage::from_rgba_unmultiplied([logo.width() as usize, logo.height() as usize], &logo);
    let icon = IconData {
        width: logo.width(),
        height: logo.height(),
        rgba: logo.into_raw(),
    };
    let window = ViewportBuilder::default()
        .with_title("Sabiko")
        .with_app_id("sabiko")
        .with_icon(icon);
    let options = eframe::NativeOptions {
        viewport: ui::WindowPlace::load(&backend.db).put(window),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let backend = Arc::clone(backend);
    let start = move |cc: &eframe::CreationContext<'_>| {
        let app = ui::App::new(cc, backend, picture, media).map_err(|e| e.to_string())?;
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("Sabiko", options, Box::new(start))?;
    Ok(())
}
