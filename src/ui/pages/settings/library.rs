//! Where the user's anime are, and how they're recognised.

use std::path::PathBuf;

use egui::Ui;
use lucide_icons::Icon;

use super::fields::{folder, lines, slider};
use super::looking;
use super::rows::{Row, setting, setting_below, toggle};
use crate::settings::{LibrarySettings, Settings};
use crate::ui::cx::{Cx, Route, Section};
use crate::ui::widgets::{Button, Look, Size, dropdown_of, line};

const HINT: &str = if cfg!(windows) {
    r"D:\Anime"
} else {
    "/mnt/big/Media/Anime"
};

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    let library = &mut settings.library;
    looking::group(ui, "Local library", "", |ui| {
        let help = if library.off {
            "Off. This computer plays only libraries shared with it. Its folders are kept."
        } else {
            "Turn off to use only shared libraries. Nothing is deleted from the disk."
        };
        let mut is_on = !library.off;
        if toggle(ui, "A library on this computer", help, &mut is_on) {
            library.off = !is_on;
        }
    });
    if !library.off {
        looking::group(ui, "Folders", "", |ui| folders(ui, cx, library));
        looking::group(ui, "Scanning", "", |ui| {
            let help = "Pick up videos as they come and go, and drives as they're connected";
            let refreshes = &mut library.auto_refresh;
            toggle(ui, "Automatically refresh library", help, refreshes);
            let refreshes = &mut library.refresh_on_startup;
            let help =
                "Look for what changed while Aniko was closed. Only folders that did are read.";
            toggle(ui, "Refresh library on startup", help, refreshes);
        });
    }
    looking::group(ui, "Library sharing", "", |ui| {
        let name = "Share this library with your other computers and TVs";
        setting(ui, name, "Choose who gets it in Devices.", |ui| {
            let button = Button::new("Open").look(Look::Quiet).size(Size::Small);
            if button.show(ui).clicked() {
                cx.open(Route::SettingsAt(Section::Devices));
            }
        });
    });
    looking::folded(ui, "Advanced", |ui| matching(ui, library));
}

fn folders(ui: &mut Ui, cx: &Cx<'_>, library: &mut LibrarySettings) {
    setting_below(ui, "Library directory", "", |ui| {
        let mut first = library.folders.first().cloned().unwrap_or_default();
        if folder(ui, cx, &mut first, HINT, f32::INFINITY) {
            put(library, 0, first);
        }
    });
    let words = "add folder";
    let more = Row::new("Additional library directories").words(words);
    more.below(ui, |ui| {
        let mut changed = None;
        let id = ui.scope_id().with("is adding");
        let mut is_adding = ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let count = library.folders.len().max(1) + usize::from(is_adding);
        for index in 1..count {
            let known = library.folders.get(index).cloned();
            ui.push_id(index, |ui| {
                line(ui, |ui| {
                    let mut dir = known.clone().unwrap_or_default();
                    let width = ui.available_width() - 44.0;
                    if folder(ui, cx, &mut dir, HINT, width) {
                        changed = Some((index, dir));
                    }
                    let remove = Button::icon(Icon::X, "Remove this folder");
                    if remove.show(ui).clicked() {
                        changed = Some((index, PathBuf::new()));
                    }
                });
            });
        }
        if let Some((index, dir)) = changed {
            is_adding &= index < library.folders.len();
            put(library, index, dir);
        }
        let add = Button::icon(Icon::Plus, "Add directory").look(Look::Word);
        is_adding |= add.show(ui).clicked();
        ui.data_mut(|d| d.insert_temp(id, is_adding));
    });
    if library.folders.len() > 1 {
        let help = "For new anime. An anime that already has a folder keeps it.";
        setting_below(ui, "Downloads go to", help, |ui| {
            let folders = library.folders.iter().enumerate();
            let folders = folders.map(|(index, folder)| {
                let name = folder.display();
                let name = if index == 0 {
                    format!("{name} (the first folder)")
                } else {
                    name.to_string()
                };
                (folder.clone(), name)
            });
            let folders: Vec<_> = folders.collect();
            let mut chosen = crate::downloads::download_dir(library).unwrap_or_default();
            let width = ui.available_width();
            if dropdown_of(ui, "downloads", width, &mut chosen, &folders) {
                library.download_dir = chosen;
            }
        });
    }
}

/// Has this folder in place of the one there, or none if it's empty.
fn put(library: &mut LibrarySettings, index: usize, dir: PathBuf) {
    let old = (index < library.folders.len()).then(|| library.folders.remove(index));
    if dir.as_os_str().is_empty() {
        return;
    }
    if library.add_folder(dir)
        && let Some(new) = library.folders.pop()
    {
        if old.is_some_and(|old| old == library.download_dir) {
            library.download_dir.clone_from(&new);
        }
        library
            .folders
            .insert(index.min(library.folders.len()), new);
    }
}

fn matching(ui: &mut Ui, library: &mut LibrarySettings) {
    let threshold = &mut library.match_threshold;
    let name = format!("Matching threshold: {:.0}%", *threshold * 100.0);
    let help = "How similar a file name must be to an AniList title to match.";
    let row = Row::new(&name).help(help).id("matching threshold");
    row.below(ui, |ui| slider(ui, threshold, 0.3..=0.95, 0.05));
    let help = "Search all of AniList when a title isn't on your list";
    let outside = &mut library.match_outside_list;
    toggle(ui, "Match anime that aren't in my list", help, outside);
    let help = "One glob per line, for file and folder names, like *sample*.";
    setting_below(ui, "Ignore patterns", help, |ui| {
        lines(ui, &mut library.ignore_patterns);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn library(folders: &[&str]) -> LibrarySettings {
        LibrarySettings {
            folders: folders.iter().map(PathBuf::from).collect(),
            ..LibrarySettings::default()
        }
    }

    #[test]
    fn a_folder_is_put_in_place_of_another() {
        let mut settings = library(&["/none/a", "/none/b"]);
        settings.download_dir = "/none/a".into();
        put(&mut settings, 0, "/none/c".into());
        assert_eq!(settings.folders, library(&["/none/c", "/none/b"]).folders);
        assert_eq!(settings.download_dir, PathBuf::from("/none/c"));
        put(&mut settings, 1, PathBuf::new());
        put(&mut settings, 5, "/none/d".into());
        assert_eq!(settings.folders, library(&["/none/c", "/none/d"]).folders);
    }

    #[test]
    fn no_folder_is_there_twice() {
        let mut settings = library(&["/none/a", "/none/b"]);
        put(&mut settings, 1, "/none/a".into());
        assert_eq!(settings.folders, library(&["/none/a"]).folders);
    }
}
