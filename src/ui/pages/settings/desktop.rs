//! Sabiko as a program of the desktop.

use lucide_icons::Icon;

use super::{looking, setting, toggle};
use crate::desktop::{Request, autostart};
use crate::programs;
use crate::settings::Settings;
use crate::ui::cx::Cx;
use crate::ui::programs_notice::how_to_get;
use crate::ui::widgets::{Look, badge_word, button};

pub fn show(ui: &mut egui::Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let keeps_running = &mut settings.desktop.keep_running;
    let help = if cfg!(target_os = "macos") {
        "Downloads and the auto downloader go on without the window. Sabiko stays in the Dock: a click opens its window again."
    } else {
        "Downloads and the auto downloader go on without the window. An icon in the tray opens and quits Sabiko."
    };
    toggle(ui, "Keep running when closed", help, keeps_running);
    let was_on = autostart::is_on();
    let mut is_on = was_on;
    let help = if *keeps_running && cfg!(target_os = "macos") {
        "In the Dock, without its window."
    } else if *keeps_running {
        "In the tray, without its window."
    } else {
        "With its window, unless it keeps running when closed."
    };
    toggle(ui, "Start when I log in", help, &mut is_on);
    if is_on != was_on {
        cx.backend.attempt(move |_| autostart::set(is_on));
    }
    let frees = &mut settings.desktop.free_when_locked;
    let help = "After 5 minutes locked. Not while a video plays.";
    toggle(ui, "Free memory while the computer is locked", help, frees);
    if settings.desktop.keep_running {
        setting(ui, "Quit", "Ends Sabiko, not only its window.", |ui| {
            if button(ui, Look::Word, Some(Icon::Power), "Quit Sabiko").clicked() {
                cx.backend.ask(Request::Quit);
            }
        });
    }
    looking::part(ui, "Programs");
    looking::note(ui, "What Sabiko uses of what's on this computer.");
    for program in &programs::ALL {
        setting(ui, program.name, program.about, |ui| {
            let is_found = program.is_installed(settings);
            badge_word(ui, is_found);
            if !is_found {
                how_to_get(ui, cx, program);
            }
        });
    }
}
