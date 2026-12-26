//! Schedule: what airs in the coming week.

use chrono::{Days, Local, NaiveDate, TimeZone};
use egui::{Rect, Sense, pos2, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anilist::AiringEpisode;
use crate::jobs::Fetch;
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::plugins;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{choices, empty, heading, loading, page_title, paint_line, paint_picture};
use crate::util::format::time_of_day;

const DAYS: u64 = 7;
const ROW: f32 = 64.0;

#[derive(Default)]
pub struct SchedulePage {
    airing: Fetch<Vec<AiringEpisode>>,
    is_started: bool,
    /// Only what's on the user's lists.
    only_mine: bool,
}

impl Page for SchedulePage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let today = Local::now().date_naive();
        if !self.is_started {
            self.is_started = true;
            let (from, to) = (start_of(today), start_of(today + Days::new(DAYS)));
            self.airing
                .start(cx.backend.run(move |b| b.anilist.schedule(from, to)));
        }
        self.airing.poll();
        content(ui, |ui| {
            page_title(ui, "Schedule");
            plugins::slot(ui, cx, "schedule-screen-top");
            choices(
                ui,
                &mut self.only_mine,
                &[(false, "Everything"), (true, "On my lists")],
            );
            ui.add_space(12.0);
            let Some(airing) = self.airing.get() else {
                match self.airing.error() {
                    Some(e) => empty(ui, Icon::CloudOff, "Couldn't reach AniList", &e.to_string()),
                    None => loading(ui),
                }
                return;
            };
            let list = cx.backend.anilist.list();
            let is_shown = |episode: &&AiringEpisode| {
                episode.media.as_ref().is_some_and(|media| {
                    let is_mine = list.find(media.id).is_some();
                    (is_mine || !self.only_mine) && !(media.is_adult && cx.settings.ui.hide_adult)
                })
            };
            let shown: Vec<_> = airing.iter().filter(is_shown).collect();
            if shown.is_empty() {
                empty(
                    ui,
                    Icon::CalendarDays,
                    "Nothing this week",
                    "None of your anime air in the coming days.",
                );
            }
            for day in (0..DAYS).map(|n| today + Days::new(n)) {
                let that_day = |e: &&&AiringEpisode| {
                    (start_of(day)..start_of(day + Days::new(1))).contains(&e.airing_at)
                };
                let episodes: Vec<_> = shown.iter().filter(that_day).copied().collect();
                if !episodes.is_empty() {
                    heading(ui, &day_name(day, today), Some(episodes.len()));
                    show_day(ui, cx, &episodes);
                    ui.add_space(26.0);
                }
            }
            plugins::slot(ui, cx, "schedule-screen-bottom");
        });
    }
}

/// Midnight in the user's time zone, or the first moment of a day without one.
fn start_of(day: NaiveDate) -> i64 {
    (0..24)
        .filter_map(|hour| day.and_hms_opt(hour, 0, 0))
        .find_map(|time| Local.from_local_datetime(&time).earliest())
        .map_or(0, |time| time.timestamp())
}

fn day_name(day: NaiveDate, today: NaiveDate) -> String {
    match (day - today).num_days() {
        0 => "Today".to_owned(),
        1 => "Tomorrow".to_owned(),
        _ => day.format("%A, %-d %B").to_string(),
    }
}

fn show_day(ui: &mut egui::Ui, cx: &mut Cx<'_>, episodes: &[&AiringEpisode]) {
    crate::ui::widgets::grid(
        ui,
        episodes.len(),
        320.0,
        |_| ROW,
        |ui, index, rect| {
            show_episode(ui, cx, episodes[index], rect);
        },
    );
}

fn show_episode(ui: &mut egui::Ui, cx: &mut Cx<'_>, episode: &AiringEpisode, rect: Rect) {
    let Some(media) = &episode.media else {
        return;
    };
    let theme = Theme::of(ui.ctx());
    let response = ui.interact(
        rect,
        ui.scope_id().with((media.id, episode.episode)),
        Sense::click(),
    );
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.painter()
        .rect_filled(rect.expand(6.0), theme::RADIUS, theme.ink(0.06 * hover));

    let cover = rect.with_max_x(rect.left() + ROW / 1.5);
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
    let has_aired = episode.airing_at < chrono::Utc::now().timestamp();
    let left = cover.right() + 14.0;
    let width = rect.right() - left;
    let painter = ui.painter();
    let title = cx.title(media);
    let at = pos2(left, rect.top() + 12.0);
    paint_line(painter, at, title, theme::medium(14.0), theme.text, width);
    let when = time_of_day(episode.airing_at);
    let detail = if has_aired {
        format!("Episode {} · aired at {when}", episode.episode)
    } else {
        format!("Episode {} · {when}", episode.episode)
    };
    let at = at + vec2(0.0, 21.0);
    paint_line(painter, at, &detail, theme::sans(12.5), theme.muted, width);
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        cx.open(Route::Anime(media.id));
    }
}
