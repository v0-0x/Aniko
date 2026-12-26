//! The files nothing was found for, by folder.

use std::collections::BTreeMap;
use std::path::PathBuf;

use egui::Popup;
use lucide_icons::Icon;

use super::file_rows::Chosen;
use crate::library::{Index, LocalFile, natural_order};
use crate::ui::cx::{Action, Cx};
use crate::ui::theme::Theme;
use crate::ui::widgets::{Look, button, empty, list_row, menu_item, name_and_facts, rows};
use crate::util::format::count;

#[derive(Default)]
pub struct Unmatched {
    chosen: Chosen,
    /// The files by folder, and how things were when they were put so.
    folders: BTreeMap<PathBuf, Vec<LocalFile>>,
    revision: Option<u64>,
}

impl Unmatched {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, index: &Index) {
        let revision = cx.backend.revision();
        if self.revision != Some(revision) {
            self.revision = Some(revision);
            self.folders.clear();
            for file in &index.unmatched {
                let files = self.folders.entry(file.dir()).or_default();
                files.push(file.clone());
            }
            for files in self.folders.values_mut() {
                files.sort_by(|a, b| natural_order(&a.name(), &b.name()));
            }
        }
        if self.folders.is_empty() {
            let text = "Every video in your library has an anime.";
            return empty(ui, Icon::Link2, "Everything is matched", text);
        }
        let folders = std::mem::take(&mut self.folders);
        rows(ui, |ui| {
            for (dir, files) in &folders {
                ui.push_id(dir, |ui| self.folder(ui, cx, dir, files));
                ui.add_space(20.0);
            }
        });
        self.folders = folders;
    }

    fn folder(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        dir: &std::path::Path,
        files: &[LocalFile],
    ) {
        let theme = Theme::of(ui.ctx());
        // What's done is done with those chosen, or else with all.
        let chosen = self.chosen.of(files);
        let has_chosen = !chosen.is_empty();
        let mut titles = files.iter().map(LocalFile::title);
        let title = titles.find(|t| !t.is_empty()).unwrap_or("Without a title");
        let mut matches = false;
        let mut ignores = false;
        let (row, rect) = list_row(ui, 60.0, 260.0, |ui| {
            if has_chosen {
                return;
            }
            ignores = button(ui, Look::Word, Some(Icon::EyeOff), "Ignore").clicked();
            matches = button(ui, Look::Word, Some(Icon::Link2), "Match all…").clicked();
        });
        let facts = format!("{} · {}", count(files.len(), "file"), dir.display());
        name_and_facts(ui, rect, title, &facts, theme.muted);
        Popup::context_menu(&row).show(|ui| {
            matches |= menu_item(ui, Icon::Link2, "Match all…");
            ignores |= menu_item(ui, Icon::EyeOff, "Ignore all");
        });
        if matches {
            cx.actions.push(Action::MatchFiles(files.to_vec()));
        }
        if ignores {
            cx.backend.ignore_files(files.to_vec());
        }
        self.chosen.buttons(ui, cx, files);
        for file in files {
            self.chosen.row(ui, cx, file);
        }
    }
}
