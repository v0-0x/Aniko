//! Search: all of AniList, by title and a few filters.

use std::sync::Arc;

use egui::ComboBox;
use lucide_icons::Icon;

use super::content;
use crate::anilist::{Media, MediaPage, SearchParams};
use crate::jobs::Fetch;
use crate::ui::cards::{self, POSTER_WIDTH};
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::{Look, button, empty, grid, loading, text_field};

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
const STATUSES: [(&str, &str); 3] = [
    ("Airing", "RELEASING"),
    ("Finished", "FINISHED"),
    ("Not out yet", "NOT_YET_RELEASED"),
];

/// What's asked for.
#[derive(Default, Clone, PartialEq)]
struct Query {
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
    pub fn with_genre(genre: &str) -> Self {
        let mut page = Self::default();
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
        if self.search.poll()
            && let Some(page) = self.search.get()
        {
            if self.page == 1 {
                self.found.clear();
            }
            // Pages shift while they're read: none is shown twice.
            for media in &page.media {
                if self.found.iter().all(|m| m.id != media.id) {
                    self.found.push(Arc::clone(media));
                }
            }
            self.has_more = page.page_info.has_next_page;
        }
    }

    fn filters(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            let query = &mut self.query;
            filter(
                ui,
                "Any genre",
                &mut query.genre,
                GENRES.map(|g| (g, g.to_owned())),
            );
            filter(ui, "Any format", &mut query.format, FORMATS);
            filter(ui, "Any status", &mut query.status, STATUSES);
            let is_filtered =
                query.genre.is_some() || query.format.is_some() || query.status.is_some();
            if is_filtered && button(ui, Look::Word, Some(Icon::X), "Clear filters").clicked() {
                *query = Query {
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
            let field = text_field(ui, &mut self.query.text, "Search anime", f32::INFINITY);
            ui.style_mut().override_font_id = None;
            if !self.is_focused {
                self.is_focused = true;
                field.request_focus();
            }
            if field.changed() {
                self.wait_until = ui.input(|i| i.time) + PAUSE;
            }
            ui.add_space(6.0);
            self.filters(ui);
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
            grid(
                ui,
                found.len(),
                POSTER_WIDTH,
                cards::poster_height,
                |ui, i, rect| {
                    cards::found_poster(ui, cx, &found[i], rect);
                },
            );
            if self.has_more {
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
