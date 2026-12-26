//! Choosing which of the library's folders hold an anime.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{Rect, ScrollArea, vec2};

use super::cx::Cx;
use super::theme::Theme;
use super::widgets::{
    Look, button, check_box, line, list_row, loading, muted, name_and_facts, text_field,
};
use crate::anilist::Media;
use crate::folders::{self, Listed};
use crate::jobs::Fetch;
use crate::library::LocalFile;
use crate::util::format::count;

#[derive(Default)]
pub struct FolderPicker {
    is_started: bool,
    /// The likeliest first.
    folders: Fetch<Vec<Listed>>,
    filter: String,
    chosen: HashSet<PathBuf>,
    /// The files in those chosen.
    files: Fetch<Vec<LocalFile>>,
}

impl FolderPicker {
    /// Gives the files of what was chosen.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        cx: &Cx<'_>,
        media: &Arc<Media>,
    ) -> Option<Vec<LocalFile>> {
        if !self.is_started {
            self.is_started = true;
            let media = Arc::clone(media);
            self.folders
                .start(cx.backend.run(move |b| folders::likely(b, &media)));
        }
        self.folders.poll();
        if self.files.poll()
            && let Some(files) = self.files.get().filter(|f| !f.is_empty())
        {
            return Some(files.clone());
        }
        muted(ui, "Choose the folders this anime is in.");
        text_field(ui, &mut self.filter, "Filter folders", f32::INFINITY);
        ui.add_space(6.0);
        let Some(folders) = self.folders.get() else {
            match self.folders.error() {
                Some(e) => _ = muted(ui, e.to_string()),
                None => loading(ui),
            }
            return None;
        };
        let filter = self.filter.trim().to_lowercase();
        let is_shown = |f: &&Listed| f.folder.label.to_lowercase().contains(&filter);
        let shown: Vec<_> = folders.iter().filter(is_shown).collect();
        if shown.is_empty() {
            muted(ui, "No other folders to choose from.");
        }
        ui.spacing_mut().item_spacing.y = 0.0;
        ScrollArea::vertical()
            .max_height(360.0)
            .show_rows(ui, 58.0, shown.len(), |ui, seen| {
                for listed in &shown[seen] {
                    let dir = &listed.folder.dir;
                    let is_on = self.chosen.contains(dir);
                    if folder_line(ui, listed, is_on) && !self.chosen.remove(dir) {
                        self.chosen.insert(dir.clone());
                    }
                }
            });
        ui.add_space(12.0);
        if let Some(e) = self.files.error() {
            muted(ui, e.to_string());
        }
        let chosen = folders.iter().map(|listed| &listed.folder);
        let chosen = chosen.filter(|f| self.chosen.contains(&f.dir));
        let files: usize = chosen.map(|f| f.files.len() + f.new).sum();
        let is_ready = files > 0 && !self.files.is_loading();
        line(ui, |ui| {
            let label = format!("Go on with {}", count(files, "file"));
            let go_on = |ui: &mut egui::Ui| button(ui, Look::Filled, None, &label).clicked();
            if ui.add_enabled_ui(is_ready, go_on).inner {
                let dirs = self.chosen.clone();
                self.files.start(cx.backend.run(move |b| b.files_in(&dirs)));
            }
        });
        None
    }
}

/// Says whether it was clicked.
fn folder_line(ui: &mut egui::Ui, listed: &Listed, is_on: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let folder = &listed.folder;
    let is_usable = folder.is_usable();
    let (row, rect) = list_row(ui, 58.0, 0.0, |_| {});
    let square = Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(28.0, 28.0));
    let ticked = is_usable && check_box(ui, square, is_on, &folder.label);
    let facts = match folder.files.len() {
        _ if !is_usable => folder.problem.clone(),
        0 => format!("{}, not scanned yet", count(folder.new, "video")),
        n => format!("{} · {}", count(n, "file"), listed.matched_to()),
    };
    let text = rect.with_min_x(square.right() + 10.0);
    name_and_facts(ui, text, &folder.label, &facts, theme.muted);
    let row = row.on_hover_text(folder.dir.to_string_lossy());
    ticked || is_usable && row.clicked()
}
