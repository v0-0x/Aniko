//! A manga's page: what it is, and its chapters.

use super::content;
use crate::anilist::MediaId;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::page_title;

pub struct MangaEntryPage {
    id: MediaId,
}

impl MangaEntryPage {
    pub fn new(id: MediaId) -> Self {
        Self { id }
    }
}

impl Page for MangaEntryPage {
    fn show(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>) {
        content(ui, |ui| page_title(ui, &self.id.to_string()));
    }
}
