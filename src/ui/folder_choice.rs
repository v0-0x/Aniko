//! Choosing a folder in the system's own window.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use egui::{CursorIcon, Role, Sense, Vec2, WidgetInfo};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::Theme;
use super::widgets::{Hint, focus_line, paint_icon};
use crate::jobs::Task;

/// A button that opens the system's window to choose a folder in, and what
/// was chosen there once it is.
pub fn browse(ui: &mut egui::Ui, cx: &Cx<'_>) -> Option<PathBuf> {
    type Choosing = Arc<Mutex<Task<Option<PathBuf>>>>;
    const LABEL: &str = "Browse";
    let id = ui.scope_id().with(LABEL);
    let choosing = ui.data(|d| d.get_temp::<Choosing>(id));
    let chosen = choosing.as_ref().and_then(|task| task.lock().ok()?.take());
    if chosen.is_some() {
        ui.data_mut(|d| d.remove::<Choosing>(id));
    }
    let theme = Theme::of(ui.ctx());
    let is_free = choosing.is_none();
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, is_free, LABEL));
    let is_lit = is_free && (response.hovered() || response.has_focus());
    let painter = ui.painter();
    if is_lit {
        painter.rect_filled(rect, 12.0, theme.ink(0.08));
    }
    let color = if is_lit { theme.text } else { theme.muted };
    paint_icon(painter, rect.center(), Icon::FolderOpen, 20.0, color);
    focus_line(painter, &response);
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if response.hint(LABEL).clicked() && is_free {
        let choose = |_: &_| rfd::FileDialog::new().pick_folder();
        let task: Choosing = Arc::new(Mutex::new(cx.backend.run(choose)));
        ui.data_mut(|d| d.insert_temp(id, task));
    }
    chosen.flatten()
}

/// Chooses a folder for the library, which is then scanned.
pub fn choose_library(cx: &Cx<'_>) {
    cx.backend.run(|b| {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let mut settings = (*b.settings()).clone();
            if settings.library.add_folder(folder) {
                b.save_settings(settings);
            }
        }
    });
}
