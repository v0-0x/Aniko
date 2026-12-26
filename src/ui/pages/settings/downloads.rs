//! Where episodes are saved, and with what.

use super::{folder, looking, setting};
use crate::downloads::download_dir;
use crate::settings::{Downloader, Settings};
use crate::ui::cx::Cx;
use crate::ui::widgets::{choices, dropdown};
use crate::util::process::find_program;

pub fn show(ui: &mut egui::Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let library = &mut settings.library;
    let help = "New anime get a folder of their own there. More episodes go where the others are.";
    match download_dir(library) {
        Some(dir) => setting(ui, "Download to", help, |ui| {
            let folders = library.folders.iter();
            let folders: Vec<_> = folders
                .map(|f| (f.clone(), f.display().to_string()))
                .collect();
            let mut chosen = dir;
            if dropdown(ui, "download-dir", &mut chosen, &folders) {
                library.download_dir = chosen;
            }
        }),
        None => {
            looking::note(ui, "Add a library folder first: downloads go there.");
        }
    }
    let help = "Streams can go somewhere else than torrents.";
    setting(ui, "Streams go to", help, |ui| {
        let dir = &mut settings.ani_cli.download_dir;
        folder(ui, cx, dir, "The library");
    });
    let help = "What saves streams. By itself, it's yt-dlp if that's installed, or else ffmpeg.";
    setting(ui, "Download with", help, |ui| {
        let programs = [
            (Downloader::Ffmpeg, "ffmpeg"),
            (Downloader::YtDlp, "yt-dlp"),
            (Downloader::Auto, "What there is"),
        ];
        choices(ui, &mut settings.ani_cli.downloader, &programs);
    });
    if find_program("yt-dlp").is_none() && find_program("ffmpeg").is_none() {
        looking::note(
            ui,
            "Neither is installed here: downloading needs one of them.",
        );
    }
}
