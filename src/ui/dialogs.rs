//! Questions the window asks, whichever page they came from.

use egui::Context;

use super::cx::Cx;
use super::widgets::{Look, button, dialog, line, muted};
use crate::library::LocalFile;
use crate::torrents::auto;
use crate::util::format::count;

/// Something to answer over the page, one at a time.
pub trait Dialog {
    /// Says whether it stays open.
    fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool;
}

/// Whether to go on with something that's work to undo.
#[derive(Debug, Clone)]
pub enum Question {
    /// Takes files off the anime of this title.
    Unmatch(Vec<LocalFile>, String),
    /// Deletes a rule of the auto-downloader, of this title.
    DeleteRule(i64, String),
    /// Forgets another device, of this id and name.
    RemoveDevice(String, String),
}

impl Question {
    /// What's asked, what it means, and the word to go on with.
    fn words(&self) -> (String, &'static str, &'static str) {
        match self {
            Self::Unmatch(files, title) => (
                format!("Unmatch {} of {title}?", count(files.len(), "file")),
                "They stay on your disk, and are under Library tools › Unmatched.",
                "Unmatch",
            ),
            Self::DeleteRule(_, title) => (
                format!("Delete the rule for {title}?"),
                "What it downloaded stays.",
                "Delete",
            ),
            Self::RemoveDevice(_, name) => (
                format!("Remove {name}?"),
                "What it may have is forgotten too. It's listed again once it's back on the network.",
                "Remove",
            ),
        }
    }

    fn go_on(&self, cx: &Cx<'_>) {
        match self {
            Self::Unmatch(files, _) => cx.backend.unmatch_files(files.clone()),
            Self::DeleteRule(id, _) => {
                let id = *id;
                cx.backend.attempt(move |b| {
                    auto::delete_rule(&b.db, id)?;
                    b.changed();
                    Ok(())
                });
            }
            Self::RemoveDevice(id, _) => {
                let id = id.clone();
                cx.backend.run(move |b| b.sharing.forget(b, &id));
            }
        }
    }
}

impl Dialog for Question {
    fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        let (title, text, yes) = self.words();
        let mut is_done = false;
        let shown = dialog(ui, "question", &title, 440.0, |ui| {
            muted(ui, text);
            ui.add_space(10.0);
            line(ui, |ui| {
                if button(ui, Look::Filled, None, yes).clicked() {
                    self.go_on(cx);
                    is_done = true;
                }
                is_done |= button(ui, Look::Word, None, "Cancel").clicked();
            });
        });
        !is_done && !shown.should_close()
    }
}
