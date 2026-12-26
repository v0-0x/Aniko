//! Where everything is kept, and what was watched.

use egui::Ui;
use lucide_icons::Icon;

use super::looking;
use super::rows::{code, setting};
use crate::backend::NoticeKind;
use crate::paths;
use crate::ui::cx::Cx;
use crate::ui::widgets::{Button, Hint, Look, Size};
use crate::util::process::open_folder;

#[derive(Default)]
pub struct DataSection {
    /// The history is cleared by one more click.
    asks_to_forget: bool,
}

impl DataSection {
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        looking::group(ui, "Data", "", |ui| {
            let dir = paths::data_dir();
            let help = "Database, cache and extension storage";
            setting(ui, "Data folder", help, |ui| {
                let open = Button::icon(Icon::FolderOpen, "Open it").size(Size::Small);
                if open.show(ui).clicked() {
                    let dir = dir.clone();
                    cx.backend.attempt(move |_| open_folder(&dir));
                }
                let dir = dir.to_string_lossy();
                code(ui, &dir).hint(dir);
            });
            self.history(ui, cx);
        });
    }

    fn history(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let help = "Clears what was watched here and where it stopped, for Continue watching and Stats. Your list stays as it is.";
        setting(ui, "Watch history", help, |ui| {
            let button = |ui: &mut Ui, look, symbol, label| {
                let button = Button::new(label).look(look).size(Size::Small);
                button.with(symbol).show(ui).clicked()
            };
            if !self.asks_to_forget {
                let label = "Clear history";
                self.asks_to_forget = button(ui, Look::Danger, Some(Icon::Trash2), label);
                return;
            }
            let is_sure = button(ui, Look::Danger, Some(Icon::Trash2), "Clear all of it");
            if button(ui, Look::Quiet, None, "Keep it") {
                self.asks_to_forget = false;
            }
            if is_sure {
                self.asks_to_forget = false;
                cx.backend.attempt(|b| {
                    b.history.clear()?;
                    b.changed();
                    b.notify(NoticeKind::Success, "Watch history cleared");
                    Ok(())
                });
            }
        });
    }
}
