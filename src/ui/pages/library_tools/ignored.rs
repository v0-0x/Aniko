//! The files the user left out of the library.

use egui::Popup;
use lucide_icons::Icon;

use crate::library::LocalFile;
use crate::ui::cx::Cx;
use crate::ui::theme::Theme;
use crate::ui::widgets::{Look, button, empty, list_row, menu_item, name_and_facts, seen_rows};

pub fn show(ui: &mut egui::Ui, cx: &Cx<'_>, files: &[LocalFile]) {
    if files.is_empty() {
        let text = "Files you ignore aren't matched or shown. They stay on the disk.";
        return empty(ui, Icon::EyeOff, "No ignored files", text);
    }
    if button(ui, Look::Word, Some(Icon::Undo2), "Restore all").clicked() {
        cx.backend.restore_files(files.to_vec());
    }
    ui.add_space(8.0);
    let theme = Theme::of(ui.ctx());
    seen_rows(ui, 56.0, files.len(), |ui, index| {
        let file = &files[index];
        let mut restores = false;
        let (row, rect) = list_row(ui, 56.0, 110.0, |ui| {
            restores = button(ui, Look::Word, Some(Icon::Undo2), "Restore").clicked();
        });
        let dir = file.dir();
        name_and_facts(ui, rect, &file.name(), &dir.to_string_lossy(), theme.muted);
        Popup::context_menu(&row).show(|ui| {
            restores |= menu_item(ui, Icon::Undo2, "Restore");
        });
        if restores {
            cx.backend.restore_files(vec![file.clone()]);
        }
    });
}
