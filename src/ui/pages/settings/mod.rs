//! Settings. A change is saved as it's made.

mod appearance;
mod backup;
mod data;
mod desktop;
mod downloads;
mod extensions;
mod library;
pub mod looking;
mod manga;
mod online;
mod playback;
mod torrents;

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{Id, RichText, Sense, Slider, TextEdit};
use lucide_icons::Icon;

use super::content;
use crate::jobs::Task;
use crate::settings::{NotifySettings, Settings};
use crate::ui::cx::{Action, Cx, Page};
use crate::ui::theme::{self, Theme};
use crate::ui::updates;
use crate::ui::widgets::{
    Look, button, empty, muted, page_title, paint_picture, secret_field, switch, tabs, text_field,
};

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
enum Section {
    #[default]
    Library,
    Playback,
    Online,
    Downloads,
    Torrents,
    Manga,
    Extensions,
    Appearance,
    Desktop,
    Account,
    Data,
    Updates,
}

/// The sections, each with its name and other words it's looked for by.
const SECTIONS: [(Section, &str, &str); 12] = [
    (Section::Library, "Library", "scan files"),
    (Section::Playback, "Playback", "player video"),
    (Section::Online, "Watching online", "streaming ani-cli"),
    (Section::Downloads, "Downloads", ""),
    (
        Section::Torrents,
        "Torrents",
        "qbittorrent transmission nyaa rss",
    ),
    (Section::Manga, "Manga", "reader"),
    (Section::Extensions, "Extensions", "marketplace plugins"),
    (Section::Appearance, "Appearance", "ui look"),
    (Section::Desktop, "Desktop app", "programs install"),
    (
        Section::Account,
        "Account",
        "anilist login notifications alerts",
    ),
    (Section::Data, "Data", "backup cache logs"),
    (Section::Updates, "Updates", "version about beta"),
];

#[derive(Default)]
pub struct SettingsPage {
    section: Section,
    /// What's being looked for in all of them.
    looked_for: String,
    data: data::DataSection,
}

impl SettingsPage {
    /// Open at how Sabiko looks.
    pub fn at_looks() -> Self {
        Self {
            section: Section::Appearance,
            ..Self::default()
        }
    }

    /// Open at what's about new versions.
    pub fn at_updates() -> Self {
        Self {
            section: Section::Updates,
            ..Self::default()
        }
    }
}

impl Page for SettingsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let mut settings = cx.settings.clone();
        content(ui, |ui| {
            ui.set_max_width(1040.0);
            ui.horizontal(|ui| {
                page_title(ui, "Settings");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    text_field(ui, &mut self.looked_for, "Find a setting", 220.0);
                });
            });
            let words = looking::words(&self.looked_for);
            if words.is_empty() {
                let sections = SECTIONS.map(|(section, name, _)| (section, name, None));
                tabs(ui, &mut self.section, &sections);
                ui.add_space(16.0);
                self.section(ui, cx, &mut settings, self.section);
                return;
            }
            ui.add_space(8.0);
            let mut found = 0;
            for (section, name, about) in SECTIONS {
                found += looking::section(ui, name, about, &words, |ui| {
                    self.section(ui, cx, &mut settings, section);
                });
            }
            if found == 0 {
                empty(ui, Icon::SearchX, "No such setting", "Try fewer words.");
            }
        });
        if settings != *cx.settings {
            cx.backend.save_settings(settings);
        }
    }
}

impl SettingsPage {
    fn section(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        settings: &mut Settings,
        section: Section,
    ) {
        match section {
            Section::Library => library::show(ui, cx, settings),
            Section::Playback => playback::show(ui, settings),
            Section::Online => online::show(ui, cx, settings),
            Section::Downloads => downloads::show(ui, cx, settings),
            Section::Torrents => torrents::show(ui, cx, settings),
            Section::Manga => manga::show(ui, cx, settings),
            Section::Extensions => extensions::show(ui, cx, settings),
            Section::Appearance => appearance::show(ui, settings),
            Section::Desktop => desktop::show(ui, cx, settings),
            Section::Account => {
                account(ui, cx, settings);
                notifications(ui, settings);
            }
            Section::Data => self.data.show(ui, cx),
            Section::Updates => updates::about(ui, cx, settings),
        }
    }
}

/// A setting: its name and what it does at the left, how it's set at the right.
pub fn setting(ui: &mut egui::Ui, name: &str, help: &str, add: impl FnOnce(&mut egui::Ui)) {
    if !looking::shows(ui, &format!("{name} {help}")) {
        return;
    }
    ui.horizontal(|ui| {
        let width = ui.available_width();
        ui.vertical(|ui| {
            ui.set_width(width * 0.58);
            if help.is_empty() {
                // In the middle of the row, like what's set.
                ui.add_space(7.0);
            }
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(name).font(theme::medium(14.0)));
            if !help.is_empty() {
                ui.scope(|ui| {
                    ui.set_max_width(width * 0.55);
                    muted(ui, help);
                });
            }
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), add);
    });
    ui.add_space(14.0);
}

fn toggle(ui: &mut egui::Ui, name: &str, help: &str, on: &mut bool) {
    setting(ui, name, help, |ui| {
        switch(ui, on);
    });
}

