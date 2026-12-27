//! The user's playlists, and one of them opened.

use std::sync::Arc;

use egui::{CursorIcon, Rect, Sense, Ui, Vec2, vec2};
use lucide_icons::Icon;

use super::content;
use crate::backend::NoticeKind;
use crate::player::Play;
use crate::playlists::{self, Item, Playlist};
use crate::ui::cx::{Action, Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, back_word, button, context_menu, dialog, dialog_buttons, dialog_question, empty,
    icon_button, lined_rows, list_row, menu_item, menu_line, page_title, paint_icon, paint_picture,
    text_field, title_and_facts, words,
};
use crate::util::Result;
use crate::util::format::count;

/// How wide the dialogs are.
const DIALOG: f32 = 370.0;

#[derive(Default)]
pub struct PlaylistsPage {
    /// Read when the page is opened, and when something changed.
    lists: Option<(u64, Vec<Playlist>)>,
}

impl Page for PlaylistsPage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let revision = cx.backend.revision();
        if self.lists.as_ref().is_none_or(|(of, _)| *of != revision) {
            self.lists = Some((revision, playlists::all(&cx.backend.db)));
        }
        let Some((_, lists)) = &self.lists else {
            return;
        };
        content(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            page_title(ui, "Playlists");
            ui.add_space(26.0);
            if lists.is_empty() {
                note(
                    ui,
                    "No playlists yet: add episodes from an episode's ⋯ menu.",
                );
                return;
            }
            lined_rows(ui, |ui| {
                for list in lists {
                    list_line(ui, cx, list);
                }
            });
        });
    }
}

fn note(ui: &mut Ui, text: impl Into<String>) {
    let color = Theme::of(ui.ctx()).muted;
    words(ui, text, theme::sans(14.0), color, 20.0);
}

fn list_line(ui: &mut Ui, cx: &mut Cx<'_>, list: &Playlist) {
    let mut plays = false;
    let (row, rect) = list_row(ui, 88.0, 40.0, |ui| {
        plays = !list.items.is_empty() && icon_button(ui, Icon::Play, "Play all").clicked();
    });
    let image = list.items.first().map_or("", |item| &item.image);
    let picture = picture(ui, cx, image, rect, vec2(44.0, 64.0));
    if image.is_empty() {
        let color = Theme::of(ui.ctx()).faint;
        paint_icon(ui.painter(), picture.center(), Icon::ListVideo, 16.0, color);
    }
    let size = count(list.items.len(), "episode");
    title_and_facts(ui, beside(rect, picture), &list.name, &size);

    let mut opens = row.clicked();
    context_menu(&row).show(|ui| {
        plays |= !list.items.is_empty() && menu_item(ui, Icon::Play, "Play all");
        opens |= menu_item(ui, Icon::ListVideo, "Open");
    });
    row.on_hover_cursor(CursorIcon::PointingHand);
    if plays {
        cx.play(Play::Listed(Arc::new(list.clone()), 0));
    } else if opens {
        cx.open(Route::Playlist(list.id.clone()));
    }
}

/// Paints a row's picture and says where it is.
fn picture(ui: &Ui, cx: &mut Cx<'_>, url: &str, row: Rect, size: Vec2) -> Rect {
    const CORNERS: f32 = 8.0;
    let theme = Theme::of(ui.ctx());
    let center = row.left_center() + vec2(size.x / 2.0, 0.0);
    let rect = Rect::from_center_size(center, size);
    ui.painter().rect_filled(rect, CORNERS, theme.raised);
    paint_picture(ui, cx.images, url, rect, CORNERS, 1.0);
    rect
}

/// The rest of a row after its picture.
fn beside(row: Rect, picture: Rect) -> Rect {
    row.with_min_x(picture.right() + 16.0)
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
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let revision = cx.backend.revision();
        if self.list.as_ref().is_none_or(|(of, _)| *of != revision) {
            let all = playlists::all(&cx.backend.db).into_iter();
            let list = all.into_iter().find(|list| list.id == self.id);
            self.list = Some((revision, list.map(Arc::new)));
        }
        let list = self.list.as_ref().and_then(|(_, list)| list.clone());
        content(ui, |ui| match list {
            Some(list) => self.show_list(ui, cx, &list),
            None => empty(ui, None, "That playlist isn't there any more", ""),
        });
    }
}

