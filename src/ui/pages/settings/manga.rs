//! How manga are read, and where they're saved.

use super::{folder, setting, toggle};
use crate::settings::{ReadingDirection, ReadingMode, Settings};
use crate::ui::cx::Cx;
use crate::ui::widgets::{choices, dropdown, muted};

pub fn show(ui: &mut egui::Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let manga = &mut settings.manga;
    let help = "Its page and its place on Home.";
    toggle(ui, "Manga", help, &mut manga.enabled);
    if !manga.enabled {
        return;
    }
    let help = "A chapter that comes in strips is always one long strip.";
    setting(ui, "Reading mode", help, |ui| {
        let modes = [
            (ReadingMode::Double, "Two pages"),
            (ReadingMode::Paged, "Single page"),
            (ReadingMode::LongStrip, "Long strip"),
        ];
        choices(ui, &mut manga.reading_mode, &modes);
    });
    let help = "Which way pages are turned.";
    setting(ui, "Reading direction", help, |ui| {
        let directions = [
            (ReadingDirection::Rtl, "Right to left"),
            (ReadingDirection::Ltr, "Left to right"),
        ];
        choices(ui, &mut manga.direction, &directions);
    });
    let help = "Where chapters come from, unless another is chosen for a manga.";
    setting(ui, "Provider", help, |ui| {
        let providers = cx.backend.extensions.manga_providers();
        if providers.is_empty() {
            muted(ui, "Install one on the Extensions page.");
            return;
        }
        let mut options = vec![(String::new(), "The first")];
        options.extend(providers.iter().map(|p| (p.id().to_owned(), p.name())));
        dropdown(ui, "manga-provider", &mut manga.default_provider, &options);
    });
    let help = "Downloaded chapters go here, as .cbz files other readers open too.";
    setting(ui, "Folder", help, |ui| {
        folder(ui, cx, &mut manga.dir, "~/Manga");
    });
}