/// A text that counts only once it's all typed: with a part of a password,
/// a program would be asked in vain.
fn committed_field(
    ui: &mut egui::Ui,
    name: &str,
    value: &mut String,
    hint: &str,
    width: f32,
    is_secret: bool,
) {
    let id = Id::unique(name);
    let typed = ui.data(|d| d.get_temp::<String>(id));
    let mut text = typed.unwrap_or_else(|| value.clone());
    let field = if is_secret {
        secret_field(ui, &mut text, hint, width)
    } else {
        text_field(ui, &mut text, hint, width)
    };
    if field.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
        if field.lost_focus() {
            *value = text;
        }
    }
}

/// The same for lines of text.
fn committed_lines(ui: &mut egui::Ui, name: &str, value: &mut Vec<String>, width: f32) {
    let id = Id::unique(name);
    let typed = ui.data(|d| d.get_temp::<String>(id));
    let mut text = typed.unwrap_or_else(|| value.join("\n"));
    let field = TextEdit::multiline(&mut text)
        .desired_rows(4)
        .desired_width(width)
        .font(theme::mono(12.5));
    let field = ui.add(field);
    if field.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
    } else {
        ui.data_mut(|d| d.remove::<String>(id));
        if field.lost_focus() {
            let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
            *value = lines.map(String::from).collect();
        }
    }
}

/// A button that opens the system's window to choose a folder in, and what
/// was chosen there once it is.
fn choose_folder(ui: &mut egui::Ui, cx: &Cx<'_>, look: Look, label: &str) -> Option<PathBuf> {
    type Choosing = Arc<Mutex<Task<Option<PathBuf>>>>;
    let id = ui.scope_id().with(label);
    let choosing = ui.data(|d| d.get_temp::<Choosing>(id));
    let chosen = choosing.as_ref().and_then(|task| task.lock().ok()?.take());
    if chosen.is_some() {
        ui.data_mut(|d| d.remove::<Choosing>(id));
    }
    let show = |ui: &mut egui::Ui| button(ui, look, Some(Icon::FolderOpen), label).clicked();
    if ui.add_enabled_ui(choosing.is_none(), show).inner {
        let choose = |_: &_| rfd::FileDialog::new().pick_folder();
        let task: Choosing = Arc::new(Mutex::new(cx.backend.run(choose)));
        ui.data_mut(|d| d.insert_temp(id, task));
    }
    chosen.flatten()
}

/// A folder that has a usual place unless one is chosen.
fn folder(ui: &mut egui::Ui, cx: &Cx<'_>, dir: &mut PathBuf, usual: &str) {
    ui.horizontal(|ui| {
        let is_usual = dir.as_os_str().is_empty();
        let name = if is_usual {
            usual.to_owned()
        } else {
            dir.display().to_string()
        };
        muted(ui, name);
        if let Some(chosen) = choose_folder(ui, cx, Look::Word, "Choose") {
            *dir = chosen;
        }
        if !is_usual && button(ui, Look::Word, None, "Reset").clicked() {
            *dir = PathBuf::new();
        }
    });
}

fn percent(ui: &mut egui::Ui, value: &mut f64, range: std::ops::RangeInclusive<f64>) {
    let shown = |value: f64, _| format!("{:.0}%", value * 100.0);
    ui.add(
        Slider::new(value, range)
            .step_by(0.01)
            .custom_formatter(shown),
    );
}

fn notifications(ui: &mut egui::Ui, settings: &mut Settings) {
    looking::part(ui, "Alerts");
    let NotifySettings {
        new_episodes,
        downloads,
    } = &mut settings.notify;
    let help = "For anime you're watching. On your desktop too, while Sabiko isn't in front.";
    toggle(ui, "New episodes", help, new_episodes);
    let help = "When a download finishes or new episodes reach your library.";
    toggle(ui, "Episodes ready to watch", help, downloads);
    let help =
        "Alerts wait in the bell, and only what goes wrong shows. Also in the account's menu.";
    let mutes = &mut settings.ui.mute_notices;
    toggle(ui, "Mute pop-ups", help, mutes);
}

fn account(ui: &mut egui::Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    match cx.backend.anilist.viewer() {
        Some(viewer) => {
            let help = "Lists, progress and scores sync with AniList.";
            setting(ui, &viewer.name, help, |ui| {
                if button(ui, Look::Word, Some(Icon::LogOut), "Log out").clicked() {
                    cx.backend.logout();
                }
                let (rect, _) = ui.allocate_exact_size(egui::Vec2::splat(36.0), Sense::hover());
                ui.painter()
                    .rect_filled(rect, 18.0, Theme::of(ui.ctx()).surface);
                paint_picture(ui, cx.images, &viewer.avatar.large, rect, 18.0, 1.0);
            });
        }
        None => {
            let help = "Your list is stored on this computer until you log in to AniList.";
            setting(ui, "Not connected", help, |ui| {
                let label = "Log in with AniList";
                if button(ui, Look::Filled, Some(Icon::LogIn), label).clicked() {
                    cx.actions.push(Action::LogIn);
                }
            });
        }
    }
    let help = "Nothing goes to the internet: what's on this computer still plays, and your progress goes to AniList later.";
    toggle(ui, "Offline mode", help, &mut settings.offline);
    let help = "Change it only to use an AniList API client of your own.";
    setting(ui, "AniList client ID", help, |ui| {
        let id = &mut settings.anilist.client_id;
        committed_field(ui, "anilist-client", id, "13985", 120.0, false);
    });
}
