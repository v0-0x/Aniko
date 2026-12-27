//! Search: all of AniList, by title and a few filters.

mod filters;
mod words;

use std::sync::Arc;

use egui::{Align, Layout, vec2};
use lucide_icons::Icon;

use self::filters::Filters;
use self::words::{Wish, kept_word, words};
use super::content;
use crate::anilist::{Media, MediaKind, MediaPage};
use crate::jobs::Fetch;
use crate::searches::{Kept, Query};
use crate::ui::cards;
use crate::ui::cx::{Cx, Page};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Look, Size, button, dropdown_of, empty, failed, grid, icon_button, large_field,
    page_title_with, paragraph, spinner, wide_chip,
};
use crate::util::unix_now;

/// How long typing has to stop for the search to start.
const PAUSE: f64 = 0.35;
/// How long a search has to stay to be kept.
const STAY: f64 = 2.5;

const FIRST_YEAR: i32 = 1960;
const SEASONS: [(Option<&str>, &str); 5] = [
    (None, "Any season"),
    (Some("WINTER"), "Winter"),
    (Some("SPRING"), "Spring"),
    (Some("SUMMER"), "Summer"),
    (Some("FALL"), "Fall"),
];
const SORTS: [(Option<&str>, &str); 7] = [
    (None, "Best match / trending"),
    (Some("POPULARITY_DESC"), "Popularity"),
    (Some("SCORE_DESC"), "Score"),
    (Some("TRENDING_DESC"), "Trending"),
    (Some("START_DATE_DESC"), "Newest"),
    (Some("FAVOURITES_DESC"), "Favourites"),
    (Some("TITLE_ROMAJI"), "Title"),
];
/// How many places there are for what's being looked for.
const WAITING: usize = 18;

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
    years: Vec<(Option<i32>, String)>,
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
        page.shows_filters = true;
        page
    }

    /// A search as it's kept.
    pub fn at(address: &str) -> Self {
        let query = Query::from_address(address);
        let mut filters = Filters::default();
        filters.reset(&query);
        Self {
            shows_filters: query.detail_count() > 0,
            filters,
            query,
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

    fn title(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        page_title_with(ui, "Search", |ui| {
            if !cx.settings.manga.enabled {
                return;
            }
            ui.spacing_mut().item_spacing.x = 4.0;
            for (kind, name) in [(MediaKind::Manga, "Manga"), (MediaKind::Anime, "Anime")] {
                if wide_chip(ui, self.query.kind == kind, name) {
                    self.query.kind = kind;
                    filters::keep_formats(&mut self.query);
                }
            }
        });
        ui.add_space(14.0);
    }

    fn field(&mut self, ui: &mut egui::Ui) {
        let hint = "Search by title…";
        let field = large_field(ui, Icon::Search, &mut self.query.text, hint);
        if !self.is_focused {
            self.is_focused = true;
            field.request_focus();
        }
        if field.changed() {
            self.wait_until = ui.input(|i| i.time) + PAUSE;
        }
    }

    /// What's there to choose without opening the filters.
    fn first_filters(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        if self.years.is_empty() {
            self.years = filters::years(FIRST_YEAR);
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            let query = &mut self.query;
            constant_of(ui, "season", 160.0, &mut query.season, &SEASONS);
            dropdown_of(ui, "year", 128.0, &mut query.year, &self.years);
            constant_of(ui, "sort", 208.0, &mut query.sort, &SORTS);
            let label = match query.detail_count() {
                0 => "Filters".to_owned(),
                count => format!("Filters    {count}  "),
            };
            let look = if self.shows_filters {
                Look::Chosen
            } else {
                Look::Word
            };
            ui.spacing_mut().item_spacing.x = 4.0;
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
            ui.add_space(20.0);
            kept_row(ui, "Saved", false, |ui| {
                kept.saved
                    .retain(|s| kept_search(ui, &s.name, &s.query, &mut wanted));
            });
        }
        if !kept.recent.is_empty() {
            let above = if kept.saved.is_empty() { 20.0 } else { 8.0 };
            ui.add_space(above);
            let is_cleared = kept_row(ui, "Recent", true, |ui| {
                kept.recent.retain(|r| {
                    let name = Query::from_address(&r.query).name();
                    kept_search(ui, &name, &r.query, &mut wanted)
                });
            });
            if is_cleared {
                kept.recent.clear();
            }
        }
        if *kept != before {
            store(cx, kept);
        }
        if let Some(address) = wanted {
            self.go(&address);
        }
    }

    fn results(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let width = cards::poster_width(&cx.settings.ui);
        let height = cards::poster_height;
        if self.found.is_empty() {
            if self.search.is_loading() || self.searched.as_ref() != Some(&self.query) {
                grid(ui, WAITING, width, height, |ui, _, rect| {
                    cards::waiting_poster(ui, rect);
                });
            } else if let Some(error) = self.search.error() {
                let why = error.to_string();
                if failed(ui, "Couldn't search AniList", &why, false) {
                    self.start(cx, 1);
                }
            } else {
                let text = "Try a different title or fewer filters.";
                empty(ui, Icon::Search, "Nothing found", text);
            }
            return;
        }
        let found = &self.found;
        grid(ui, found.len(), width, height, |ui, i, rect| {
            cards::found_poster(ui, cx, &found[i], rect);
        });
        if !self.has_more {
            return;
        }
        if let Some(error) = self.search.error() {
            // Not by itself: it could fail all the time.
            let (why, is_trying) = (error.to_string(), self.search.is_loading());
            if failed(ui, "Couldn't load more results", &why, is_trying) {
                self.start(cx, self.page);
            }
            return;
        }
        // More comes once the end is near.
        let end = ui.cursor().top();
        if end < ui.clip_rect().bottom() + 600.0 && !self.search.is_loading() {
            self.start(cx, self.page + 1);
        }
        ui.add_space(40.0);
        ui.vertical_centered(|ui| spinner(ui, 20.0));
    }
}

/// A menu of AniList's words.
fn constant_of(
    ui: &mut egui::Ui,
    id: &str,
    width: f32,
    chosen: &mut Option<String>,
    options: &[(Option<&str>, &str)],
) {
    let mut now = chosen.as_deref();
    if dropdown_of(ui, id, width, &mut now, options) {
        *chosen = now.map(str::to_owned);
    }
}

fn store(cx: &Cx<'_>, kept: &Kept) {
    let kept = kept.clone();
    cx.backend.attempt(move |b| kept.save(&b.db));
}

/// Searches under a name. Says whether to clear them, if that can be done.
fn kept_row(
    ui: &mut egui::Ui,
    name: &str,
    can_clear: bool,
    add: impl FnOnce(&mut egui::Ui),
) -> bool {
    const NAME: f32 = 56.0;
    const GAP: f32 = 12.0;
    let theme = Theme::of(ui.ctx());
    let mut is_cleared = false;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = GAP;
        let size = vec2(NAME, 32.0);
        ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), |ui| {
            ui.set_min_width(NAME);
            paragraph(ui, name, theme::medium(12.0), theme.faint, 18.0, 1);
        });
        // At the end of the line, before the rest takes what's left of it.
        let end = ui.available_rect_before_wrap().right();
        let mut width = ui.available_width();
        if can_clear {
            let builder = egui::UiBuilder::new()
                .id_salt("clear")
                .max_rect(ui.available_rect_before_wrap().with_max_x(end))
                .layout(Layout::right_to_left(Align::Min));
            let mut at_end = ui.new_child(builder);
            let clear = Button::new("Clear").look(Look::Quiet).size(Size::Small);
            is_cleared = clear.show(&mut at_end).clicked();
            width -= at_end.min_rect().width() + GAP;
        }
        ui.push_id(name, |ui| {
            let size = vec2(width, 32.0);
            ui.allocate_ui_with_layout(size, Layout::top_down(Align::Min), |ui| {
                words(ui, add);
            });
        });
    });
    is_cleared
}

/// One of the searches kept. Says whether it still is.
fn kept_search(ui: &mut egui::Ui, name: &str, address: &str, wanted: &mut Option<String>) -> bool {
    let wish = kept_word(ui, name);
    if wish == Some(Wish::Make) {
        *wanted = Some(address.to_owned());
    }
    wish != Some(Wish::Forget)
}

impl Page for SearchPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        content(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.title(ui, cx);
            self.field(ui);
            ui.add_space(20.0);
            if self.kept.is_none() {
                self.kept = Some(Kept::load(&cx.backend.db));
            }
            self.first_filters(ui, cx);
            if self.shows_filters {
                ui.add_space(20.0);
                self.filters.show(ui, cx, &mut self.query);
            } else if self.query.detail_count() > 0 {
                ui.add_space(20.0);
                filters::chosen(ui, &mut self.query);
            } else if !self.query.is_searching() {
                self.show_kept(ui, cx);
            }
            self.update(ui, cx);
            self.keep(ui, cx);
            ui.add_space(32.0);
            self.results(ui, cx);
        });
    }
}
