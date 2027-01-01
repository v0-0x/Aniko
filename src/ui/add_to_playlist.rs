//! Asks which playlist episodes go to: one there is, or a new one.

use egui::{Context, CursorIcon, Role, Sense, WidgetInfo, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{
    Button, Look, dialog, dialog_note, paint_ending, paint_icon, paint_middle, scrolled_at,
    text_field,
};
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
            [item] => format!("Episode {}", item.episode),
            items => count(items.len(), "episode"),
        };
        let db = &cx.backend.db;
        let mut added: Option<Result<Playlist>> = None;
        let title = "Add to playlist";
        let shown = dialog(ui, "add to playlist", title, 372.0, |ui| {
            dialog_note(ui, &what);
            scrolled_at(320.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 4.0;
                for list in &self.lists {
                    if playlist_line(ui, list) {
                        added = Some(playlists::add(db, &list.id, self.items.clone()));
                    }
                }
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                const CREATE: f32 = 102.0;
                let width = ui.available_width() - CREATE - 8.0;
                let field = text_field(ui, &mut self.name, "New playlist", width);
                let has_focused = std::mem::replace(&mut self.has_focused, true);
                if !has_focused && self.lists.is_empty() {
                    field.request_focus();
                }
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                let has_name = !self.name.trim().is_empty();
                let create = Button::new("Create").look(Look::Filled);
                let create = create.with(Icon::ListPlus).wide(CREATE);
                let create = |ui: &mut egui::Ui| create.show(ui).clicked();
                let clicked = ui.add_enabled_ui(has_name, create).inner;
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

/// A playlist to choose, and how long it is. Says whether it was clicked.
fn playlist_line(ui: &mut egui::Ui, list: &Playlist) -> bool {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 44.0);
    let (rect, row) = ui.allocate_exact_size(size, Sense::click());
    row.widget_info(|| WidgetInfo::labeled(Role::Button, true, &list.name));
    let painter = ui.painter();
    if row.hovered() || row.has_focus() {
        painter.rect_filled(rect, 8.0, theme.ink(0.06));
    }
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let at = inner.left_center() + vec2(8.0, 0.0);
    paint_icon(painter, at, Icon::ListVideo, 16.0, theme.muted);
    let (at, font) = (inner.right_center(), theme::sans(12.0));
    let long = count(list.items.len(), "episode");
    let long = paint_ending(painter, at, &long, font, theme.faint);
    let at = inner.left_center() + vec2(28.0, 0.0);
    let (font, width) = (theme::medium(14.0), long.left() - 12.0 - at.x);
    paint_middle(painter, at, &list.name, font, theme.text, width);
    row.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
