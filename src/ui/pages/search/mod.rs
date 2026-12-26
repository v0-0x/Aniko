//! Search: all of AniList, by title and a few filters.

mod filters;

use std::sync::Arc;

use chrono::Datelike;
use lucide_icons::Icon;

pub use self::filters::GENRES;
use self::filters::{Filters, one_of};
use super::content;
use crate::anilist::{Media, MediaKind, MediaPage};
use crate::jobs::Fetch;
use crate::searches::{Kept, Query};
use crate::ui::cards;
use crate::ui::cx::{Cx, Page};
use crate::ui::widgets::{
    Look, button, choices, empty, grid, icon_button, line, loading, muted, text_field,
};
use crate::util::unix_now;

/// How long typing has to stop for the search to start.
const PAUSE: f64 = 0.35;
/// How long a search has to stay to be kept.
const STAY: f64 = 2.5;

const FIRST_YEAR: i32 = 1960;
const SEASONS: [(&str, &str); 4] = [
    ("Winter", "WINTER"),
    ("Spring", "SPRING"),
    ("Summer", "SUMMER"),
    ("Fall", "FALL"),
];
const SORTS: [(&str, &str); 6] = [
    ("Popularity", "POPULARITY_DESC"),
    ("Score", "SCORE_DESC"),
    ("Trending", "TRENDING_DESC"),
    ("Newest", "START_DATE_DESC"),
    ("Favourites", "FAVOURITES_DESC"),
    ("Title", "TITLE_ROMAJI"),
];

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
    filters: Filters,
    shows_filters: bool,
    kept: Option<Kept>,
    /// When what's searched for now is one of the last searches.
    keep_at: Option<f64>,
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
        page.query.genres.step(genre);
        page
    }

    /// A search as it's kept.
    pub fn at(address: &str) -> Self {
        Self {
            query: Query::from_address(address),
            ..Self::default()
        }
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
                self.keep_at = self.query.is_searching().then_some(now + STAY);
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

    /// Keeps this search with the last ones, once it stayed a while.
    fn keep(&mut self, ui: &egui::Ui, cx: &Cx<'_>) {
        let now = ui.input(|i| i.time);
        match self.keep_at {
            Some(at) if now >= at => {
                self.keep_at = None;
                if let (Some(kept), Some(query)) = (&mut self.kept, &self.searched) {
                    kept.add_recent(query, unix_now());
                    store(cx, kept);
                }
            }
            Some(at) => {
                let left = std::time::Duration::from_secs_f64(at - now);
                ui.ctx().request_repaint_after(left);
            }
            None => {}
        }
    }

    fn go(&mut self, address: &str) {
        self.query = Query::from_address(address);
        self.filters.reset(&self.query);
        self.shows_filters = false;
    }

    /// What's there to choose without opening the filters.
    fn first_filters(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        line(ui, |ui| {
            let query = &mut self.query;
            let kinds = [(MediaKind::Anime, "Anime"), (MediaKind::Manga, "Manga")];
            if cx.settings.manga.enabled && choices(ui, &mut query.kind, &kinds) {
                filters::keep_formats(query);
            }
            let named = |options: &[(&str, &str)]| -> Vec<(String, String)> {
                let options = options.iter();
                options
                    .map(|(n, v)| (String::from(*n), String::from(*v)))
                    .collect()
            };
            one_of(ui, "Any season", &mut query.season, named(&SEASONS));
            let years = (FIRST_YEAR..=chrono::Local::now().year() + 1).rev();
            let years = years.map(|year| (year.to_string(), year));
            one_of(ui, "Any year", &mut query.year, years);
            one_of(ui, "Best match", &mut query.sort, named(&SORTS));
            let label = match query.detail_count() {
                0 => "Filters".to_owned(),
                count => format!("Filters {count}"),
            };
            let look = if self.shows_filters {
                Look::Chosen
            } else {
                Look::Word
            };
            if button(ui, look, Some(Icon::SlidersHorizontal), &label).clicked() {
                self.shows_filters = !self.shows_filters;
            }
            if query.filter_count() > 0 && icon_button(ui, Icon::X, "Clear filters").clicked() {
                query.clear_filters();
                self.filters.reset(query);
            }
            if let Some(kept) = self.kept.as_mut().filter(|_| query.is_searching()) {
                let (symbol, label) = if kept.has(&query.address()) {
                    (Icon::BookmarkCheck, "Remove from saved searches")
                } else {
                    (Icon::Bookmark, "Save this search")
                };
                if icon_button(ui, symbol, label).clicked() {
                    kept.toggle(query, unix_now());
                    store(cx, kept);
                }
            }
        });
    }

    /// The searches that are kept, each to be made again.
    fn show_kept(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        let Some(kept) = &mut self.kept else { return };
        let mut wanted = None;
        let before = kept.clone();
        if !kept.saved.is_empty() {
            kept_row(ui, "Saved", |ui| {
                kept.saved
                    .retain(|s| kept_search(ui, &s.name, &s.query, &mut wanted));
            });
        }
        if !kept.recent.is_empty() {
            kept_row(ui, "Recent", |ui| {
                kept.recent.retain(|r| {
                    let name = Query::from_address(&r.query).name();
                    kept_search(ui, &name, &r.query, &mut wanted)
                });
                if button(ui, Look::Word, None, "Clear").clicked() {
                    kept.recent.clear();
                }
            });
        }
        if *kept != before {
            store(cx, kept);
        }
        if let Some(address) = wanted {
            self.go(&address);
        }
    }
}

fn store(cx: &Cx<'_>, kept: &Kept) {
    let kept = kept.clone();
    cx.backend.attempt(move |b| kept.save(&b.db));
}

fn kept_row(ui: &mut egui::Ui, name: &str, add: impl FnOnce(&mut egui::Ui)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 0.0);
        muted(ui, name);
        ui.add_space(8.0);
        add(ui);
    });
}

/// One of the searches kept. Says whether it still is.
fn kept_search(ui: &mut egui::Ui, name: &str, address: &str, wanted: &mut Option<String>) -> bool {
    let button = button(ui, Look::Word, None, name);
    if button.clicked() {
        *wanted = Some(address.to_owned());
    }
    let mut stays = true;
    egui::Popup::context_menu(&button).show(|ui| {
        stays = !crate::ui::widgets::menu_item(ui, Icon::X, "Forget this search");
    });
    stays && !button.middle_clicked()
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
            if self.kept.is_none() {
                self.kept = Some(Kept::load(&cx.backend.db));
            }
            self.first_filters(ui, cx);
            if self.shows_filters {
                self.filters.show(ui, cx, &mut self.query);
            } else if self.query.detail_count() > 0 {
                filters::chosen(ui, &mut self.query);
            } else if !self.query.is_searching() {
                self.show_kept(ui, cx);
            }
            self.update(ui, cx);
            self.keep(ui, cx);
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
                    let again = |ui: &mut egui::Ui| {
                        button(ui, Look::Word, Some(Icon::RotateCcw), "Try again").clicked()
                    };
                    if ui.vertical_centered(again).inner {
                        self.start(cx, 1);
                    }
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
