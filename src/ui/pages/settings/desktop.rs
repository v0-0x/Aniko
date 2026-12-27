//! Aniko as a program of the desktop, and the others it uses.

use egui::{OpenUrl, Ui};
use lucide_icons::Icon;

use super::installed::Installed;
use super::looking;
use super::rows::{setting, status, toggle};
use crate::desktop::{Request, autostart};
use crate::programs::{self, Program};
use crate::settings::Settings;
use crate::ui::cx::Cx;
use crate::ui::theme::Theme;
use crate::ui::widgets::{Button, Look, Size};

pub fn show(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings, installed: &mut Installed) {
    looking::group(ui, "Desktop app", "", |ui| {
        let keeps_running = &mut settings.desktop.keep_running;
        let help = if cfg!(target_os = "macos") {
            "Streaming, downloads and the auto downloader keep going. Quit with Cmd+Q."
        } else {
            "Streaming, downloads and the auto downloader keep going. Open or quit from the tray icon."
        };
        let name = "Keep running when the window is closed";
        toggle(ui, name, help, keeps_running);
        let help = if *keeps_running {
            "Starts in the background, without its window."
        } else {
            "Opens its window. Turn on the setting above to start in the background."
        };
        let mut starts = autostart::is_on();
        if toggle(ui, "Start Aniko when you log in", help, &mut starts) {
            cx.backend.attempt(move |_| autostart::set(starts));
        }
        let frees = &mut settings.desktop.free_when_locked;
        let help = "After 5 minutes locked. Not while a video plays.";
        toggle(ui, "Free memory while the computer is locked", help, frees);
        let help = "Also stops streaming to other devices, downloads and sharing.";
        setting(ui, "Quit Aniko", help, |ui| {
            let button = Button::new("Quit").look(Look::Quiet).size(Size::Small);
            if button.show(ui).clicked() {
                cx.backend.ask(Request::Quit);
            }
        });
    });
    installed.look(ui, cx);
    looking::group(ui, "Programs", "", |ui| {
        for program in &programs::ALL {
            let is_missing = installed.is_known() && !installed.has(program.name);
            let help = about(cx, program, is_missing);
            setting(ui, program.name, &help, |ui| {
                if installed.is_known() {
                    state_of(ui, program, is_missing);
                }
            });
        }
        install_missing(ui, cx, installed);
    });
}

/// What a program is for, and how to get it or how far that is.
fn about(cx: &Cx<'_>, program: &Program, is_missing: bool) -> String {
    let about = program.about;
    if !is_missing {
        return about.to_owned();
    }
    let progress = cx.backend.installer.progress(program.name);
    if let Some(progress) = progress {
        return progress.message;
    }
    match program.install_command() {
        Some(command) if !program.can_install() => format!("{about}. Install with: {command}"),
        _ => about.to_owned(),
    }
}

/// Whether a program is there, and what helps to install it by hand.
fn state_of(ui: &mut Ui, program: &Program, is_missing: bool) {
    let theme = Theme::of(ui.ctx());
    if !is_missing {
        status(ui, "Found", theme.good());
        return;
    }
    status(ui, "Not found", theme.bad());
    if program.can_install() {
        return;
    }
    if let Some(command) = program.install_command() {
        let copy = Button::icon(Icon::Copy, "Copy the command").size(Size::Small);
        if copy.show(ui).clicked() {
            ui.copy_text(command);
        }
        return;
    }
    let how = Button::new("How to install").size(Size::Small);
    if how.look(Look::Quiet).show(ui).clicked() {
        ui.ctx().open_url(OpenUrl::new_tab(program.page));
    }
}

/// All those that Aniko can install itself at once.
fn install_missing(ui: &mut Ui, cx: &Cx<'_>, installed: &Installed) {
    let is_missing = |p: &&Program| p.can_install() && !installed.has(p.name);
    let missing: Vec<_> = programs::ALL.iter().filter(is_missing).collect();
    if !installed.is_known() || missing.is_empty() {
        return;
    }
    let help = "Downloads them into Aniko's folder. No administrator rights needed.";
    setting(ui, "Install missing programs", help, |ui| {
        let is_working = cx.backend.installer.is_working();
        let label = if is_working {
            "Installing…"
        } else {
            "Install"
        };
        let button = Button::new(label).look(Look::Filled).size(Size::Small);
        if button.loading(is_working).show(ui).clicked() {
            programs::install(cx.backend, missing.iter().map(|p| p.name));
        }
    });
}
