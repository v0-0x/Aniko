//! Stats: the user's list in numbers, and what was watched here by month.

use egui::Color32;
use lucide_icons::Icon;

use super::content;
use crate::anilist::{MediaKind, Status};
use crate::stats::{self, ListStats, Month};
use crate::ui::charts::{self, Bar, Part, Tile, bars, named_bars, parts_bar, tiles};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::widgets::{Look, button, empty, heading, muted, page_title_with};
use crate::util::format::{count, duration, thousands};

#[derive(Default)]
pub struct StatsPage {
    /// What's shown, and the backend's revision it was made from.
    shown: Option<(u64, ListStats, Vec<Month>)>,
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
        content(ui, |ui| {
            page_title_with(ui, "Stats", |ui| {
                if button(ui, Look::Word, Some(Icon::CalendarDays), "Year in review").clicked() {
                    cx.open(Route::Year(None));
                }
            });
            ui.add_space(14.0);
            let has_watched = months.iter().any(|(_, tally)| tally.minutes > 0.0);
            if list.by_status.is_empty() && !has_watched {
                let text = "What you watch and what's on your lists shows here.";
                return empty(ui, Icon::ChartColumn, "Nothing to count yet", text);
            }
            tiles(ui, &tiles_of(list));

            ui.add_space(30.0);
            heading(ui, "Watched in Sabiko", None);
            if has_watched {
                let shown: Vec<Bar> = months.iter().map(bar_of).collect();
                bars(ui, &shown);
            } else {
                muted(ui, "Nothing in the last 12 months.");
            }
            if !list.genres.is_empty() {
                ui.add_space(30.0);
                heading(ui, "Top genres", None);
                named_bars(ui, &list.genres);
            }
            if !list.by_status.is_empty() {
                ui.add_space(30.0);
                let total = list.by_status.iter().map(|(_, n)| n).sum();
                heading(ui, "Your list", Some(total));
                let parts = list.by_status.iter().map(|(status, count)| Part {
                    name: status.label(MediaKind::Anime),
                    count: *count,
                    color: color_of(*status),
                });
                parts_bar(ui, &parts.collect::<Vec<_>>());
            }
        });
    }
}

fn tiles_of(list: &ListStats) -> [Tile; 4] {
    let days = list.minutes as f64 / 60.0 / 24.0;
    let time = if days >= 1.0 {
        format!("{days:.1} days")
    } else {
        duration(list.minutes as f64)
    };
    let hours = thousands(list.minutes / 60);
    [
        Tile {
            value: thousands(list.anime as i64),
            label: "Anime",
            detail: "Not counting planned".to_owned(),
        },
        Tile {
            value: thousands(list.completed as i64),
            label: "Completed",
            detail: "On your list".to_owned(),
        },
        Tile {
            value: thousands(list.episodes),
            label: "Episodes",
            detail: "With rewatches".to_owned(),
        },
        Tile {
            value: time,
            label: "Time watched",
            detail: format!("{hours} hours"),
        },
    ]
}

pub fn bar_of((month, tally): &Month) -> charts::Bar {
    Bar {
        label: month.format("%b").to_string(),
        height: tally.minutes,
        value: duration(tally.minutes),
        detail: format!(
            "{} · {}",
            month.format("%B %Y"),
            count(tally.episodes.max(0) as usize, "episode")
        ),
    }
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
