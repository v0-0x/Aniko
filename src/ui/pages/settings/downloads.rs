//! Where episodes are saved, and with what.

use egui::ComboBox;

use super::setting;
use crate::downloads::download_dir;
use crate::settings::{Downloader, Settings};
use crate::ui::cx::Cx;
use crate::ui::widgets::{choices, muted};
use crate::util::process::find_program;

pub fn show(ui: &mut egui::Ui, _: &mut Cx<'_>, settings: &mut Settings) {
    let library = &mut settings.library;
    let help = "New anime get a folder of their own there. More episodes go where the others are.";
    match download_dir(library) {
        Some(dir) => setting(ui, "Download to", help, |ui| {
            ComboBox::from_id_salt("download-dir")
                .selected_text(dir.to_string_lossy())
                .show_ui(ui, |ui| {
                    for folder in &library.folders {
                        let name = folder.to_string_lossy();
                        ui.selectable_value(&mut library.download_dir, folder.clone(), name);
                    }
                });
        }),
        None => {
            muted(ui, "Add a library folder first: downloads go there.");
            ui.add_space(14.0);
        }
    }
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
        muted(
            ui,
            "Neither is installed here: downloading needs one of them.",
        );
    }
}
