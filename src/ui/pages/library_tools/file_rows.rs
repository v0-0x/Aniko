//! Files in rows, of which some can be chosen.

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{CursorIcon, Rect, Response, Sense, Ui, Vec2, pos2, vec2};
use lucide_icons::Icon;

use crate::library::LocalFile;
use crate::ui::cx::{Action, Cx};
use crate::ui::theme::Theme;
use crate::ui::widgets::{check_box, context_menu, menu_item, menu_line};

/// The files chosen for what's done next.
#[derive(Default)]
pub struct Chosen(HashSet<PathBuf>);

impl Chosen {
    /// Those of `files` that are chosen.
    pub fn of(&self, files: &[LocalFile]) -> Vec<LocalFile> {
        let is_chosen = |f: &&LocalFile| self.0.contains(&f.path);
        files.iter().filter(is_chosen).cloned().collect()
    }

    /// Something was done with these: they aren't chosen any more.
    pub fn forget(&mut self, files: &[LocalFile]) {
        for file in files {
            self.0.remove(&file.path);
        }
    }

    /// The row of a file that can be chosen, `margin` off its sides. Gives
    /// where the rest of it goes, if it can be seen.
    pub fn row(
        &mut self,
        ui: &mut Ui,
        file: &LocalFile,
        height: f32,
        margin: f32,
    ) -> Option<(Response, Rect)> {
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        if !ui.is_rect_visible(rect) {
            return None;
        }
        let row = ui.interact(rect, ui.scope_id().with(&file.path), Sense::click());
        if ui.rect_contains_pointer(rect) {
            let ground = Theme::of(ui.ctx()).ink(0.03);
            ui.painter().rect_filled(rect, 0.0, ground);
        }
        let center = pos2(rect.left() + margin + 8.0, rect.center().y);
        let square = Rect::from_center_size(center, Vec2::splat(28.0));
        let is_on = self.0.contains(&file.path);
        if (check_box(ui, square, is_on, &file.name()) || row.clicked())
            && !self.0.remove(&file.path)
        {
            self.0.insert(file.path.clone());
        }
        let mut rest = rect.shrink2(vec2(margin, 0.0));
        rest.min.x = center.x + 8.0;
        Some((row.on_hover_cursor(CursorIcon::PointingHand), rest))
    }
}

/// What a right click on a file's row offers.
pub fn file_menu(row: &Response, cx: &mut Cx<'_>, file: &LocalFile, matching: Icon) {
    context_menu(row).show(|ui| {
        if menu_item(ui, matching, "Match…") {
            cx.actions.push(Action::MatchFiles(vec![file.clone()]));
        }
        if file.media_id != 0 && menu_item(ui, Icon::Link2Off, "Unmatch") {
            cx.backend.unmatch_files(vec![file.clone()]);
        }
        menu_line(ui);
        if menu_item(ui, Icon::EyeOff, "Ignore") {
            cx.backend.ignore_files(vec![file.clone()]);
        }
    });
}
