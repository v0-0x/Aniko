//! Choosing an anime by its title, in a dialog.

use std::sync::Arc;

use egui::{Align2, Rect, Sense, pos2, vec2};
use lucide_icons::Icon;

use super::cards::format_name;
use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{
    dialog, dialog_note, dialog_scrolled, failed, icon_field, paint_in_line, paint_picture,
    paint_spinner,
};
use crate::anilist::{Media, MediaPage, SearchParams};
use crate::jobs::Fetch;

/// How long typing has to stop for the search to start.
const PAUSE: f64 = 0.3;

/// How many of the user's own anime come before those found.
const MOST_OWN: usize = 6;

pub struct MediaPicker {
    text: String,
    /// More about what it's for.
    note: &'static str,
    /// What was searched for last, and until when to wait with the next.
    searched: Option<String>,
    wait_until: f64,
    /// Those of the user's list that fit what was searched for.
    own: Vec<Arc<Media>>,
    found: Fetch<MediaPage>,
}

pub enum Picked {
    Media(Arc<Media>),
    Nothing,
}

impl MediaPicker {
    /// Starts with what's found for `text`.
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            note: "",
            searched: None,
            wait_until: 0.0,
            own: Vec::new(),
            found: Fetch::default(),
        }
    }

    pub fn note(self, note: &'static str) -> Self {
        Self { note, ..self }
    }

    /// Shows it. Says once something was chosen, or it was closed.
    pub fn show(&mut self, ui: &egui::Context, cx: &mut Cx<'_>, title: &str) -> Option<Picked> {
        self.found.poll();
        let mut picked = None;
        let response = dialog(ui, "pick media", title, 632.0, |ui| {
            if !self.note.is_empty() {
                dialog_note(ui, self.note);
            }
            let width = ui.available_width();
            let field = icon_field(ui, Icon::Search, &mut self.text, "Search AniList…", width);
            if self.searched.is_none() {
                field.request_focus();
            }
            self.search(ui, cx, field.changed());
            ui.add_space(16.0 - ui.spacing().item_spacing.y);
            dialog_scrolled(ui, |ui| {
                ui.set_min_height(160.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                if let Some(media) = self.results(ui, cx) {
                    picked = Some(Picked::Media(media));
                }
            });
        });
        if response.should_close() && picked.is_none() {
            picked = Some(Picked::Nothing);
        }
        picked
    }

    /// The user's own that fit, then what AniList found.
    fn results(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) -> Option<Arc<Media>> {
        const NOTHING: f32 = 100.0;
        let found = self.found.get().map_or(&[][..], |page| &page.media);
        let is_new = |media: &&Arc<Media>| !self.own.iter().any(|own| own.id == media.id);
        let mut picked = None;
        let own = self.own.iter().map(|media| (media, true));
        let found = found.iter().filter(is_new).map(|media| (media, false));
        for (media, is_own) in own.chain(found) {
            if media_line(ui, cx, media, is_own) {
                picked = Some(Arc::clone(media));
            }
        }
        if let Some(e) = self.found.error() {
            let title = "Couldn't search AniList";
            if failed(ui, title, &e.to_string(), false) {
                self.searched = Some(String::new());
            }
            return picked;
        }
        let is_loading = self.found.is_loading();
        let nothing = self.own.is_empty() && self.found.get().is_none_or(|p| p.media.is_empty());
        if nothing && (is_loading || self.found.get().is_some()) {
            let height = if is_loading { 160.0 } else { NOTHING };
            let size = vec2(ui.available_width(), height);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let color = Theme::of(ui.ctx()).muted;
            if is_loading {
                let space = Rect::from_center_size(rect.center(), vec2(20.0, 20.0));
                paint_spinner(ui.painter(), space, color);
            } else {
                let font = theme::sans(14.0);
                let (at, text) = (rect.center(), "No results");
                ui.painter()
                    .text(at, Align2::CENTER_CENTER, text, font, color);
            }
        }
        picked
    }

    fn search(&mut self, ui: &egui::Ui, cx: &Cx<'_>, is_typing: bool) {
        let now = ui.input(|i| i.time);
        if is_typing {
            self.wait_until = now + PAUSE;
        }
        let text = self.text.trim();
        if text.is_empty() || self.searched.as_deref() == Some(text) {
            self.searched.get_or_insert_default();
            return;
        }
        if now < self.wait_until {
            let left = std::time::Duration::from_secs_f64(self.wait_until - now);
            return ui.ctx().request_repaint_after(left);
        }
        self.searched = Some(text.to_owned());
        self.own = of_the_list(cx, text);
        let params = SearchParams {
            search: Some(text.to_owned()),
            sort: vec!["SEARCH_MATCH".into()],
            page: 1,
            per_page: 20,
            ..SearchParams::default()
        };
        let search = cx.backend.run(move |b| b.anilist.search(&params));
        self.found.start(search);
    }
}

