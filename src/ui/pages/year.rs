//! A year of the user's anime: what was watched here, and what was completed
//! on their list.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use chrono::{DateTime, Datelike, Local, NaiveDate};
use egui::{ComboBox, Rect, RichText, vec2};
use lucide_icons::Icon;

use super::content;
use super::stats::bar_of;
use crate::anilist::{Collection, ListEntry, Media, MediaId};
use crate::history::Watched;
use crate::jobs::Fetch;
use crate::stats::{self, Year};
use crate::ui::charts::{Tile, bars, named_bars, tiles};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, empty, heading, icon, list_row, muted, name_and_facts, page_title_with,
    paint_picture, rows,
};
use crate::util::format::{count, duration, thousands};

const TOP_ANIME: usize = 10;
const TOP_SCORES: usize = 5;
const TOP_GENRES: usize = 6;

pub struct YearPage {
    year: i32,
    shown: Option<(u64, Shown)>,
    /// Those that were watched and aren't on the list.
    others: Fetch<HashMap<MediaId, Arc<Media>>>,
}

/// What's known of the year.
struct Shown {
    review: Year,
    list: Arc<Collection>,
    /// Those with anything in them, and this one, the latest first.
    years: Vec<i32>,
    /// Whether any entry on the list says when it was completed.
    has_dates: bool,
    completed: usize,
    genres: Vec<(String, usize)>,
    scored: Vec<ListEntry>,
}

impl YearPage {
    pub fn new(year: Option<i32>) -> Self {
        Self {
            year: year.unwrap_or_else(|| Local::now().year()),
            shown: None,
            others: Fetch::default(),
        }
    }

    fn update(&mut self, cx: &Cx<'_>) {
        self.others.poll();
        let revision = cx.backend.revision();
        if self.shown.as_ref().is_some_and(|(of, _)| *of == revision) {
            return;
        }
        let finished = cx.settings.playback.completion_threshold;
        let review = stats::year(&cx.backend.history.all(), self.year, finished);
        let shown = Shown::new(review, cx.backend.anilist.list(), self.year);
        let watched = shown.review.anime.iter().take(TOP_ANIME).map(|(id, _)| *id);
        let ends = [&shown.review.first, &shown.review.last];
        let ends = ends.into_iter().flatten().map(|w| w.media_id);
        let busiest = shown.review.busiest.map(|day| day.anime);
        let wanted: BTreeSet<MediaId> = watched
            .chain(ends)
            .chain(busiest)
            .filter(|id| shown.list.find(*id).is_none())
            .collect();
        if !wanted.is_empty() {
            let wanted: Vec<_> = wanted.into_iter().collect();
            let look_up =
                move |b: &Arc<crate::backend::Backend>| Ok(b.anilist.media_batch(&wanted));
            self.others.start(cx.backend.run(look_up));
        }
        self.shown = Some((revision, shown));
    }

    fn choose(&mut self, year: i32) {
        self.year = year;
        self.shown = None;
    }
}

impl Shown {
    fn new(review: Year, list: Arc<Collection>, year: i32) -> Self {
        let done = |entry: &ListEntry| entry.completed_at.year;
        let mut years: BTreeSet<i32> = list.entries().iter().filter_map(done).collect();
        let has_dates = !years.is_empty();
        years.extend(&review.years);
        years.extend([Local::now().year(), year]);

        let completed: Vec<&ListEntry> = list
            .entries()
            .iter()
            .filter(|e| done(e) == Some(year))
            .collect();
        let watched = review.anime.iter().filter_map(|(id, _)| list.find(*id));
        let of_the_year: BTreeMap<MediaId, &ListEntry> = watched
            .chain(completed.iter().copied())
            .map(|e| (e.media_id, e))
            .collect();
        let mut genres: BTreeMap<&str, usize> = BTreeMap::new();
        for genre in of_the_year.values().flat_map(|e| &e.media.genres) {
            *genres.entry(genre).or_default() += 1;
        }
        let mut genres: Vec<_> = genres.into_iter().map(|(g, n)| (g.to_owned(), n)).collect();
        genres.sort_by_key(|(_, n)| std::cmp::Reverse(*n));
        genres.truncate(TOP_GENRES);
        let has_score = |e: &&&ListEntry| e.score > 0.0;
        let mut scored: Vec<ListEntry> = of_the_year
            .values()
            .filter(has_score)
            .map(|e| (*e).clone())
            .collect();
        scored.sort_by(|a, b| b.score.total_cmp(&a.score));
        scored.truncate(TOP_SCORES);
        Self {
            completed: completed.len(),
            years: years.into_iter().rev().collect(),
            has_dates,
            genres,
            scored,
            review,
            list,
        }
    }

