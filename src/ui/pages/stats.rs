//! Stats: the user's list in numbers, and what was watched here by month.

use chrono::Datelike;
use egui::{Color32, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anilist::{MediaKind, Status};
use crate::stats::{self, ListStats, Month, Tally};
use crate::ui::charts::{
    Bar, Part, Tile, is_wide, named_bars, parts_bar, scaled_bars, table, tiles,
};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Look, Size, button, noted_heading, page_title_with, words};
use crate::util::format::{count, duration, thousands};

/// Between the parts of the page.
const BETWEEN: f32 = 40.0;
/// Between the title of a part and what's in it.
const BELOW_TITLE: f32 = 16.0;

#[derive(Default)]
pub struct StatsPage {
    /// What's shown, and the backend's revision it was made from.
    shown: Option<(u64, ListStats, Vec<Month>)>,
    /// Each chart is a table instead.
    as_tables: bool,
}

impl Page for StatsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let revision = cx.backend.revision();
        if self.shown.as_ref().is_none_or(|(of, ..)| *of != revision) {
            let finished = cx.settings.playback.completion_threshold;
            let months = stats::months(&cx.backend.history.all(), 12, finished);
            let list = stats::of_list(&cx.backend.anilist.list());
            self.shown = Some((revision, list, months));
        }
        let Some((_, list, months)) = &self.shown else {
            return;
        };
        let as_tables = &mut self.as_tables;
        content(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            page_title_with(ui, "Stats", |ui| {
                let (symbol, label) = if *as_tables {
                    (Icon::ChartColumn, "Charts")
                } else {
                    (Icon::Table, "Tables")
                };
                if button(ui, Look::Word, Some(symbol), label).clicked() {
                    *as_tables = !*as_tables;
                }
                let year = Button::new("Year in review").size(Size::Fine);
                if year.show(ui).clicked() {
                    cx.open(Route::Year(None));
                }
            });
            ui.add_space(26.0);
            tiles(ui, &tiles_of(list));
            ui.add_space(BETWEEN);
            show_months(ui, months, *as_tables);
            ui.add_space(BETWEEN);
            if is_wide(ui) {
                ui.spacing_mut().item_spacing.x = BETWEEN;
                ui.columns(2, |columns| {
                    show_genres(&mut columns[0], list, *as_tables);
                    show_lists(&mut columns[1], list, *as_tables);
                });
            } else {
                show_genres(ui, list, *as_tables);
                ui.add_space(BETWEEN);
                show_lists(ui, list, *as_tables);
            }
        });
    }
}

/// Instead of a chart without anything in it.
fn nothing(ui: &mut egui::Ui, text: &str) {
    ui.add_space(40.0);
    let color = Theme::of(ui.ctx()).muted;
    words(ui, text, theme::sans(14.0), color, 20.0);
    ui.add_space(40.0);
}

fn show_months(ui: &mut egui::Ui, months: &[Month], as_table: bool) {
    noted_heading(ui, "Watched in Aniko", "Episodes, last 12 months");
    if as_table {
        ui.add_space(BELOW_TITLE);
        let row = |(month, tally): &Month| {
            [
                month.format("%b %Y").to_string(),
                tally.episodes.to_string(),
                duration(tally.minutes),
            ]
        };
        let rows: Vec<_> = months.iter().map(row).collect();
        let head = ["Month", "Episodes", "Time watched"];
        return table(ui, Some(head), &rows);
    }
    if months.iter().all(|(_, tally)| tally.episodes == 0) {
        ui.add_space(BELOW_TITLE);
        nothing(ui, "Nothing watched yet.");
        return;
    }
    let bar = |(index, (month, tally)): (usize, &Month)| {
        let is_first = index == 0 || month.month0() == 0;
        Bar {
            label: month
                .format(if is_first { "%b %Y" } else { "%b" })
                .to_string(),
            height: f64::from(tally.episodes),
            peak: String::new(),
            value: episodes(tally),
            detail: format!("{} · {}", month.format("%b %Y"), duration(tally.minutes)),
        }
    };
    scaled_bars(ui, &months.iter().enumerate().map(bar).collect::<Vec<_>>());
}

