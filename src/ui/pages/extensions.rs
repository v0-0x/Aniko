//! Extensions there are, and the marketplace.

use super::content;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::page_title;

#[derive(Default)]
pub struct ExtensionsPage;

impl Page for ExtensionsPage {
    fn show(&mut self, ui: &mut egui::Ui, _: &mut Cx<'_>) {
        content(ui, |ui| page_title(ui, "Extensions"));
    }
}
