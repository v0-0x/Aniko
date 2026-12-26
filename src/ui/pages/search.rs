//! Search: all of AniList, by title and a few filters.

use std::sync::Arc;

use egui::ComboBox;
use lucide_icons::Icon;

use super::content;
use crate::anilist::{Media, MediaKind, MediaPage, SearchParams};
use crate::jobs::Fetch;
use crate::ui::cards;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::{Look, button, choices, empty, grid, line, loading, muted, text_field};

/// How long typing has to stop for the search to start.
const PAUSE: f64 = 0.35;

const GENRES: [&str; 18] = [
    "Action",
    "Adventure",
    "Comedy",
    "Drama",
    "Ecchi",
    "Fantasy",
    "Horror",
    "Mahou Shoujo",
    "Mecha",
    "Music",
    "Mystery",
    "Psychological",
    "Romance",
    "Sci-Fi",
    "Slice of Life",
    "Sports",
    "Supernatural",
    "Thriller",
];
const FORMATS: [(&str, &str); 6] = [
    ("TV", "TV"),
    ("TV short", "TV_SHORT"),
    ("Movie", "MOVIE"),
    ("OVA", "OVA"),
    ("ONA", "ONA"),
    ("Special", "SPECIAL"),
];
const MANGA_FORMATS: [(&str, &str); 3] = [
    ("Manga", "MANGA"),
    ("Light novel", "NOVEL"),
    ("One shot", "ONE_SHOT"),
];
const STATUSES: [(&str, &str); 3] = [
    ("Airing", "RELEASING"),
    ("Finished", "FINISHED"),
    ("Not out yet", "NOT_YET_RELEASED"),
];
const MANGA_STATUSES: [(&str, &str); 4] = [
    ("Releasing", "RELEASING"),
    ("Finished", "FINISHED"),
    ("On hiatus", "HIATUS"),
    ("Not out yet", "NOT_YET_RELEASED"),
];

/// What's asked for.
#[derive(Default, Clone, PartialEq)]
struct Query {
    kind: MediaKind,
    text: String,
    genre: Option<String>,
    format: Option<&'static str>,
    status: Option<&'static str>,
}

impl Query {
    fn params(&self, hide_adult: bool, page: u32) -> SearchParams {
        let text = self.text.trim();
        let best = if text.is_empty() {
            "TRENDING_DESC"
        } else {
            "SEARCH_MATCH"
        };
        SearchParams {
            kind: self.kind,
            search: (!text.is_empty()).then(|| text.to_owned()),
            genres: self.genre.clone().into_iter().collect(),
            format: self.format,
            status: self.status,
            sort: vec![best],
            is_adult: hide_adult.then_some(false),
            page,
            per_page: 40,
            ..SearchParams::default()
        }
    }
}

#[derive(Default)]
pub struct SearchPage {
    query: Query,
    /// What was searched for last, and until when to wait with the next.
    searched: Option<Query>,
    wait_until: f64,
    page: u32,
    found: Vec<Arc<Media>>,
    has_more: bool,
    search: Fetch<MediaPage>,
    is_focused: bool,
}

impl SearchPage {
    pub fn for_manga() -> Self {
        let mut page = Self::default();
        page.query.kind = MediaKind::Manga;
        page
    }

    pub fn with_genre(kind: MediaKind, genre: &str) -> Self {
        let mut page = Self::default();
        page.query.kind = kind;
        page.query.genre = Some(genre.to_owned());
        page
    }

    fn start(&mut self, cx: &Cx<'_>, page: u32) {
        self.page = page;
        let params = self.query.params(cx.settings.ui.hide_adult, page);
        self.search
            .start(cx.backend.run(move |b| b.anilist.search(&params)));
    }

    fn update(&mut self, ui: &egui::Ui, cx: &Cx<'_>) {
        if self.searched.as_ref() != Some(&self.query) {
            let now = ui.input(|i| i.time);
            if now >= self.wait_until {
                self.searched = Some(self.query.clone());
                self.start(cx, 1);
            } else {
                let left = std::time::Duration::from_secs_f64(self.wait_until - now);
                ui.ctx().request_repaint_after(left);
            }
        }
        if !self.search.poll() {
            return;
        }
        if self.page == 1 {
            self.found.clear();
            self.has_more = false;
        }
        if let Some(page) = self.search.get().filter(|_| self.search.error().is_none()) {
            // Pages shift while they're read: none is shown twice.
            for media in &page.media {
                if self.found.iter().all(|m| m.id != media.id) {
                    self.found.push(Arc::clone(media));
                }
            }
            self.has_more = page.page_info.has_next_page;
        }
    }

