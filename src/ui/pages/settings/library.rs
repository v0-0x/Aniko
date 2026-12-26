//! Where the user's anime are, and how they're recognised.

use lucide_icons::Icon;

use super::{committed_lines, looking, percent, setting, toggle};
use crate::settings::Settings;
use crate::ui::cx::Cx;
use crate::ui::folder_choice::choose_folder;
use crate::ui::theme::Theme;
use crate::ui::widgets::{Look, icon, icon_button};

pub fn show(ui: &mut egui::Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let library = &mut settings.library;
    let mut is_on = !library.off;
    let help =
        "Off, this computer has no anime of its own. Its folders and files stay as they are.";
    toggle(ui, "A library on this computer", help, &mut is_on);
    library.off = !is_on;
    if library.off {
        return;
    }
    let help = "Where your anime is. Nothing in them changes unless you clean up.";
    setting(ui, "Folders", help, |ui| {
        let chosen = choose_folder(ui, cx, Look::Filled, "Add a folder");
        library
            .folders
            .extend(chosen.filter(|dir| !library.folders.contains(dir)));
    });
    let mut removed = None;
    for (index, folder) in library.folders.iter().enumerate() {
        let name = folder.to_string_lossy();
        if !looking::shows(ui, &format!("folders {name}")) {
            continue;
        }
        ui.horizontal(|ui| {
            ui.label(icon(Icon::Folder, 16.0).color(Theme::of(ui.ctx()).muted));
            ui.label(name);
            if icon_button(ui, Icon::X, "Remove").clicked() {
                removed = Some(index);
            }
        });
    }
    if let Some(index) = removed {
        library.folders.remove(index);
    }
    ui.add_space(14.0);
    let help = "New and removed files show up by themselves.";
    toggle(ui, "Watch the folders", help, &mut library.auto_refresh);
    let refreshes = &mut library.refresh_on_startup;
    toggle(ui, "Refresh when Sabiko starts", "", refreshes);
    looking::part(ui, "Matching");
    let help = "How alike a file's name and an anime's have to be. Lower finds more, and more that's wrong.";
    setting(ui, "Match from", help, |ui| {
        percent(ui, &mut library.match_threshold, 0.3..=0.95);
    });
    let help = "Looks on all of AniList for what isn't on your list.";
    let outside = &mut library.match_outside_list;
    toggle(ui, "Match anime that aren't on my list", help, outside);
    let help = "Names of files and folders to leave out, one on each line, like *sample*.";
    setting(ui, "Ignore", help, |ui| {
        committed_lines(ui, "ignored", &mut library.ignore_patterns, 260.0);
    });
}
