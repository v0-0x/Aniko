//! Questions the window asks, whichever page they came from.

use egui::Context;

use super::cx::Cx;
use super::widgets::{Look, button, dialog, dialog_buttons, dialog_question};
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
    /// Has the torrent client delete a torrent, of this hash and name, with
    /// its files.
    DeleteTorrent(String, String),
    /// Forgets another device, of this id and name.
    RemoveDevice(String, String),
}

impl Question {
    /// What's asked, what it means, and the word to go on with.
    fn words(&self) -> (String, &str, &'static str) {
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
            Self::DeleteTorrent(_, name) => (
                "Remove this torrent and delete its downloaded files?".to_owned(),
                name,
                "Delete",
            ),
            Self::RemoveDevice(_, name) => (
                format!("Remove {name}?"),
                "What it may have is forgotten too. Parental controls it set here stay on. It's listed again once it's back on the network.",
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
            Self::DeleteTorrent(hash, _) => {
                let hash = hash.clone();
                cx.backend.attempt(move |b| {
                    let client = b.torrents.client(&b.settings())?;
                    Ok(client.remove(&hash, true)?)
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
            dialog_question(ui, text);
            dialog_buttons(ui, |ui| {
                if button(ui, Look::Filled, None, yes).clicked() {
                    self.go_on(cx);
                    is_done = true;
                }
                is_done |= button(ui, Look::Quiet, None, "Cancel").clicked();
            });
        });
        !is_done && !shown.should_close()
    }
}