    fn filters(&mut self, ui: &mut egui::Ui, has_manga: bool) {
        line(ui, |ui| {
            let query = &mut self.query;
            let kinds = [(MediaKind::Anime, "Anime"), (MediaKind::Manga, "Manga")];
            if has_manga && choices(ui, &mut query.kind, &kinds) {
                // The other has other ones.
                (query.format, query.status) = (None, None);
            }
            filter(
                ui,
                "Any genre",
                &mut query.genre,
                GENRES.map(|g| (g, g.to_owned())),
            );
            let (formats, statuses) = match query.kind {
                MediaKind::Anime => (&FORMATS[..], &STATUSES[..]),
                MediaKind::Manga => (&MANGA_FORMATS[..], &MANGA_STATUSES[..]),
            };
            let (formats, statuses) = (formats.iter().copied(), statuses.iter().copied());
            filter(ui, "Any format", &mut query.format, formats);
            filter(ui, "Any status", &mut query.status, statuses);
            let is_filtered =
                query.genre.is_some() || query.format.is_some() || query.status.is_some();
            if is_filtered && button(ui, Look::Word, Some(Icon::X), "Clear filters").clicked() {
                *query = Query {
                    kind: query.kind,
                    text: std::mem::take(&mut query.text),
                    ..Query::default()
                };
            }
        });
    }
}

impl Page for SearchPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        content(ui, |ui| {
            ui.style_mut().override_font_id = Some(egui::FontId::proportional(24.0));
            let hint = match self.query.kind {
                MediaKind::Anime => "Search anime",
                MediaKind::Manga => "Search manga",
            };
            let field = text_field(ui, &mut self.query.text, hint, f32::INFINITY);
            ui.style_mut().override_font_id = None;
            if !self.is_focused {
                self.is_focused = true;
                field.request_focus();
            }
            if field.changed() {
                self.wait_until = ui.input(|i| i.time) + PAUSE;
            }
            ui.add_space(6.0);
            self.filters(ui, cx.settings.manga.enabled);
            self.update(ui, cx);
            ui.add_space(14.0);

            if self.found.is_empty() {
                if self.search.is_loading() || self.searched.as_ref() != Some(&self.query) {
                    loading(ui);
                } else if let Some(error) = self.search.error() {
                    empty(
                        ui,
                        Icon::CloudOff,
                        "Couldn't reach AniList",
                        &error.to_string(),
                    );
                } else {
                    empty(
                        ui,
                        Icon::SearchX,
                        "Nothing found",
                        "Try fewer words or filters.",
                    );
                }
                return;
            }
            let found = &self.found;
            let width = cards::poster_width(&cx.settings.ui);
            grid(
                ui,
                found.len(),
                width,
                cards::poster_height,
                |ui, i, rect| {
                    cards::found_poster(ui, cx, &found[i], rect);
                },
            );
            if self.has_more
                && let Some(error) = self.search.error()
            {
                // Not by itself: it could fail all the time.
                muted(ui, format!("The rest couldn't be loaded: {error}"));
                if button(ui, Look::Word, Some(Icon::RotateCcw), "Try again").clicked() {
                    self.start(cx, self.page);
                }
            } else if self.has_more {
                // More comes once the end is near.
                let end = ui.cursor().top();
                if end < ui.clip_rect().bottom() + 600.0 && !self.search.is_loading() {
                    self.start(cx, self.page + 1);
                }
                loading(ui);
            }
        });
    }
}

/// A menu to choose one of `options`, or any.
fn filter<T: PartialEq + Clone>(
    ui: &mut egui::Ui,
    any: &str,
    chosen: &mut Option<T>,
    options: impl IntoIterator<Item = (&'static str, T)> + Clone,
) {
    let is_chosen = |(_, value): &(&str, T)| Some(value) == chosen.as_ref();
    let name = options
        .clone()
        .into_iter()
        .find(is_chosen)
        .map_or(any, |(name, _)| name);
    ComboBox::from_id_salt(any)
        .selected_text(name)
        .height(420.0)
        .show_ui(ui, |ui| {
            ui.selectable_value(chosen, None, any);
            for (name, value) in options {
                ui.selectable_value(chosen, Some(value), name);
            }
        });
}
