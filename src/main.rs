//! Sabiko: Aniko rebuilt as one native program.

mod anicli;
mod anilist;
mod aniskip;
mod backend;
mod backup;
mod cleanup;
mod db;
mod discord;
mod downloads;
mod episodes;
mod extensions;
mod filler;
mod history;
mod images;
mod import;
mod jobs;
mod library;
mod manga;
mod notifications;
mod online;
mod paths;
mod player;
mod playlists;
mod providers;
mod settings;
mod stats;
mod torrents;
mod ui;
mod util;
mod views;
mod watch_order;

use egui::{ColorImage, IconData, ViewportBuilder};

const LOGO: &[u8] = include_bytes!("../packaging/icons/sabiko-128.png");

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let logo = image::load_from_memory(LOGO)?.into_rgba8();
    let size = [logo.width() as usize, logo.height() as usize];
    let picture = ColorImage::from_rgba_unmultiplied(size, &logo);
    let icon = IconData {
        width: logo.width(),
        height: logo.height(),
        rgba: logo.into_raw(),
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Sabiko")
            .with_app_id("sabiko")
            .with_icon(icon)
            .with_inner_size([1360.0, 860.0])
            .with_min_inner_size([900.0, 560.0]),
        renderer: eframe::Renderer::Glow,
        ..Default::default()
    };
    let start = move |cc: &eframe::CreationContext<'_>| {
        let app = ui::App::new(cc, picture).map_err(|e| e.to_string())?;
        Ok(Box::new(app) as Box<dyn eframe::App>)
    };
    eframe::run_native("Sabiko", options, Box::new(start))?;
    Ok(())
}
