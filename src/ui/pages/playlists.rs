//! The user's playlists, and one of them opened.

use std::sync::Arc;

use egui::{Popup, Rect, vec2};
use lucide_icons::Icon;

use super::content;
use crate::backend::NoticeKind;
use crate::player::Play;
use crate::playlists::{self, Item, Playlist};
use crate::ui::cx::{Action, Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, dialog, empty, icon_button, line, list_row, menu_item, muted, name_and_facts,
    page_title, page_title_with, paint_picture, rows, text_field,
};
use crate::util::Result;
use crate::util::format::count;

#[derive(Default)]
pub struct PlaylistsPage {
    /// Read when the page is opened, and when something changed.
    lists: Option<(u64, Vec<Playlist>)>,
}

impl Page for PlaylistsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let revision = cx.backend.revision();
        if self.lists.as_ref().is_none_or(|(of, _)| *of != revision) {
            self.lists = Some((revision, playlists::all(&cx.backend.db)));
        }
        let Some((_, lists)) = &self.lists else {
            return;
        };
        content(ui, |ui| {
            page_title(ui, "Playlists");
            if lists.is_empty() {
                let text = "Add episodes from an episode's right-click menu.";
                return empty(ui, Icon::ListVideo, "No playlists yet", text);
            }
            ui.add_space(14.0);
            rows(ui, |ui| {
                for list in lists {
                    list_line(ui, cx, list);
                }
            });
        });
    }
}

fn list_line(ui: &mut egui::Ui, cx: &mut Cx<'_>, list: &Playlist) {
    let mut plays = false;
    let (row, rect) = list_row(ui, 76.0, 130.0, |ui| {
        plays = !list.items.is_empty()
            && button(ui, Look::Word, Some(Icon::Play), "Play all").clicked();
    });
    let image = list.items.first().map_or("", |item| &item.image);
    let text = picture(ui, cx, image, rect);
    let theme = Theme::of(ui.ctx());
    let size = count(list.items.len(), "episode");
    name_and_facts(ui, text, &list.name, &size, theme.muted);

    let mut opens = row.clicked();
    Popup::context_menu(&row).show(|ui| {
        plays |= !list.items.is_empty() && menu_item(ui, Icon::Play, "Play all");
        opens |= menu_item(ui, Icon::ListVideo, "Open");
    });
    row.on_hover_cursor(egui::CursorIcon::PointingHand);
    if plays {
        cx.play(Play::Listed(Arc::new(list.clone()), 0));
    } else if opens {
        cx.open(Route::Playlist(list.id.clone()));
    }
}

/// Paints a row's picture; says where its text goes.
fn picture(ui: &egui::Ui, cx: &mut Cx<'_>, url: &str, row: Rect) -> Rect {
    let theme = Theme::of(ui.ctx());
    let left = row.left_center() + vec2(48.0, 0.0);
    let rect = Rect::from_center_size(left, vec2(96.0, 54.0));
    ui.painter().rect_filled(rect, theme::RADIUS, theme.surface);
    paint_picture(ui, cx.images, url, rect, theme::RADIUS, 1.0);
    row.with_min_x(rect.right() + 18.0)
}

pub struct PlaylistPage {
    id: String,
    list: Option<(u64, Option<Arc<Playlist>>)>,
    asks: Option<Ask>,
}

/// What's asked before doing it.
enum Ask {
    Name(String),
    Delete,
}

/// What to do with one of the episodes.
#[derive(Clone, Copy)]
enum Act {
    Play,
    Move(usize),
    Remove,
    OpenAnime,
}

impl PlaylistPage {
    pub fn new(id: &str) -> Self {
        Self {
            id: id.to_owned(),
            list: None,
            asks: None,
        }
    }
}

impl Page for PlaylistPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let revision = cx.backend.revision();
        if self.list.as_ref().is_none_or(|(of, _)| *of != revision) {
            let all = playlists::all(&cx.backend.db).into_iter();
            let list = all.into_iter().find(|list| list.id == self.id);
            self.list = Some((revision, list.map(Arc::new)));
        }
        let list = self.list.as_ref().and_then(|(_, list)| list.clone());
        content(ui, |ui| match list {
            Some(list) => self.show_list(ui, cx, &list),
            None => empty(
                ui,
                Icon::ListVideo,
                "That playlist isn't there any more",
                "",
            ),
        });
    }
}

