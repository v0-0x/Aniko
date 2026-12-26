//! Reading a chapter.

use super::content;
use crate::anilist::MediaId;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::page_title;

pub struct MangaReaderPage {
    id: MediaId,
    provider: String,
    chapter: String,
}

impl MangaReaderPage {
    pub fn new(id: MediaId, provider: &str, chapter: &str) -> Self {
        Self {
            id,
            provider: provider.to_owned(),
            chapter: chapter.to_owned(),
        }
    }
}

impl Page for MangaReaderPage {
    fn show(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>) {
        let title = format!("{} {} {}", self.id, self.provider, self.chapter);
        content(ui, |ui| page_title(ui, &title));
    }
}
