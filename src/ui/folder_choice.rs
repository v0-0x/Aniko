//! Choosing a folder in the system's own window.

use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lucide_icons::Icon;

use super::cx::Cx;
use super::widgets::{Look, button};
use crate::jobs::Task;

/// A button that opens the system's window to choose a folder in, and what
/// was chosen there once it is.
pub fn choose_folder(ui: &mut egui::Ui, cx: &Cx<'_>, look: Look, label: &str) -> Option<PathBuf> {
    type Choosing = Arc<Mutex<Task<Option<PathBuf>>>>;
    let id = ui.scope_id().with(label);
    let choosing = ui.data(|d| d.get_temp::<Choosing>(id));
    let chosen = choosing.as_ref().and_then(|task| task.lock().ok()?.take());
    if chosen.is_some() {
        ui.data_mut(|d| d.remove::<Choosing>(id));
    }
    let show = |ui: &mut egui::Ui| button(ui, look, Some(Icon::FolderOpen), label).clicked();
    if ui.add_enabled_ui(choosing.is_none(), show).inner {
        let choose = |_: &_| rfd::FileDialog::new().pick_folder();
        let task: Choosing = Arc::new(Mutex::new(cx.backend.run(choose)));
        ui.data_mut(|d| d.insert_temp(id, task));
    }
    chosen.flatten()
}

/// The same for a folder of the library, which is then scanned.
pub fn choose_library(cx: &Cx<'_>) {
    cx.backend.run(|b| {
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let mut settings = (*b.settings()).clone();
            if !settings.library.folders.contains(&folder) {
                settings.library.folders.push(folder);
                b.save_settings(settings);
            }
        }
    });
}
