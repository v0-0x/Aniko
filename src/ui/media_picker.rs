//! Choosing an anime by its title, in a dialog.

use std::sync::Arc;

use egui::{ScrollArea, Sense, pos2, vec2};

use super::cards::format_name;
use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{dialog, muted, paint_line, paint_picture, text_field};
use crate::anilist::{Media, MediaPage, SearchParams};
use crate::jobs::Fetch;
use crate::util::format::count;

/// How long typing has to stop for the search to start.
const PAUSE: f64 = 0.35;

/// How many of the user's own anime come before those found.
const MOST_OWN: usize = 6;

pub struct MediaPicker {
    text: String,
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
            searched: None,
            wait_until: 0.0,
            own: Vec::new(),
            found: Fetch::default(),
        }
    }

    /// Shows it. Says once something was chosen, or it was closed.
    pub fn show(&mut self, ui: &egui::Context, cx: &mut Cx<'_>, title: &str) -> Option<Picked> {
        self.found.poll();
        let mut picked = None;
        let response = dialog(ui, "pick media", title, 480.0, |ui| {
            let field = text_field(ui, &mut self.text, "Search anime", f32::INFINITY);
            if self.searched.is_none() {
                field.request_focus();
            }
            self.search(ui, cx, field.changed());
            ui.add_space(8.0);
            ScrollArea::vertical()
                .max_height(400.0)
                .min_scrolled_height(400.0)
                .show(ui, |ui| {
                    ui.set_min_height(400.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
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
    fn results(&self, ui: &mut egui::Ui, cx: &mut Cx<'_>) -> Option<Arc<Media>> {
        let found = self.found.get().map_or(&[][..], |page| &page.media);
        let is_new = |media: &&Arc<Media>| !self.own.iter().any(|own| own.id == media.id);
        let mut picked = None;
        for media in self.own.iter().chain(found.iter().filter(is_new)) {
            if media_line(ui, cx, media) {
                picked = Some(Arc::clone(media));
            }
        }
        if let Some(e) = self.found.error() {
            muted(ui, e.to_string());
        } else if self.found.is_loading() {
            ui.add_space(8.0);
            ui.spinner();
        } else if self.found.get().is_some() && found.is_empty() && self.own.is_empty() {
            muted(ui, "Nothing found. Try another of its names.");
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

/// An anime to choose, with its cover. Says whether it was clicked.
fn media_line(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) -> bool {
    let size = vec2(ui.available_width(), 62.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if !ui.is_rect_visible(rect) {
        return false;
    }
    let theme = Theme::of(ui.ctx());
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let ground = theme.ink(0.08 * hover);
    ui.painter().rect_filled(rect, theme::RADIUS, ground);
    paint_media(ui, cx, media, rect.shrink(5.0));
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    response.clicked()
}

/// An anime's cover, title and what it is, in a rect some 52 points high.
pub fn paint_media(ui: &egui::Ui, cx: &mut Cx<'_>, media: &Media, rect: egui::Rect) {
    let theme = Theme::of(ui.ctx());
    let cover = rect.with_max_x(rect.left() + rect.height() / 1.5);
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
    let at = pos2(cover.right() + 12.0, rect.center().y - 19.0);
    let width = rect.right() - at.x;
    let title = cx.title(media);
    let painter = ui.painter();
    paint_line(painter, at, title, theme::medium(14.0), theme.text, width);

    let mut facts = vec![format_name(&media.format)];
    facts.extend(media.year().map(|year| year.to_string()));
    let episodes = media.length().filter(|_| !media.is_movie());
    facts.extend(episodes.map(|n| count(n as usize, "episode")));
    if cx.backend.anilist.list().find(media.id).is_some() {
        facts.push("On your list".to_owned());
    }
    let titles = [&media.title.english, &media.title.romaji];
    let other = titles
        .into_iter()
        .find(|t| !t.is_empty() && t.as_str() != title);
    facts.extend(other.cloned());
    facts.retain(|fact| !fact.is_empty());
    let at = at + vec2(0.0, 20.0);
    let (font, facts) = (theme::sans(12.5), facts.join(" · "));
    paint_line(painter, at, &facts, font, theme.muted, width);
}
