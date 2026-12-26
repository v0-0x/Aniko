//! How manga are read, and where they're saved.

use egui::Ui;

use super::fields::folder;
use super::looking;
use super::rows::{setting, toggle};
use crate::settings::{ReadingDirection, ReadingMode, Settings};
use crate::ui::cx::Cx;
use crate::ui::widgets::dropdown_of;

pub fn show(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let manga = &mut settings.manga;
    looking::group(ui, "Manga", "", |ui| {
        toggle(ui, "Enable manga", "", &mut manga.enabled);
        let help = "Install manga providers from the marketplace";
        setting(ui, "Default provider", help, |ui| {
            let providers = cx.backend.extensions.manga_providers();
            let mut options = vec![(String::new(), "First installed")];
            options.extend(providers.iter().map(|p| (p.id().to_owned(), p.name())));
            let chosen = &mut manga.default_provider;
            dropdown_of(ui, "provider", 224.0, chosen, &options);
        });
        let help = "One folder per manga. Empty uses Manga in your home folder.";
        setting(ui, "Download folder", help, |ui| {
            folder(ui, cx, &mut manga.dir, "~/Manga", 288.0);
        });
        setting(ui, "Reading mode", "", |ui| {
            let modes = [
                (ReadingMode::Double, "Two pages"),
                (ReadingMode::Paged, "Single page"),
                (ReadingMode::LongStrip, "Long strip"),
            ];
            dropdown_of(ui, "mode", 176.0, &mut manga.reading_mode, &modes);
        });
        setting(ui, "Reading direction", "", |ui| {
            let directions = [
                (ReadingDirection::Rtl, "Right to left (manga)"),
                (ReadingDirection::Ltr, "Left to right"),
            ];
            dropdown_of(ui, "direction", 176.0, &mut manga.direction, &directions);
        });
    });
}