fn show_genres(ui: &mut egui::Ui, list: &ListStats, as_table: bool) {
    noted_heading(ui, "Top genres", "");
    ui.add_space(BELOW_TITLE);
    if list.genres.is_empty() {
        nothing(ui, "No anime yet.");
    } else if as_table {
        let rows = list
            .genres
            .iter()
            .map(|(name, n)| [name.clone(), n.to_string()]);
        table(ui, None, &rows.collect::<Vec<_>>());
    } else {
        named_bars(ui, &list.genres, 16.0, 10.0);
    }
}

fn show_lists(ui: &mut egui::Ui, list: &ListStats, as_table: bool) {
    let total: usize = list.by_status.iter().map(|(_, n)| n).sum();
    let note = format!("{} anime", thousands(total as i64));
    noted_heading(ui, "Your list", &note);
    ui.add_space(BELOW_TITLE);
    let name = |status: Status| status.label(MediaKind::Anime);
    if total == 0 {
        nothing(ui, "No anime yet.");
    } else if as_table {
        let rows = list.by_status.iter();
        let rows = rows.map(|(status, n)| [name(*status).to_owned(), n.to_string()]);
        table(ui, None, &rows.collect::<Vec<_>>());
    } else {
        let parts = list.by_status.iter().map(|(status, count)| Part {
            name: name(*status),
            count: *count,
            color: color_of(*status),
        });
        parts_bar(ui, &parts.collect::<Vec<_>>());
    }
}

/// How many were watched to the end.
pub fn episodes(tally: &Tally) -> String {
    count(tally.episodes.max(0) as usize, "episode")
}

/// A number that's short once it's a large one.
fn compact(n: i64) -> String {
    if n < 10_000 {
        return thousands(n);
    }
    let thousand = format!("{:.1}", n as f64 / 1000.0);
    format!("{}K", thousand.trim_end_matches(".0"))
}

fn tiles_of(list: &ListStats) -> [Tile; 4] {
    let days = list.minutes as f64 / 60.0 / 24.0;
    let (time, detail) = if days >= 1.0 {
        // Whole ones from ten on.
        let decimals = usize::from(days < 10.0);
        let hours = (list.minutes as f64 / 60.0).round() as i64;
        let hours = format!("{} hours", thousands(hours));
        (format!("{days:.decimals$} days"), hours)
    } else {
        (
            format!("{:.0} hours", list.minutes as f64 / 60.0),
            String::new(),
        )
    };
    [
        Tile {
            value: thousands(list.anime as i64),
            label: "Anime",
            detail: "Not planned".to_owned(),
        },
        Tile {
            value: thousands(list.completed as i64),
            label: "Completed",
            detail: String::new(),
        },
        Tile {
            value: compact(list.episodes),
            label: "Episodes",
            detail: "With rewatches".to_owned(),
        },
        Tile {
            value: time,
            label: "Time watched",
            detail,
        },
    ]
}

/// Always the same for a list, whichever others there are. Told apart also
/// by those who don't see all colours, in this order on both grounds.
fn color_of(status: Status) -> Color32 {
    match status {
        Status::Current => Color32::from_rgb(0x39, 0x87, 0xe5),
        Status::Completed => Color32::from_rgb(0xd9, 0x59, 0x26),
        Status::Paused => Color32::from_rgb(0x19, 0x9e, 0x70),
        Status::Dropped => Color32::from_rgb(0xc9, 0x85, 0x00),
        Status::Planning => Color32::from_rgb(0xd5, 0x51, 0x81),
        Status::Repeating => Color32::from_rgb(0x00, 0x83, 0x00),
    }
}
