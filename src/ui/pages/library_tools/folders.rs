//! The library's folders, and the anime each is matched to.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use egui::Popup;
use lucide_icons::Icon;

use super::file_rows::Chosen;
use crate::backend::NoticeKind;
use crate::jobs::Fetch;
use crate::library::LocalFile;
use crate::ui::cx::{Action, Cx, Route};
use crate::ui::folder_picker::Listed;
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    Look, button, empty, heading, icon_button, is_unseen, list_row, loading, menu_item, muted,
    name_and_facts, rows, text_field,
};
use crate::util::format::{count, file_size};
use crate::util::process;

const HEIGHT: f32 = 60.0;

#[derive(Default)]
pub struct Folders {
    /// Those to put right first.
    folders: Fetch<Vec<Listed>>,
    /// The state of things they were looked at in.
    revision: Option<u64>,
    filter: String,
    open: HashSet<PathBuf>,
    chosen: Chosen,
    /// The files of the folder that's to be matched.
    matching: Fetch<Vec<LocalFile>>,
}

impl Folders {
    fn update(&mut self, cx: &mut Cx<'_>) {
        self.folders.poll();
        let revision = cx.backend.revision();
        if self.revision != Some(revision) && !self.folders.is_loading() {
            self.revision = Some(revision);
            self.folders.start(cx.backend.run(|b| {
                let folders = b.folders()?.into_iter();
                let mut folders: Vec<_> = folders.map(|f| Listed::new(b, f)).collect();
                // Stable: within these, they stay in the order of their names.
                folders.sort_by_key(|listed| match listed.matches.len() {
                    0 => 0,
                    1 if listed.folder.unmatched() + listed.folder.new == 0 => 2,
                    _ => 1,
                });
                Ok(folders)
            }));
        }
        if self.matching.poll() {
            match (self.matching.get(), self.matching.error()) {
                (Some(files), _) if !files.is_empty() => {
                    cx.actions.push(Action::MatchFiles(files.clone()));
                }
                (Some(_), _) => {
                    let text = "There are no videos in that folder any more.";
                    cx.backend.notify(NoticeKind::Error, text);
                }
                (None, Some(e)) => cx.backend.notify(NoticeKind::Error, e.to_string()),
                (None, None) => {}
            }
            self.matching = Fetch::default();
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        // Taken out for as long as it's shown: its rows change the rest.
        let folders = std::mem::take(&mut self.folders);
        match (folders.get(), folders.error()) {
            (Some(listed), _) if listed.is_empty() => {
                let text = "Choose your library's folder under Settings › Library.";
                empty(ui, Icon::Folder, "No folders yet", text);
            }
            (Some(listed), _) => self.list(ui, cx, listed),
            (None, Some(e)) => {
                let title = "Couldn't look through your folders";
                empty(ui, Icon::FolderX, title, &e.to_string());
            }
            (None, None) => loading(ui),
        }
        self.folders = folders;
    }

    fn list(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, folders: &[Listed]) {
        muted(ui, "Scans never change what you match by hand.");
        text_field(ui, &mut self.filter, "Filter by folder or anime", 320.0);
        ui.add_space(12.0);
        let filter = self.filter.trim().to_lowercase();
        let is_shown = |listed: &&Listed| {
            let mut titles = listed.matches.iter().map(|(_, title, _)| title);
            listed.folder.label.to_lowercase().contains(&filter)
                || titles.any(|title| title.to_lowercase().contains(&filter))
        };
        let shown = folders.iter().filter(is_shown);
        let (usable, others): (Vec<_>, Vec<_>) = shown.partition(|l| l.folder.is_usable());
        if usable.is_empty() && others.is_empty() {
            muted(ui, "No folder has that in its name.");
        }
        rows(ui, |ui| {
            for listed in usable {
                self.folder(ui, cx, listed);
            }
        });
        if others.is_empty() {
            return;
        }
        ui.add_space(30.0);
        heading(ui, "Nothing to match yet", Some(others.len()));
        rows(ui, |ui| {
            for listed in others {
                without_videos(ui, cx, listed);
            }
        });
    }

    fn folder(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, listed: &Listed) {
        let folder = &listed.folder;
        let is_open = self.open.contains(&folder.dir);
        if !is_open && is_unseen(ui, HEIGHT) {
            return;
        }
        let theme = Theme::of(ui.ctx());
        let is_matched = !listed.matches.is_empty();
        let has_files = !folder.files.is_empty();
        let match_label = if is_matched {
            "Change match…"
        } else {
            "Match…"
        };
        let (toggle_icon, toggle_label) = match is_open {
            true => (Icon::ChevronUp, "Hide the files"),
            false => (Icon::ChevronDown, "Show the files"),
        };
        let mut wants = None;
        ui.push_id(&folder.dir, |ui| {
            let (row, rect) = list_row(ui, HEIGHT, 330.0, |ui| {
                if has_files && icon_button(ui, toggle_icon, toggle_label).clicked() {
                    wants = Some(Want::Toggle);
                }
                if icon_button(ui, Icon::FolderOpen, "Open folder").clicked() {
                    wants = Some(Want::Open);
                }
                if has_files && icon_button(ui, Icon::EyeOff, "Ignore folder").clicked() {
                    wants = Some(Want::Ignore);
                }
                if is_matched && icon_button(ui, Icon::Link2Off, "Unmatch folder").clicked() {
                    wants = Some(Want::Unmatch);
                }
                if button(ui, Look::Word, Some(Icon::Link2), match_label).clicked() {
                    wants = Some(Want::Match);
                }
            });
            let color = if is_matched {
                theme.muted
            } else {
                theme.accent
            };
            name_and_facts(ui, rect, &folder.label, &facts(listed), color);
            let row = row.on_hover_text(folder.dir.to_string_lossy());
            Popup::context_menu(&row).show(|ui| {
                if menu_item(ui, Icon::Link2, match_label) {
                    wants = Some(Want::Match);
                }
                if is_matched && menu_item(ui, Icon::Link2Off, "Unmatch folder") {
                    wants = Some(Want::Unmatch);
                }
                for (id, title, _) in &listed.matches {
                    if menu_item(ui, Icon::Info, &format!("Open {title}")) {
                        cx.open(Route::Anime(*id));
                    }
                }
                if has_files && menu_item(ui, toggle_icon, toggle_label) {
                    wants = Some(Want::Toggle);
                }
                if menu_item(ui, Icon::FolderOpen, "Open folder") {
                    wants = Some(Want::Open);
                }
                if has_files && menu_item(ui, Icon::EyeOff, "Ignore folder") {
                    wants = Some(Want::Ignore);
                }
            });
            if row.clicked() && has_files {
                wants = Some(Want::Toggle);
            }
            if is_open {
                self.chosen.buttons(ui, cx, &folder.files);
                for file in &folder.files {
                    self.chosen.row(ui, cx, file);
                }
                ui.add_space(12.0);
            }
        });
        match wants {
            Some(Want::Match) => {
                let dirs = HashSet::from([folder.dir.clone()]);
                self.matching
                    .start(cx.backend.run(move |b| b.files_in(&dirs)));
            }
            Some(Want::Unmatch) => cx.backend.unmatch_files(folder.files.clone()),
            Some(Want::Ignore) => cx.backend.ignore_files(folder.files.clone()),
            Some(Want::Open) => open(cx, &folder.dir),
            Some(Want::Toggle) if is_open => _ = self.open.remove(&folder.dir),
            Some(Want::Toggle) => _ = self.open.insert(folder.dir.clone()),
            None => {}
        }
    }
}

/// What was clicked on a folder's row, or in its menu.
enum Want {
    Match,
    Unmatch,
    Ignore,
    Open,
    Toggle,
}

fn facts(listed: &Listed) -> String {
    let folder = &listed.folder;
    if folder.files.is_empty() {
        return format!("{}, not scanned yet", count(folder.new, "video"));
    }
    let files = count(folder.files.len(), "file");
    let mut facts = vec![listed.matched_to(), files, file_size(folder.size())];
    let unmatched = folder.unmatched();
    if unmatched > 0 && !listed.matches.is_empty() {
        facts.push(format!("{unmatched} unmatched"));
    }
    if folder.new > 0 {
        facts.push(format!("{} new since the last scan", folder.new));
    }
    facts.join(" · ")
}

/// A folder there's nothing to match in, and why.
fn without_videos(ui: &mut egui::Ui, cx: &Cx<'_>, listed: &Listed) {
    if is_unseen(ui, HEIGHT) {
        return;
    }
    let folder = &listed.folder;
    ui.push_id(&folder.dir, |ui| {
        let (row, rect) = list_row(ui, HEIGHT, 50.0, |ui| {
            if icon_button(ui, Icon::FolderOpen, "Open folder").clicked() {
                open(cx, &folder.dir);
            }
        });
        let theme = Theme::of(ui.ctx());
        name_and_facts(ui, rect, &folder.label, &folder.problem, theme.muted);
        let row = row.on_hover_text(folder.dir.to_string_lossy());
        Popup::context_menu(&row).show(|ui| {
            if menu_item(ui, Icon::FolderOpen, "Open folder") {
                open(cx, &folder.dir);
            }
        });
    });
}

fn open(cx: &Cx<'_>, folder: &Path) {
    if let Err(e) = process::open_folder(folder) {
        cx.backend.notify(NoticeKind::Error, e.0);
    }
}