    fn is_empty(&self) -> bool {
        self.review.anime.is_empty() && self.completed == 0
    }

    fn tiles(&self) -> Vec<Tile> {
        let mut tiles = Vec::new();
        let review = &self.review;
        let hours = review.total.minutes / 60.0;
        let mut add = |value: String, label, detail: &str| {
            tiles.push(Tile {
                value,
                label,
                detail: detail.to_owned(),
            });
        };
        if !review.anime.is_empty() {
            let hours = if hours < 10.0 {
                format!("{hours:.1}")
            } else {
                thousands(hours.round() as i64)
            };
            add(hours, "Hours watched", "In Sabiko");
            let episodes = thousands(i64::from(review.total.episodes));
            add(episodes, "Episodes", "Finished in Sabiko");
        }
        // Only a list that keeps the dates can say.
        if self.has_dates {
            let completed = thousands(self.completed as i64);
            add(completed, "Anime completed", "On your list");
        }
        if !review.anime.is_empty() {
            add(review.days.to_string(), "Days watched", "In Sabiko");
        }
        tiles
    }
}

impl Page for YearPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        let Some((revision, shown)) = self.shown.take() else {
            return;
        };
        let none = HashMap::new();
        let others = self.others.get().unwrap_or(&none);
        let mut year = self.year;
        content(ui, |ui| {
            page_title_with(ui, "Year in review", |ui| {
                pick_year(ui, &shown.years, &mut year);
            });
            ui.add_space(14.0);
            if shown.is_empty() {
                let other = shown.years.iter().find(|y| **y != self.year);
                nothing(ui, self.year, other.copied(), &mut year);
            } else {
                review(ui, cx, &shown, others, self.year);
            }
        });
        if year == self.year {
            self.shown = Some((revision, shown));
        } else {
            self.choose(year);
        }
    }
}

fn pick_year(ui: &mut egui::Ui, years: &[i32], year: &mut i32) {
    if years.len() < 2 {
        muted(ui, year.to_string());
        return;
    }
    ComboBox::from_id_salt("year")
        .selected_text(year.to_string())
        .show_ui(ui, |ui| {
            for option in years {
                ui.selectable_value(year, *option, option.to_string());
            }
        });
}

fn nothing(ui: &mut egui::Ui, shown: i32, other: Option<i32>, year: &mut i32) {
    let title = format!("Nothing in {shown} yet");
    let text = "What you watch here and complete on your list shows here.";
    empty(ui, Icon::CalendarDays, &title, text);
    if let Some(other) = other {
        ui.vertical_centered(|ui| {
            if button(ui, Look::Filled, None, &format!("See {other}")).clicked() {
                *year = other;
            }
        });
    }
}

