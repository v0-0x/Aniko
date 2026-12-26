//! The files nothing was found for, by folder.

use std::collections::BTreeMap;
use std::path::PathBuf;

use egui::{CornerRadius, Sense, vec2};
use lucide_icons::Icon;

use super::file_rows::{Chosen, file_menu};
use crate::library::{Index, LocalFile};
use crate::ui::cx::{Action, Cx};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Look, Size, at_end, context_menu, empty, framed, menu_item, menu_line, paint_ending,
    paint_icon, paint_middle,
};
use crate::util::format::file_size;

/// How high what a folder is and one of its files are, each with a line below.
const HEAD: f32 = 77.0;
const ROW: f32 = 41.0;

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
            self.folders = index.unmatched_by_folder();
        }
        if self.folders.is_empty() {
            let text = "Every video file has an anime.";
            return empty(ui, Icon::Link2, "Everything is matched", text);
        }
        let folders = std::mem::take(&mut self.folders);
        for (dir, files) in &folders {
            ui.push_id(dir, |ui| {
                framed(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    self.folder(ui, cx, dir, files);
                });
            });
            ui.add_space(12.0);
        }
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
        let (label, these) = match chosen.len() {
            0 => ("Match all".to_owned(), files.to_vec()),
            n => (format!("Match {n} selected"), chosen),
        };
        let mut titles = files.iter().map(LocalFile::title);
        let title = titles.find(|t| !t.is_empty()).unwrap_or("Without a title");
        let mut matches = false;
        let mut ignores = false;
        let size = vec2(ui.available_width(), HEAD);
        let (rect, row) = ui.allocate_exact_size(size, Sense::click());
        let top = CornerRadius {
            nw: 11,
            ne: 11,
            ..CornerRadius::ZERO
        };
        ui.painter().rect_filled(rect, top, theme.ink(0.02));
        let bottom = rect.bottom() - 0.5;
        ui.painter().hline(rect.x_range(), bottom, theme.line());
        let end = at_end(ui, rect.shrink2(vec2(20.0, 0.0)), |ui| {
            let button = Button::new("Ignore").with(Icon::EyeOff).size(Size::Small);
            ignores = button.show(ui).clicked();
            let button = Button::new(&label).look(Look::Filled).size(Size::Small);
            matches = button.with(Icon::WandSparkles).show(ui).clicked();
        });
        let painter = ui.painter();
        let at = rect.left_top() + vec2(20.0, 30.0);
        let width = end - 12.0 - at.x;
        paint_middle(painter, at, title, theme::semibold(18.0), theme.text, width);
        let at = at + vec2(0.0, 22.0);
        let dir = dir.to_string_lossy();
        paint_middle(painter, at, &dir, theme::sans(12.0), theme.faint, width);
        context_menu(&row).show(|ui| {
            matches |= menu_item(ui, Icon::WandSparkles, &label);
            menu_line(ui);
            ignores |= menu_item(ui, Icon::EyeOff, "Ignore");
        });
        if matches {
            cx.actions.push(Action::MatchFiles(these));
        } else if ignores {
            self.chosen.forget(&these);
            cx.backend.ignore_files(these);
        }
        for (index, file) in files.iter().enumerate() {
            self.file(ui, cx, file, index + 1 == files.len());
        }
    }

    fn file(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, file: &LocalFile, is_last: bool) {
        let theme = Theme::of(ui.ctx());
        let height = if is_last { ROW - 1.0 } else { ROW };
        let Some((row, rest)) = self.chosen.row(ui, file, height, 20.0) else {
            return;
        };
        let painter = ui.painter();
        if !is_last {
            let across = ui.max_rect().x_range();
            painter.hline(across, row.rect.bottom() - 0.5, theme.line());
        }
        let small = theme::sans(12.0);
        let right = rest.right_center();
        let size = file_size(file.size);
        paint_ending(painter, right, &size, small, theme.faint);
        let parsed = &file.parsed;
        let season = (parsed.season > 0).then(|| format!("S{}", parsed.season));
        let episode = (parsed.episode >= 0).then(|| format!("Ep {}", parsed.episode));
        let mut end = right - vec2(96.0, 0.0);
        for (word, color) in [
            (Some(parsed.release_group.clone()), theme.accent_word()),
            (season, theme.muted),
            (episode, theme.muted),
        ] {
            if let Some(word) = word.filter(|word| !word.is_empty()) {
                let word = paint_ending(painter, end, &word, theme::medium(12.0), color);
                end.x = word.left() - 16.0;
            }
        }
        let center = rest.left_center() + vec2(24.0, 0.0);
        paint_icon(painter, center, Icon::FileVideo, 16.0, theme.faint);
        let at = center + vec2(24.0, 0.0);
        let (font, width) = (theme::sans(14.0), end.x - at.x);
        paint_middle(painter, at, &file.name(), font, theme.text, width);
        file_menu(&row, cx, file, Icon::WandSparkles);
    }
}
