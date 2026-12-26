//! Schedule: what airs in the coming week.

use chrono::{Days, Local, NaiveDate, TimeZone};
use egui::{Align2, Rect, RichText, Role, Sense, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anilist::{AiringEpisode, Collection, ListEntry, MediaKind};
use crate::jobs::Fetch;
use crate::ui::cards::{format_name, status_menu};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::plugins;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, context_menu, empty, failed, grid, loading, menu_item, menu_line,
    page_title_with, paint_line, paint_picture, tabs,
};
use crate::util::format::{countdown, time_of_day};
use crate::util::unix_now;

/// Today and the week after it.
const DAYS: u64 = 8;
const ROW: f32 = 62.0;
/// What a row takes of the space above and below it, up to the next one.
const PADDING: f32 = 13.0;

/// Whether all of it was shown the last time.
const SHOWS_ALL: &str = "schedule:all";

#[derive(Default)]
pub struct SchedulePage {
    airing: Fetch<Vec<AiringEpisode>>,
    /// Also what isn't on the user's list; `None` until that's read.
    shows_all: Option<bool>,
}

impl Page for SchedulePage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let today = Local::now().date_naive();
        if self.airing.is_idle() {
            self.load(cx, today);
        }
        self.airing.poll();
        let read = || cx.backend.db.get_kv(SHOWS_ALL).unwrap_or(false);
        let was_all = *self.shows_all.get_or_insert_with(read);
        let mut shows_all = was_all;
        content(ui, |ui| {
            page_title_with(ui, "Schedule", |ui| {
                // They go from the right.
                let options = [(true, "All", None), (false, "My list", None)];
                tabs(ui, &mut shows_all, &options);
            });
            ui.add_space(16.0);
            plugins::slot(ui, cx, "schedule-screen-top");
            self.days(ui, cx, today, &mut shows_all);
            plugins::slot(ui, cx, "schedule-screen-bottom");
        });
        if shows_all != was_all {
            self.shows_all = Some(shows_all);
            cx.backend
                .report(cx.backend.db.set_kv(SHOWS_ALL, &shows_all));
        }
    }
}

impl SchedulePage {
    fn load(&mut self, cx: &Cx<'_>, today: NaiveDate) {
        let (from, to) = (start_of(today), start_of(today + Days::new(DAYS)));
        self.airing
            .start(cx.backend.run(move |b| b.anilist.schedule(from, to)));
    }

    fn days(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, today: NaiveDate, shows_all: &mut bool) {
        let Some(airing) = self.airing.get() else {
            let Some(why) = self.airing.error().map(ToString::to_string) else {
                loading(ui);
                return;
            };
            let title = "Couldn't load the schedule";
            if failed(ui, title, &why, self.airing.is_loading()) {
                self.load(cx, today);
            }
            return;
        };
        let list = cx.backend.anilist.list();
        let is_shown = |episode: &&AiringEpisode| {
            episode.media.as_ref().is_some_and(|media| {
                let is_wanted = *shows_all || list.find(media.id).is_some();
                is_wanted && !(media.is_adult && cx.settings.ui.hide_adult)
            })
        };
        let shown: Vec<_> = airing.iter().filter(is_shown).collect();
        if shown.is_empty() {
            let why = if *shows_all {
                "No episodes found."
            } else {
                "Nothing from your list airs this week."
            };
            empty(ui, Icon::CalendarDays, "Nothing scheduled", why);
            if !*shows_all {
                ui.vertical_centered(|ui| {
                    *shows_all = button(ui, Look::Word, None, "Show all").clicked();
                });
            }
        }
        for day in (0..DAYS).map(|n| today + Days::new(n)) {
            let hours = start_of(day)..start_of(day + Days::new(1));
            let that_day = |e: &&&AiringEpisode| hours.contains(&e.airing_at);
            let episodes: Vec<_> = shown.iter().filter(that_day).copied().collect();
            if !episodes.is_empty() {
                show_day(ui, cx, day, day == today, &episodes, &list);
            }
        }
    }
}

