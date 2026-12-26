//! The manga on the list, and searching for more.

use super::content;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::page_title;

#[derive(Default)]
pub struct MangaPage;

impl Page for MangaPage {
    fn show(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>) {
        content(ui, |ui| page_title(ui, "Manga"));
    }
}
