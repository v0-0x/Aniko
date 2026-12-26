//! A year of the user's anime: what was watched here, and what was completed
//! on their list.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use chrono::{DateTime, Datelike, Local, NaiveDate};
use egui::{Align2, ComboBox, Rect, RichText, Role, Sense, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use super::content;
use super::media_head::out_of_ten;
use super::stats::episodes;
use crate::anilist::{Collection, ListEntry, Media, MediaId};
use crate::history::Watched;
use crate::jobs::Fetch;
use crate::stats::{self, BusyDay, Tally, Year};
use crate::ui::charts::{Bar, Tile, bars, named_bars, tiles};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, empty, fit_text, heading_note, icon, list_row, muted, name_and_facts,
    page_title_with, paint_picture, rows, tabs,
};
use crate::util::format::{duration, thousands};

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
    /// The latest other one with anything in it.
    other: Option<i32>,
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
        let other = years.iter().rev().find(|y| **y != year).copied();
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
            other,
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
            add(short_hours(hours), "Hours watched", "In Sabiko");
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

/// Hours to a tenth, while they're few.
fn short_hours(hours: f64) -> String {
    if hours < 10.0 {
        format!("{}", (hours * 10.0).round() / 10.0)
    } else {
        thousands(hours.round() as i64)
    }
}

/// Like `Completed 14 Mar`, if that was in the year.
fn completed(entry: &ListEntry, year: i32) -> String {
    let date = entry.completed_at;
    let Some(day) = date.day().filter(|day| day.year() == year) else {
        return String::new();
    };
    let format = match (date.month, date.day) {
        (Some(_), Some(_)) => "Completed %-d %b",
        (Some(_), None) => "Completed %B",
        (None, _) => "Completed",
    };
    day.format(format).to_string()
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
            if button(ui, Look::Word, Some(Icon::ArrowLeft), "Stats").clicked() {
                cx.open(Route::Stats);
            }
            page_title_with(ui, "Year in review", |ui| {
                pick_year(ui, &shown.years, &mut year);
            });
            ui.add_space(14.0);
            if shown.is_empty() {
                nothing(ui, self.year, shown.other, &mut year);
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
    if years.len() <= 6 {
        let options = years.iter().map(|y| (*y, y.to_string()));
        let options: Vec<_> = options.collect();
        let options: Vec<_> = options
            .iter()
            .map(|(y, name)| (*y, name.as_str(), None))
            .collect();
        tabs(ui, year, &options);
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
    let title = if shown == Local::now().year() {
        format!("Nothing in {shown} yet")
    } else {
        format!("Nothing in {shown}")
    };
    let text = match other {
        Some(_) => "",
        None => "What you watch in Sabiko and complete on your list shows here.",
    };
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
    if review.anime.is_empty() {
        ui.add_space(12.0);
        muted(ui, format!("Nothing watched in Sabiko in {year}."));
    }
    if review.total.minutes > 0.0 {
        ui.add_space(30.0);
        heading_note(ui, "Months", "Hours in Sabiko");
        let months = review.months.iter().zip(1..);
        let months = months.filter_map(|(tally, month)| {
            let month = NaiveDate::from_ymd_opt(year, month, 1)?;
            Some(month_bar(month, tally))
        });
        bars(ui, &months.collect::<Vec<_>>(), false);
    }
    let genres = |ui: &mut egui::Ui| {
        heading_note(ui, "Top genres", "Anime watched or completed");
        named_bars(ui, &shown.genres);
    };
    let has_genres = !shown.genres.is_empty();
    ui.add_space(30.0);
    match &review.busiest {
        Some(day) => {
            let genres = has_genres.then_some(|ui: &mut egui::Ui, _: &mut Cx<'_>| genres(ui));
            let binge = |ui: &mut egui::Ui, cx: &mut Cx<'_>| {
                show_binge(ui, cx, day, media(day.anime));
            };
            side_by_side(ui, cx, genres, Some(binge));
        }
        None if has_genres => genres(ui),
        None => {}
    }
    if let (Some(first), Some(last)) = (&review.first, &review.last) {
        ui.add_space(30.0);
        let end = |label: &'static str, watched: &Watched| {
            let (media, watched) = (media(watched.media_id), *watched);
            move |ui: &mut egui::Ui, cx: &mut Cx<'_>| show_end(ui, cx, label, &watched, media)
        };
        if (first.media_id, first.episode) == (last.media_id, last.episode) {
            heading_note(ui, "First and last", "In Sabiko");
            end("First and last", first)(ui, cx);
        } else {
            heading_note(ui, "First and last show", "In Sabiko");
            side_by_side(ui, cx, Some(end("First", first)), Some(end("Last", last)));
        }
    }
    ui.add_space(30.0);
    let watched = (!review.anime.is_empty()).then_some(|ui: &mut egui::Ui, cx: &mut Cx<'_>| {
        heading_note(ui, "Most watched", "In Sabiko");
        rows(ui, |ui| {
            for ((id, tally), rank) in review.anime.iter().take(TOP_ANIME).zip(1..) {
                let facts = if tally.episodes > 0 {
                    episodes(tally)
                } else {
                    String::new()
                };
                let time = duration(tally.minutes);
                anime_row(ui, cx, Some(rank), (*id, media(*id)), &facts, &time);
            }
        });
    });
    let scored = (!shown.scored.is_empty()).then_some(|ui: &mut egui::Ui, cx: &mut Cx<'_>| {
        heading_note(ui, "Highest scored", "Your scores");
        rows(ui, |ui| {
            for (entry, rank) in shown.scored.iter().zip(1..) {
                let score = out_of_ten(entry.score);
                let facts = completed(entry, year);
                let anime = (entry.media_id, Some(Arc::clone(&entry.media)));
                anime_row(ui, cx, Some(rank), anime, &facts, &score);
            }
        });
    });
    side_by_side(ui, cx, watched, scored);
    if !review.anime.is_empty() {
        ui.add_space(16.0);
        let theme = Theme::of(ui.ctx());
        let note = "An episode counts on the day it was last watched.";
        ui.label(RichText::new(note).size(12.0).color(theme.faint));
    }
}