fn review(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    shown: &Shown,
    others: &HashMap<MediaId, Arc<Media>>,
    year: i32,
) {
    let Shown { review, list, .. } = shown;
    let media = |id| {
        let listed = list.find(id).map(|e| Arc::clone(&e.media));
        listed.or_else(|| others.get(&id).cloned())
    };
    tiles(ui, &shown.tiles());
    if review.total.minutes > 0.0 {
        ui.add_space(30.0);
        heading(ui, "Months", None);
        let months = review.months.iter().zip(1..);
        let months = months.filter_map(|(tally, month)| {
            Some(bar_of(&(NaiveDate::from_ymd_opt(year, month, 1)?, *tally)))
        });
        bars(ui, &months.collect::<Vec<_>>());
    }
    if !shown.genres.is_empty() {
        ui.add_space(30.0);
        heading(ui, "Top genres", None);
        named_bars(ui, &shown.genres);
    }
    if let Some(day) = &review.busiest {
        ui.add_space(30.0);
        heading(ui, "Longest binge", None);
        let date = day.date.format("%A %-d %B").to_string();
        ui.label(RichText::new(date).font(theme::bold(22.0)));
        let mut facts = Vec::new();
        if day.total.episodes > 0 {
            facts.push(count(day.total.episodes as usize, "episode"));
        }
        facts.push(duration(day.total.minutes));
        muted(ui, facts.join(" · "));
        let sub = "Watched most that day";
        anime_row(ui, cx, day.anime, media(day.anime), sub, "");
    }
    if let (Some(first), Some(last)) = (&review.first, &review.last) {
        ui.add_space(30.0);
        heading(ui, "First and last", None);
        let mut end = |label: &str, watched: &Watched| {
            let day = DateTime::from_timestamp(watched.updated_at, 0).unwrap_or_default();
            let day = day.with_timezone(&Local).format("%-d %B");
            let facts = format!("{label} · Episode {} · {day}", watched.episode);
            anime_row(
                ui,
                cx,
                watched.media_id,
                media(watched.media_id),
                &facts,
                "",
            );
        };
        end("First", first);
        if (first.media_id, first.episode) != (last.media_id, last.episode) {
            end("Last", last);
        }
    }
    if !review.anime.is_empty() {
        ui.add_space(30.0);
        heading(ui, "Most watched", None);
        rows(ui, |ui| {
            for (id, tally) in review.anime.iter().take(TOP_ANIME) {
                let episodes = count(tally.episodes.max(0) as usize, "episode");
                let time = duration(tally.minutes);
                anime_row(ui, cx, *id, media(*id), &episodes, &time);
            }
        });
    }
    if !shown.scored.is_empty() {
        ui.add_space(30.0);
        heading(ui, "Highest scored", None);
        rows(ui, |ui| {
            for entry in &shown.scored {
                let score = format!("{}", entry.score / 10.0);
                let media = Arc::clone(&entry.media);
                let facts = if entry.completed_at.year == Some(year) {
                    "Completed"
                } else {
                    ""
                };
                anime_row(ui, cx, entry.media_id, Some(media), facts, &score);
            }
        });
    }
    if !review.anime.is_empty() {
        ui.add_space(16.0);
        let theme = Theme::of(ui.ctx());
        let note = "An episode counts on the day it was last watched.";
        ui.label(RichText::new(note).size(12.0).color(theme.faint));
    }
}

/// An anime that leads to its page, with a value at the row's end.
fn anime_row(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    id: MediaId,
    media: Option<Arc<Media>>,
    facts: &str,
    value: &str,
) {
    let theme = Theme::of(ui.ctx());
    let (row, rect) = list_row(ui, 72.0, 110.0, |ui| {
        ui.add_space(10.0);
        if value.is_empty() {
            ui.label(icon(Icon::ChevronRight, 16.0).color(theme.faint));
        } else {
            muted(ui, value);
        }
    });
    let cover = Rect::from_min_size(rect.min + vec2(0.0, 8.0), vec2(39.0, 56.0));
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    let name = match &media {
        Some(media) => {
            paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
            cx.title(media).to_owned()
        }
        None => format!("Anime {id}"),
    };
    let text = rect.with_min_x(cover.right() + 16.0);
    name_and_facts(ui, text, &name, facts, theme.muted);
    if row
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        cx.open(Route::Anime(id));
    }
}
