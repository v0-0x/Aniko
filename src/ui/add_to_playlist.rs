//! Asks which playlist episodes go to: one there is, or a new one.

use egui::Context;
use lucide_icons::Icon;

use super::cx::Cx;
use super::widgets::{Look, button, dialog, line, menu_item, muted, text_field};
use crate::backend::{Backend, NoticeKind};
use crate::playlists::{self, Item, Playlist};
use crate::util::Result;
use crate::util::format::count;

pub struct AddToPlaylist {
    items: Vec<Item>,
    lists: Vec<Playlist>,
    name: String,
    /// The field got the keyboard when it opened.
    has_focused: bool,
}

impl AddToPlaylist {
    pub fn new(backend: &Backend, items: Vec<Item>) -> Self {
        Self {
            items,
            lists: playlists::all(&backend.db),
            name: String::new(),
            has_focused: false,
        }
    }

    /// Says whether it stays open.
    pub fn show(&mut self, ui: &Context, cx: &Cx<'_>) -> bool {
        let what = match self.items.as_slice() {
            [item] => format!("episode {}", item.episode),
            items => count(items.len(), "episode"),
        };
        let db = &cx.backend.db;
        let mut added: Option<Result<Playlist>> = None;
        let title = "Add to playlist";
        let shown = dialog(ui, "add to playlist", title, 380.0, |ui| {
            muted(ui, format!("For {what}."));
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for list in &self.lists {
                        let size = count(list.items.len(), "episode");
                        let label = format!("{} · {size}", list.name);
                        if menu_item(ui, Icon::ListVideo, &label) {
                            added = Some(playlists::add(db, &list.id, self.items.clone()));
                        }
                    }
                });
            ui.add_space(8.0);
            line(ui, |ui| {
                let field = text_field(ui, &mut self.name, "New playlist", 250.0);
                let has_focused = std::mem::replace(&mut self.has_focused, true);
                if !has_focused && self.lists.is_empty() {
                    field.request_focus();
                }
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let has_name = !self.name.trim().is_empty();
                let create = |ui: &mut egui::Ui| button(ui, Look::Filled, None, "Create");
                let clicked = ui.add_enabled_ui(has_name, create).inner.clicked();
                if clicked || entered && has_name {
                    added = Some(playlists::create(db, &self.name, self.items.clone()));
                }
            });
        });
        match &added {
            Some(Ok(list)) => {
                let text = format!("Added {what} to {}", list.name);
                cx.backend.notify(NoticeKind::Success, text);
            }
            Some(Err(e)) => cx.backend.notify(NoticeKind::Error, e.to_string()),
            None => {}
        }
        !shown.should_close() && !matches!(added, Some(Ok(_)))
    }
}