impl PlaylistPage {
    fn show_list(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, list: &Arc<Playlist>) {
        ui.spacing_mut().item_spacing.y = 0.0;
        if back_word(ui, "Playlists") {
            cx.open(Route::Playlists);
        }
        page_title(ui, &list.name);
        ui.add_space(-2.0);
        note(ui, count(list.items.len(), "episode"));
        ui.add_space(24.0);
        ui.horizontal(|ui| {
            if !list.items.is_empty()
                && button(ui, Look::Filled, Some(Icon::Play), "Play all").clicked()
            {
                cx.play(Play::Listed(Arc::clone(list), 0));
            }
            if button(ui, Look::Word, Some(Icon::Pencil), "Rename").clicked() {
                self.asks = Some(Ask::Name(list.name.clone()));
            }
            if button(ui, Look::Danger, Some(Icon::Trash2), "Delete").clicked() {
                self.asks = Some(Ask::Delete);
            }
        });
        ui.add_space(24.0);
        if list.items.is_empty() {
            note(ui, "Empty: add episodes from an episode's ⋯ menu.");
        } else {
            lined_rows(ui, |ui| {
                for (index, item) in list.items.iter().enumerate() {
                    if let Some(act) = item_row(ui, cx, item, index, list.items.len()) {
                        run(cx, list, index, act);
                    }
                }
            });
        }
        self.dialogs(ui, cx, list);
    }

    fn dialogs(&mut self, ui: &Ui, cx: &mut Cx<'_>, list: &Playlist) {
        let mut is_done = false;
        let db = &cx.backend.db;
        let shown = match &mut self.asks {
            None => return,
            Some(Ask::Name(name)) => dialog(ui.ctx(), "rename", "Rename playlist", DIALOG, |ui| {
                ui.horizontal(|ui| {
                    let width = ui.available_width() - 72.0;
                    let field = text_field(ui, name, "", width);
                    let entered =
                        field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if !field.has_focus() && !entered {
                        field.request_focus();
                    }
                    let is_named = !name.trim().is_empty();
                    let save = |ui: &mut Ui| button(ui, Look::Filled, None, "Save").clicked();
                    let clicked = ui.add_enabled_ui(is_named, save).inner;
                    if is_named && (clicked || entered) {
                        let renamed = playlists::rename(db, &list.id, name);
                        is_done = report(cx, renamed.map(|_| ()));
                    }
                });
            }),
            Some(Ask::Delete) => {
                let title = format!("Delete {}?", list.name);
                dialog(ui.ctx(), "delete playlist", &title, DIALOG, |ui| {
                    dialog_question(ui, "The episodes stay in your library.");
                    dialog_buttons(ui, |ui| {
                        if button(ui, Look::Danger, None, "Delete").clicked() {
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

fn item_row(ui: &mut Ui, cx: &mut Cx<'_>, item: &Item, index: usize, len: usize) -> Option<Act> {
    const FADED: f32 = 0.4;
    let mut act = None;
    let is_first = index == 0;
    let is_last = index + 1 == len;
    let up = Act::Move(index.saturating_sub(1));
    let down = Act::Move(index + 1);
    // Those that do nothing at the ends stay where they are.
    let options = [
        (true, Icon::X, "Remove", Act::Remove),
        (!is_last, Icon::ChevronDown, "Move down", down),
        (!is_first, Icon::ChevronUp, "Move up", up),
        (true, Icon::Play, "Play from here", Act::Play),
    ];
    let (row, rect) = list_row(ui, 72.0, 160.0, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for (is_enabled, symbol, label, option) in options {
            let before = ui.opacity();
            ui.multiply_opacity(if is_enabled { 1.0 } else { FADED });
            if icon_button(ui, symbol, label).clicked() && is_enabled {
                act = Some(option);
            }
            ui.set_opacity(before);
        }
    });
    let picture = picture(ui, cx, &item.image, rect, vec2(80.0, 48.0));
    let facts = format!("{}. Episode {}", index + 1, item.episode);
    title_and_facts(ui, beside(rect, picture), &item.title, &facts);
    if row.clicked() {
        act = Some(Act::Play);
    }
    let anime = ui.interact(picture, row.id.with("anime"), Sense::click());
    let anime = anime.on_hover_cursor(CursorIcon::PointingHand);
    if anime.clicked() {
        act = Some(Act::OpenAnime);
    }
    context_menu(&(row | anime)).show(|ui| {
        let mut item = |ui: &mut Ui, symbol, label, option| {
            if menu_item(ui, symbol, label) {
                act = Some(option);
            }
        };
        item(ui, Icon::Play, "Play from here", Act::Play);
        item(ui, Icon::Info, "Anime page", Act::OpenAnime);
        if !is_first {
            item(ui, Icon::ChevronUp, "Move up", up);
        }
        if !is_last {
            item(ui, Icon::ChevronDown, "Move down", down);
        }
        menu_line(ui);
        item(ui, Icon::X, "Remove", Act::Remove);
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
