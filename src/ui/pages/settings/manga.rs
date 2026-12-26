//! How manga are read, and where they're saved.

use super::toggle;
use crate::settings::Settings;
use crate::ui::cx::Cx;

pub fn show(ui: &mut egui::Ui, _: &mut Cx<'_>, settings: &mut Settings) {
    toggle(
        ui,
        "Manga",
        "Its page and its place on Home.",
        &mut settings.manga.enabled,
    );
}