/// Midnight in the user's time zone, or the first moment of a day without one.
fn start_of(day: NaiveDate) -> i64 {
    (0..24)
        .filter_map(|hour| day.and_hms_opt(hour, 0, 0))
        .find_map(|time| Local.from_local_datetime(&time).earliest())
        .map_or(0, |time| time.timestamp())
}

fn show_day(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    day: NaiveDate,
    is_today: bool,
    episodes: &[&AiringEpisode],
    list: &Collection,
) {
    let theme = Theme::of(ui.ctx());
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let word = |text: &str| RichText::new(text).font(theme::medium(13.0));
        if is_today {
            ui.label(word("Today · ").color(theme.text));
        }
        let name = day.format("%A, %-d %B").to_string();
        ui.label(word(&name).color(theme.muted));
    });
    let left = ui.max_rect().x_range();
    ui.painter().hline(left, ui.cursor().top(), theme.line());
    ui.add_space(PADDING);
    grid(
        ui,
        episodes.len(),
        420.0,
        |_| ROW,
        |ui, index, rect| {
            let rect = rect.expand2(vec2(0.0, PADDING));
            show_episode(ui, cx, episodes[index], list, rect);
        },
    );
    ui.add_space(PADDING + 30.0);
}

fn show_episode(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    episode: &AiringEpisode,
    list: &Collection,
    rect: Rect,
) {
    let Some(media) = &episode.media else {
        return;
    };
    let theme = Theme::of(ui.ctx());
    let title = cx.title(media);
    let entry = list.find(media.id);
    let id = ui.scope_id().with((media.id, episode.episode));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, title));
    let hover = ui
        .ctx()
        .animate_bool(id, response.hovered() || response.has_focus());

    let left = episode.airing_at - unix_now();
    let strength = if left < 0 { 0.6 } else { 1.0 };
    let painter = ui.painter();
    let line = theme.ink(0.08 + 0.37 * hover);
    painter.hline(rect.x_range(), rect.bottom(), (1.0, line));
    let cover = Rect::from_min_size(rect.min + vec2(0.0, 12.0), vec2(44.0, 64.0));
    painter.rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, strength);

    let text = theme.text.gamma_multiply(strength);
    let muted = theme.muted.gamma_multiply(strength);
    let painter = ui.painter();
    let time = painter.text(
        pos2(rect.right(), rect.center().y - 11.0),
        Align2::RIGHT_CENTER,
        time_of_day(episode.airing_at),
        theme::medium(14.0),
        text,
    );
    let until = if left < 0 {
        "Aired".to_owned()
    } else {
        format!("in {}", countdown(left))
    };
    let until = painter.text(
        pos2(rect.right(), rect.center().y + 10.0),
        Align2::RIGHT_CENTER,
        until,
        theme::sans(12.0),
        muted,
    );
    let at = pos2(cover.right() + 16.0, rect.center().y - 20.0);
    let width = time.left().min(until.left()) - at.x - 16.0;
    paint_line(painter, at, title, theme::medium(14.5), text, width);
    let at = at + vec2(0.0, 22.0);
    let facts = facts(episode, entry);
    paint_line(painter, at, &facts, theme::sans(13.0), muted, width);

    context_menu(&response).show(|ui| {
        if menu_item(ui, Icon::Info, "Anime page") {
            cx.open(Route::Anime(media.id));
        }
        menu_line(ui);
        status_menu(ui, cx, media, entry);
    });
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        cx.open(Route::Anime(media.id));
    }
}

/// What airs and where it stands on the list.
fn facts(episode: &AiringEpisode, entry: Option<&ListEntry>) -> String {
    let media = episode.media.as_ref();
    let number = match media.and_then(|m| m.episodes) {
        Some(total) if total > 0 => format!("Episode {} / {total}", episode.episode),
        _ => format!("Episode {}", episode.episode),
    };
    let format = media.map(|m| format_name(&m.format));
    let status = entry.map(|e| e.status.label(MediaKind::Anime).to_owned());
    let facts = [Some(number), format, status].into_iter().flatten();
    let facts: Vec<String> = facts.filter(|fact| !fact.is_empty()).collect();
    facts.join(" · ")
}