impl PlaylistPage {
    fn show_list(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, list: &Arc<Playlist>) {
        page_title_with(ui, &list.name, |ui| {
            if icon_button(ui, Icon::Trash2, "Delete").clicked() {
                self.asks = Some(Ask::Delete);
            }
            if icon_button(ui, Icon::Pencil, "Rename").clicked() {
                self.asks = Some(Ask::Name(list.name.clone()));
            }
            ui.add_space(6.0);
            if !list.items.is_empty()
                && button(ui, Look::Filled, Some(Icon::Play), "Play all").clicked()
            {
                cx.play(Play::Listed(Arc::clone(list), 0));
            }
        });
        muted(ui, count(list.items.len(), "episode"));
        ui.add_space(14.0);
        if list.items.is_empty() {
            let text = "Add episodes from an episode's right-click menu.";
            empty(ui, Icon::ListVideo, "Nothing in it", text);
        }
        rows(ui, |ui| {
            for (index, item) in list.items.iter().enumerate() {
                if let Some(act) = item_row(ui, cx, item, index, list.items.len()) {
                    run(cx, list, index, act);
                }
            }
        });
        self.dialogs(ui, cx, list);
    }

    fn dialogs(&mut self, ui: &egui::Ui, cx: &mut Cx<'_>, list: &Playlist) {
        let mut is_done = false;
        let db = &cx.backend.db;
        let shown = match &mut self.asks {
            None => return,
            Some(Ask::Name(name)) => {
                dialog(ui.ctx(), "rename", "Rename the playlist", 380.0, |ui| {
                    let field = text_field(ui, name, "Name", f32::INFINITY);
                    let entered =
                        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if !field.has_focus() && !entered {
                        field.request_focus();
                    }
                    ui.add_space(12.0);
                    line(ui, |ui| {
                        let clicked = button(ui, Look::Filled, None, "Rename").clicked();
                        if clicked || entered {
                            let renamed = playlists::rename(db, &list.id, name);
                            is_done = report(cx, renamed.map(|_| ()));
                        }
                        is_done |= button(ui, Look::Word, None, "Cancel").clicked();
                    });
                })
            }
            Some(Ask::Delete) => {
                let title = format!("Delete {}?", list.name);
                dialog(ui.ctx(), "delete playlist", &title, 380.0, |ui| {
                    muted(ui, "The episodes stay in your library.");
                    ui.add_space(12.0);
                    line(ui, |ui| {
                        if button(ui, Look::Filled, None, "Delete").clicked() {
                            is_done = report(cx, playlists::delete(db, &list.id));
                            if is_done {
                                cx.actions.push(Action::Back);
                            }
                        }
                        is_done |= button(ui, Look::Word, None, "Cancel").clicked();
                    });
                })
            }
        };
        if is_done || shown.should_close() {
            self.asks = None;
        }
    }
}

fn item_row(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    item: &Item,
    index: usize,
    len: usize,
) -> Option<Act> {
    let mut act = None;
    let is_last = index + 1 == len;
    let options = [
        (true, Icon::X, "Remove", Act::Remove),
        (!is_last, Icon::ArrowDown, "Move down", Act::Move(index + 1)),
        (
            index > 0,
            Icon::ArrowUp,
            "Move up",
            Act::Move(index.saturating_sub(1)),
        ),
        (true, Icon::Play, "Play from here", Act::Play),
    ];
    let (row, rect) = list_row(ui, 76.0, 170.0, |ui| {
        for (is_enabled, symbol, label, option) in options {
            ui.push_id(index, |ui| {
                ui.add_enabled_ui(is_enabled, |ui| {
                    if icon_button(ui, symbol, label).clicked() {
                        act = Some(option);
                    }
                });
            });
        }
    });
    let text = picture(ui, cx, &item.image, rect);
    let theme = Theme::of(ui.ctx());
    let facts = format!("{}. Episode {}", index + 1, item.episode);
    name_and_facts(ui, text, &item.title, &facts, theme.muted);
    if row.clicked() {
        act = Some(Act::Play);
    }
    Popup::context_menu(&row).show(|ui| {
        for (is_enabled, symbol, label, option) in options.into_iter().rev() {
            if is_enabled && menu_item(ui, symbol, label) {
                act = Some(option);
            }
        }
        if menu_item(ui, Icon::Info, "The anime's page") {
            act = Some(Act::OpenAnime);
        }
    });
    act
}

fn run(cx: &mut Cx<'_>, list: &Arc<Playlist>, index: usize, act: Act) {
    let db = &cx.backend.db;
    let changed = match act {
        Act::Play => return cx.play(Play::Listed(Arc::clone(list), index)),
        Act::OpenAnime => return cx.open(Route::Anime(list.items[index].media_id)),
        Act::Move(to) => playlists::move_item(db, &list.id, index, to),
        Act::Remove => playlists::remove(db, &list.id, index),
    };
    report(cx, changed.map(|_| ()));
}

/// Shows the change, or why there's none. Says whether it's done.
fn report(cx: &Cx<'_>, changed: Result<()>) -> bool {
    let is_done = changed.is_ok();
    match changed {
        Ok(()) => cx.backend.changed(),
        Err(e) => cx.backend.notify(NoticeKind::Error, e.0),
    }
    is_done
}
