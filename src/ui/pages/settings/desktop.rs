//! Sabiko as a program of the desktop.

use lucide_icons::Icon;

use super::{looking, setting, toggle};
use crate::desktop::{Request, autostart};
use crate::settings::Settings;
use crate::ui::cx::Cx;
use crate::ui::theme;
use crate::ui::widgets::{Look, badge_word, button, icon_button};
use crate::util::process::find_program;

pub fn show(ui: &mut egui::Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let keeps_running = &mut settings.desktop.keep_running;
    let help = "Downloads and the auto downloader go on without the window. An icon in the tray opens and quits Sabiko.";
    toggle(ui, "Keep running when closed", help, keeps_running);
    let was_on = autostart::is_on();
    let mut is_on = was_on;
    let help = if *keeps_running {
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
    for (name, command, use_) in [
        (
            "ani-cli",
            settings.ani_cli.path.as_str(),
            "Watching and downloading from its sites.",
        ),
        ("yt-dlp", "yt-dlp", "Faster downloads."),
        ("ffmpeg", "ffmpeg", "Downloads where yt-dlp isn't there."),
        (
            "mpv",
            settings.mpv.path.as_str(),
            "Playing in a window of its own.",
        ),
        ("GitHub CLI", "gh", "Updates from a private repository."),
    ] {
        program(ui, name, command, use_);
    }
}

fn program(ui: &mut egui::Ui, name: &str, command: &str, use_: &str) {
    let is_found = find_program(command).is_some();
    setting(ui, name, use_, |ui| {
        badge_word(ui, is_found);
        if let Some(command) = install_command(name).filter(|_| !is_found) {
            if icon_button(ui, Icon::Copy, "Copy the command").clicked() {
                ui.copy_text(command.clone());
            }
            ui.label(egui::RichText::new(command).font(theme::mono(12.0)));
        }
    });
}

/// What installs a program here.
fn install_command(name: &str) -> Option<String> {
    let has = |program| find_program(program).is_some();
    let package = match name {
        "GitHub CLI" if has("pacman") => "github-cli",
        "GitHub CLI" => "gh",
        name => name,
    };
    let command = if has("pacman") {
        // ani-cli is in the AUR.
        let helper = ["paru", "yay"].into_iter().find(|helper| has(helper));
        match (package, helper) {
            ("ani-cli", Some(helper)) => format!("{helper} -S ani-cli"),
            ("ani-cli", None) => return None,
            _ => format!("sudo pacman -S {package}"),
        }
    } else if has("apt") {
        format!("sudo apt install {package}")
    } else if has("dnf") {
        format!("sudo dnf install {package}")
    } else {
        return None;
    };
    Some(command)
}
