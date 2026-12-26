//! The mpv that has a window of its own.

use egui::Ui;
use lucide_icons::Icon;

use super::fields::Typed;
use super::installed::Installed;
use super::looking;
use super::rows::{found, setting, setting_below, toggle};
use crate::programs;
use crate::settings::Settings;
use crate::ui::cx::Cx;

const EXAMPLE: &str = if cfg!(windows) {
    r"C:\Program Files\mpv\mpv.exe"
} else if cfg!(target_os = "macos") {
    "/opt/homebrew/bin/mpv"
} else {
    "/usr/bin/mpv"
};

pub fn show(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings, installed: &mut Installed) {
    installed.look(ui, cx);
    let mpv = &mut settings.mpv;
    looking::group(ui, "mpv", "", |ui| {
        setting(ui, "Status", "", |ui| {
            ui.set_min_height(24.0);
            if installed.is_known() {
                found(ui, "mpv", installed.has("mpv"));
            }
        });
        let install = programs::MPV.install_command();
        let install = install.map_or_else(|| programs::MPV.page.to_owned(), |command| command);
        let help = format!("Name or full path, like {EXAMPLE}. Install with: {install}");
        setting_below(ui, "Executable", &help, |ui| {
            Typed::new("mpv")
                .with(Icon::Terminal)
                .show(ui, &mut mpv.path);
        });
        let help = "For example --profile=gpu-hq --hwdec=auto";
        setting_below(ui, "Extra arguments", help, |ui| {
            Typed::new("").show(ui, &mut mpv.extra_args);
        });
        toggle(ui, "Start in fullscreen", "", &mut mpv.fullscreen);
    });
}
