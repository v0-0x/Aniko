//! The files the user left out of the library.

use egui::{Sense, vec2};
use lucide_icons::Icon;

use crate::library::LocalFile;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Hint, Look, Size, at_end, context_menu, empty, framed_rows, menu_item, paint_icon,
    paint_middle,
};

pub fn show(ui: &mut egui::Ui, cx: &Cx<'_>, files: &[LocalFile]) {
    if files.is_empty() {
        let text = "Ignored files aren’t matched or shown.";
        return empty(ui, Icon::EyeOff, "No ignored files", text);
    }
    let button = Button::new("Restore all").with(Icon::Undo2);
    if button.size(Size::Small).show(ui).clicked() {
        cx.backend.restore_files(files.to_vec());
    }
    ui.add_space(8.0);
    let theme = Theme::of(ui.ctx());
    framed_rows(ui, 49.0, files.len(), |ui, index| {
        let file = &files[index];
        let rect = ui.max_rect();
        let row = ui.interact(rect, ui.scope_id().with("row"), Sense::click());
        let mut restores = false;
        let end = at_end(ui, rect.shrink2(vec2(16.0, 0.0)), |ui| {
            let button = Button::new("Restore").look(Look::Quiet).size(Size::Tiny);
            restores = button.show(ui).clicked();
        });
        let center = rect.left_center() + vec2(24.0, 0.0);
        let painter = ui.painter();
        paint_icon(painter, center, Icon::FileVideo, 16.0, theme.faint);
        let at = center + vec2(24.0, 0.0);
        let (font, width) = (theme::sans(14.0), end - 16.0 - at.x);
        paint_middle(painter, at, &file.name(), font, theme.text, width);
        let row = row.hint(file.path.to_string_lossy());
        context_menu(&row).show(|ui| {
            restores |= menu_item(ui, Icon::Undo2, "Restore");
        });
        if restores {
            cx.backend.restore_files(vec![file.clone()]);
        }
    });
}