/// The user's own anime with `text` in one of their titles.
fn of_the_list(cx: &Cx<'_>, text: &str) -> Vec<Arc<Media>> {
    let text = text.to_lowercase();
    let is_match = |media: &&Arc<Media>| {
        let titles = media.all_titles();
        titles.iter().any(|t| t.to_lowercase().contains(&text))
    };
    let list = cx.backend.anilist.list();
    let own = list.entries().iter().map(|entry| &entry.media);
    own.filter(is_match).take(MOST_OWN).cloned().collect()
}

/// An anime to choose, with its cover, and whether it's of the user's list.
/// Says whether it was clicked.
fn media_line(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>, is_own: bool) -> bool {
    const PADDING: f32 = 8.0;
    let size = vec2(ui.available_width(), 64.0 + 2.0 * PADDING);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let theme = Theme::of(ui.ctx());
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.painter()
        .rect_filled(rect, 10.0, theme.ink(0.06 * hover));
    let mut inner = rect.shrink(PADDING);
    if is_own {
        let (at, text) = (inner.right_center(), "In your list");
        let font = theme::medium(12.0);
        let words = ui
            .painter()
            .text(at, Align2::RIGHT_CENTER, text, font, theme.muted);
        inner.max.x = words.left() - 16.0;
    }
    let mut facts = facts(media, "eps");
    let title = cx.title(media);
    let titles = [&media.title.english, &media.title.romaji];
    let mut others = titles.into_iter();
    let other = others.find(|t| !t.is_empty() && t.as_str() != title);
    facts.extend(other.cloned());
    paint_media(ui, cx, media, &facts, inner);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.clicked()
}

/// What an anime is: its kind, its year and how many episodes it has.
pub fn facts(media: &Media, episodes: &str) -> Vec<String> {
    let mut facts = vec![format_name(&media.format)];
    facts.extend(media.year().map(|year| year.to_string()));
    facts.extend(media.length().map(|n| format!("{n} {episodes}")));
    facts.retain(|fact| !fact.is_empty());
    facts
}

/// An anime's cover, title and what it is, in a rect as high as the cover.
pub fn paint_media(ui: &egui::Ui, cx: &mut Cx<'_>, media: &Media, facts: &[String], rect: Rect) {
    const RADIUS: u8 = 8;
    let theme = Theme::of(ui.ctx());
    let cover = rect.with_max_x(rect.left() + (rect.height() * 0.69).round());
    let painter = ui.painter();
    painter.rect_filled(cover, RADIUS, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, RADIUS, 1.0);
    let at = pos2(cover.right() + 16.0, rect.center().y - 22.0);
    let width = rect.right() - at.x;
    let (title, font) = (cx.title(media), theme::semibold(16.0));
    paint_in_line(painter, at, 24.0, title, font, theme.text, width);
    let at = at + vec2(0.0, 24.0);
    let (font, facts) = (theme::sans(14.0), facts.join(" · "));
    paint_in_line(painter, at, 20.0, &facts, font, theme.muted, width);
}
