//! Watching without downloading first, and the ani-cli that finds it.

use std::path::PathBuf;

use egui::{Ui, vec2};
use lucide_icons::Icon;

use super::fields::{Typed, folder};
use super::installed::Installed;
use super::looking;
use super::playback::SCREENS;
use super::rows::{Row, setting, setting_below, status, toggle};
use crate::downloads::QUALITIES;
use crate::online;
use crate::programs;
use crate::settings::{Downloader, Settings, StreamMode};
use crate::ui::cx::Cx;
use crate::ui::programs_notice::how_to_get;
use crate::ui::theme::Theme;
use crate::ui::widgets::{Button, Look, Size, dropdown_of};

pub fn show(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings, installed: &mut Installed) {
    installed.look(ui, cx);
    looking::group(ui, "Online streaming", "", |ui| {
        let stream = &mut settings.online_stream;
        toggle(ui, "Enable online streaming", "", &mut stream.enabled);
        let help = "Install more from the marketplace";
        setting(ui, "Default provider", help, |ui| {
            let providers = online::providers(cx.backend);
            let chosen = &mut stream.default_provider;
            dropdown_of(ui, "provider", 224.0, chosen, &providers);
        });
        let help = "Other devices always use the in-app player, and so do torrents";
        setting(ui, "Play streams in", help, |ui| {
            let screen = &mut settings.playback.stream_screen;
            dropdown_of(ui, "player", 176.0, screen, &SCREENS);
        });
    });
    let about = "Finds sub and dub streams and downloads. Keep it updated.";
    looking::group(ui, "ani-cli", about, |ui| {
        setting(ui, "Status", "", |ui| {
            if installed.is_known() {
                what_is_there(ui, cx, installed);
            }
        });
        let is_missing = installed.is_known() && !installed.has("ani-cli");
        if is_missing && cx.backend.sharing.ani_cli_from(cx.backend).is_none() {
            let row = Row::new("Install ani-cli");
            let show = |ui: &mut Ui| how_to_get(ui, cx, &programs::ANI_CLI);
            if programs::ANI_CLI.can_install() {
                row.beside(ui, show);
            } else {
                row.below(ui, show);
            }
        }
        ani_cli(ui, cx, settings);
    });
}

/// The programs that find streams and save them, from the right.
fn what_is_there(ui: &mut Ui, cx: &Cx<'_>, installed: &Installed) {
    let theme = Theme::of(ui.ctx());
    for name in ["ffmpeg", "yt-dlp"] {
        let (mark, color) = if installed.has(name) {
            ("✓", theme.good())
        } else {
            ("✗", theme.muted)
        };
        status(ui, &format!("{name} {mark}"), color);
    }
    match installed.ani_cli() {
        Some(version) => status(ui, &format!("ani-cli {version}"), theme.good()),
        None if installed.has("ani-cli") => status(ui, "ani-cli", theme.good()),
        None => match cx.backend.sharing.ani_cli_from(cx.backend) {
            Some(host) => status(ui, &format!("Uses {host}'s ani-cli"), theme.good()),
            None => status(ui, "ani-cli not found", theme.bad()),
        },
    };
}

fn ani_cli(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let library = settings.library.folders.first();
    let library = library.map_or("not set".to_owned(), |dir| dir.display().to_string());
    let ani_cli = &mut settings.ani_cli;
    setting_below(ui, "Executable", "", |ui| {
        let field = Typed::new("ani-cli").with(Icon::Terminal);
        field.show(ui, &mut ani_cli.path);
    });
    setting(ui, "Default audio", "", |ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
        for (mode, name) in [(StreamMode::Dub, "Dub"), (StreamMode::Sub, "Sub")] {
            let look = if ani_cli.default_mode == mode {
                Look::Chosen
            } else {
                Look::Quiet
            };
            let button = Button::new(name).look(look).size(Size::Tiny);
            if button.show(ui).clicked() {
                ani_cli.default_mode = mode;
            }
        }
    });
    setting(ui, "Quality", "", |ui| {
        let qualities = QUALITIES.map(|(quality, name)| (quality.to_owned(), name));
        dropdown_of(ui, "quality", 160.0, &mut ani_cli.quality, &qualities);
    });
    setting(ui, "Downloader", "", |ui| {
        let programs = [
            (Downloader::Auto, "Automatic"),
            (Downloader::YtDlp, "yt-dlp"),
            (Downloader::Ffmpeg, "ffmpeg"),
        ];
        dropdown_of(ui, "with", 160.0, &mut ani_cli.downloader, &programs);
    });
    let help = format!("Empty uses your library folder: {library}");
    setting_below(ui, "Download folder", &help, |ui| {
        let dir: &mut PathBuf = &mut ani_cli.download_dir;
        folder(ui, cx, dir, "Library folder", f32::INFINITY);
    });
}
