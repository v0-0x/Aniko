//! Choosing which of the library's folders hold an anime.

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{Align2, CursorIcon, Rect, Sense, Vec2, pos2, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{
    Button, Hint, Look, check_box, framed, framed_rows, icon_field, muted, paint_ending,
    paint_icon, paint_in_line, paint_waiting, scrolled_at,
};
use crate::anilist::Media;
use crate::folders::{self, Listed};
use crate::jobs::Fetch;
use crate::library::LocalFile;
use crate::util::format::count;

/// How high a folder is, with the line below it.
const ROW: f32 = 57.0;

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
        let width = ui.available_width();
        icon_field(ui, Icon::Search, &mut self.filter, "Filter folders…", width);
        ui.add_space(4.0);
        let Some(folders) = self.folders.get() else {
            if let Some(e) = self.folders.error() {
                muted(ui, e.to_string());
            } else {
                let (rect, _) = ui.allocate_exact_size(vec2(width, 160.0), Sense::hover());
                paint_waiting(ui, rect, 10);
            }
            return None;
        };
        let filter = self.filter.trim().to_lowercase();
        let is_shown = |f: &&Listed| f.folder.label.to_lowercase().contains(&filter);
        let shown: Vec<_> = folders.iter().filter(is_shown).collect();
        if shown.is_empty() {
            none(ui, self.filter.trim());
        } else {
            let height = ui.ctx().content_rect().height() * 0.5;
            scrolled_at(height).show(ui, |ui| {
                framed_rows(ui, ROW, shown.len(), |ui, index| {
                    let listed = shown[index];
                    let dir = &listed.folder.dir;
                    let is_on = self.chosen.contains(dir);
                    if folder_line(ui, listed, is_on) && !self.chosen.remove(dir) {
                        self.chosen.insert(dir.clone());
                    }
                });
            });
        }
        ui.add_space(4.0);
        if let Some(e) = self.files.error() {
            muted(ui, e.to_string());
        }
        let chosen = folders.iter().map(|listed| &listed.folder);
        let chosen = chosen.filter(|f| self.chosen.contains(&f.dir));
        let files: usize = chosen.map(|f| f.files.len() + f.new).sum();
        let label = format!("Continue with {}", count(files, "file"));
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        ui.allocate_ui_with_layout(vec2(width, 36.0), layout, |ui| {
            let go_on = Button::new(&label).look(Look::Filled).with(Icon::Link2);
            let go_on = go_on.loading(self.files.is_loading());
            let show = |ui: &mut egui::Ui| go_on.show(ui).clicked();
            if ui.add_enabled_ui(files > 0, show).inner {
                let dirs = self.chosen.clone();
                self.files.start(cx.backend.run(move |b| b.files_in(&dirs)));
            }
        });
        None
    }
}

/// In place of the folders, when none fits what's looked for.
fn none(ui: &mut egui::Ui, filter: &str) {
    let text = if filter.is_empty() {
        "No other folders in your library.".to_owned()
    } else {
        format!("No folder matches “{filter}”.")
    };
    framed(ui, |ui| {
        let size = vec2(ui.available_width(), 84.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let (at, color) = (rect.center(), Theme::of(ui.ctx()).muted);
        let font = theme::sans(14.0);
        ui.painter()
            .text(at, Align2::CENTER_CENTER, text, font, color);
    });
}

/// Says whether it was clicked.
fn folder_line(ui: &mut egui::Ui, listed: &Listed, is_on: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let folder = &listed.folder;
    let is_usable = folder.is_usable();
    let whole = ui.max_rect();
    let mut row = ui.interact(whole, ui.scope_id().with("row"), Sense::click());
    let mut rect = whole.shrink2(vec2(12.0, 0.0));
    let square = rect.left_center() + vec2(8.0, 0.0);
    let mark = square + vec2(28.0, 0.0);
    rect.min.x += 56.0;
    let painter = ui.painter();
    if is_usable {
        if row.hovered() {
            painter.rect_filled(whole, 0.0, theme.ink(0.03));
        }
        paint_icon(painter, mark, Icon::Folder, 16.0, theme.faint);
        row = row.on_hover_cursor(CursorIcon::PointingHand);
        if !folder.files.is_empty() && folder.new > 0 {
            let (text, font) = (format!("{} new", folder.new), theme::medium(12.0));
            let at = rect.right_center();
            rect.max.x = paint_ending(painter, at, &text, font, theme.info()).left() - 12.0;
        }
    } else {
        paint_icon(painter, mark, Icon::TriangleAlert, 16.0, theme.warning());
    }
    let (name, facts) = match folder.files.len() {
        _ if !is_usable => (theme.muted, theme.warning_link().gamma_multiply(0.8)),
        _ => (theme.text, theme.faint),
    };
    let at = pos2(rect.left(), rect.center().y - 18.0);
    let (label, font) = (&folder.label, theme::medium(14.0));
    paint_in_line(painter, at, 20.0, label, font, name, rect.width());
    let (at, font) = (at + vec2(0.0, 20.0), theme::sans(12.0));
    let what = what_is_in(listed, is_usable);
    paint_in_line(painter, at, 16.0, &what, font, facts, rect.width());
    let square = Rect::from_center_size(square, Vec2::splat(28.0));
    let ticked = is_usable && check_box(ui, square, is_on, label);
    let row = row.hint(folder.dir.to_string_lossy());
    ticked || is_usable && row.clicked()
}

/// How many files, and what they're matched to now.
fn what_is_in(listed: &Listed, is_usable: bool) -> String {
    let folder = &listed.folder;
    if !is_usable {
        return folder.problem.clone();
    }
    if folder.files.is_empty() {
        return format!("{} · not scanned yet", count(folder.new, "video"));
    }
    let titles: Vec<_> = listed.matches.iter().map(|(_, t, _)| t.as_str()).collect();
    let matched = match titles.as_slice() {
        [] => "unmatched".to_owned(),
        titles => titles.join(", "),
    };
    format!("{} · {matched}", count(folder.files.len(), "file"))
}