/// Two parts beside each other, if there's room and both are there.
fn side_by_side(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    left: Option<impl FnOnce(&mut egui::Ui, &mut Cx<'_>)>,
    right: Option<impl FnOnce(&mut egui::Ui, &mut Cx<'_>)>,
) {
    match (left, right) {
        (Some(left), Some(right)) if ui.available_width() >= 900.0 => {
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.x = 40.0;
                ui.columns(2, |columns| {
                    left(&mut columns[0], cx);
                    right(&mut columns[1], cx);
                });
            });
        }
        (left, right) => {
            let has_both = left.is_some() && right.is_some();
            if let Some(left) = left {
                left(ui, cx);
            }
            if has_both {
                ui.add_space(30.0);
            }
            if let Some(right) = right {
                right(ui, cx);
            }
        }
    }
}

fn month_bar(month: NaiveDate, tally: &Tally) -> Bar {
    Bar {
        label: month.format("%b").to_string(),
        height: tally.minutes,
        value: duration(tally.minutes),
        detail: format!("{} · {}", month.format("%B"), episodes(tally)),
    }
}

fn show_binge(ui: &mut egui::Ui, cx: &mut Cx<'_>, day: &BusyDay, media: Option<Arc<Media>>) {
    heading_note(ui, "Longest binge", "Busiest day");
    let date = day.date.format("%A %-d %B").to_string();
    ui.label(RichText::new(date).font(theme::bold(22.0)));
    let mut facts = Vec::new();
    if day.total.episodes > 0 {
        facts.push(episodes(&day.total));
    }
    facts.push(duration(day.total.minutes));
    muted(ui, facts.join(" · "));
    ui.add_space(8.0);
    let anime = (day.anime, media);
    anime_row(ui, cx, None, anime, "Watched most that day", "");
}

/// The first or the last episode of the year, with its anime's cover.
fn show_end(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    label: &str,
    watched: &Watched,
    media: Option<Arc<Media>>,
) {
    const COVER: egui::Vec2 = vec2(108.0, 162.0);
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), COVER.y);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let cover = Rect::from_min_size(rect.min, COVER);
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    let name = match &media {
        Some(media) => {
            paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
            cx.title(media).to_owned()
        }
        None => format!("Anime {}", watched.media_id),
    };
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &name));
    let day = DateTime::from_timestamp(watched.updated_at, 0).unwrap_or_default();
    let day = day.with_timezone(&Local).format("%-d %B").to_string();
    let words = [
        (label.to_owned(), theme::medium(12.0), theme.faint),
        (name.clone(), theme::medium(17.0), theme.text),
        (
            format!("Episode {}", watched.episode),
            theme::sans(13.5),
            theme.muted,
        ),
        (day, theme::sans(13.5), theme.faint),
    ];
    let width = rect.right() - cover.right() - 20.0;
    let painter = ui.painter();
    let lines =
        words.map(|(text, font, color)| (fit_text(painter, &text, font, color, width, 2), color));
    let height: f32 = lines.iter().map(|(line, _)| line.size().y + 5.0).sum();
    let mut at = pos2(cover.right() + 20.0, rect.center().y - height / 2.0);
    for (line, color) in lines {
        let height = line.size().y + 5.0;
        painter.galley(at, line, color);
        at.y += height;
    }
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        cx.open(Route::Anime(watched.media_id));
    }
}

/// An anime that leads to its page, with its place and a value at the row's
/// ends.
fn anime_row(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    rank: Option<usize>,
    (id, media): (MediaId, Option<Arc<Media>>),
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
    let mut left = rect.left();
    if let Some(rank) = rank {
        let at = pos2(left + 18.0, rect.center().y);
        let font = theme::sans(12.0);
        let painter = ui.painter();
        painter.text(at, Align2::RIGHT_CENTER, rank, font, theme.faint);
        left += 32.0;
    }
    let cover = Rect::from_min_size(pos2(left, rect.top() + 8.0), vec2(39.0, 56.0));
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
