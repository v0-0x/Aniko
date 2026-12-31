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
mod saved;
mod searches;
mod serve;
mod server;
mod settings;
mod share;
mod shelf;
mod sources;
mod stats;
mod subtitles;
mod theme;
mod torrents;
mod ui;
mod updates;
mod util;
mod views;
mod watch_order;

use std::env;
use std::ffi::OsString;
use std::path::{self, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;

use egui::{IconData, ViewportBuilder};
use url::Url;

use backend::Backend;
use desktop::{Call, IN_BACKGROUND, Instance, LockScreen, MainThread, Program, Request, Wanted};

fn main() -> ExitCode {
    let mut arguments = env::args_os().skip(1);
    let is_served = arguments
        .next()
        .is_some_and(|first| first == serve::COMMAND);
    // Only a program that's built for trying it out has the page.
    let ended = if server::HAS_PAGE && is_served {
        serve::run(arguments)
    } else {
        start().inspect_err(|e| desktop::say_it_failed(&e.to_string()))
    };
    match ended {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(), Box<dyn std::error::Error>> {
    desktop::share_memory();
    #[cfg(target_os = "macos")]
    util::macos::prepare();
    // Now, as an update puts another file in its place.
    let program = Program::this()?;
    let in_background = env::args().any(|arg| arg == IN_BACKGROUND);
    let call = Call {
        file: file_to_open(env::args_os().skip(1)),
    };
    let dir = paths::data_dir();
    paths::create_private_dir(&dir)?;
    let wanted = (!in_background).then(|| call.clone());
    let Some(mut instance) = Instance::claim(&dir, wanted)? else {
        return Ok(());
    };
    let mut main_thread = MainThread::new()?;
    let backend = loop {
        match Backend::open() {
            Ok(backend) => break backend,
            Err(e) if in_background => return Err(e.into()),
            Err(e) => {
                if !ui::show_failure(&mut main_thread, &e.to_string())? {
                    return Ok(());
                }
            }
        }
    };
    instance.answer(&backend);
    backend.start();
    LockScreen::watch(&backend);
    if let Some(file) = call.file {
        backend.ask(Request::Open(Some(Wanted::File(file))));
    }
    main_thread.listen(&backend)?;
    let left = run(&mut main_thread, &backend, &program, in_background)?;
    backend.sharing.stop(&backend);
    backend.server.stop();
    backend.torrents.streamer.stop();
    backend.downloads.close();
    backend.saved.close();
    if backend.is_restarting() {
        // The next one is to be the one that runs.
        drop(instance);
        let e = program.start_again(left.as_deref());
        return Err(format!("Sabiko couldn't start again: {e}").into());
    }
    Ok(())
}

/// The video Sabiko is to open, if it was started with one.
fn file_to_open(mut arguments: impl Iterator<Item = OsString>) -> Option<PathBuf> {
    let file = arguments.find(|a| !a.as_encoded_bytes().starts_with(b"-"))?;
    let address = file.to_str().and_then(|text| Url::parse(text).ok());
    match address.filter(|address| address.scheme() == "file") {
        Some(address) => address.to_file_path().ok(),
        None => path::absolute(file).ok(),
    }
}

/// Shows the window whenever it's wanted, until Sabiko is to end. Gives the
/// video that was to be opened, when that's left to a newer Sabiko.
fn run(
    main_thread: &mut MainThread,
    backend: &Arc<Backend>,
    program: &Program,
    in_background: bool,
) -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    program.show_icons(backend);
    let mut has_window = !(in_background && backend.settings().desktop.keep_running);
    loop {
        if has_window {
            show_window(main_thread, backend)?;
            if backend.is_ending() || !backend.settings().desktop.keep_running {
                return Ok(None);
            }
            desktop::give_back_memory();
            desktop::say_it_goes_on(backend);
        }
        let Request::Open(wanted) = main_thread.wait(backend)? else {
            return Ok(None);
        };
        if program.was_replaced() && backend.downloads.active_count() == 0 {
            backend.restart();
            return Ok(match wanted {
                Some(Wanted::File(file)) => Some(file),
                _ => None,
            });
        }
        if wanted.is_some() {
            // For the window, once it's there.
            backend.ask(Request::Open(wanted));
        }
        has_window = true;
    }
}

/// Shows the window until it's closed.
fn show_window(
    main_thread: &mut MainThread,
    backend: &Arc<Backend>,
) -> Result<(), Box<dyn std::error::Error>> {
    let logo = desktop::logo()?;
    // The Dock has a better one, from the app.
    let icon = if cfg!(target_os = "macos") {
        IconData::default()
    } else {
        IconData {
            width: logo.width(),
            height: logo.height(),
            rgba: logo.into_raw(),
        }
    };
    let window = ViewportBuilder::default()
        .with_title("Sabiko")
        .with_app_id("sabiko")
        .with_icon(icon);
    let place = ui::WindowPlace::load(&backend.db);
    let options = eframe::NativeOptions {
        viewport: place.put(window),
        centered: !place.is_known(),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let backend = Arc::clone(backend);
    let start = move |cc: &eframe::CreationContext<'_>| {
        let app = ui::App::new(cc, backend).map_err(|e| e.to_string())?;
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    main_thread.show(options, Box::new(start))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opens_the_file_its_started_with() {
        let file = |arguments: &[&str]| file_to_open(arguments.iter().map(OsString::from));
        assert_eq!(file(&["--background"]), None);
        let folder = if cfg!(windows) {
            "C:/videos"
        } else {
            "/videos"
        };
        let video = Some(PathBuf::from(format!("{folder}/One 01.mkv")));
        let address = format!("file:///{}/One%2001.mkv", folder.trim_start_matches('/'));
        assert_eq!(file(&["--x", &format!("{folder}/One 01.mkv")]), video);
        assert_eq!(file(&[&address]), video);
        assert!(file(&["01.mkv"]).is_some_and(|path| path.is_absolute()));
    }
}
