//! Next to the activity: what's being watched, what was finished last, and
//! the genres there's most of.

use std::cmp::Reverse;

use egui::{CursorIcon, Popup, Rect, RichText, Role, Sense, Ui, WidgetInfo, pos2, vec2};

use crate::anilist::{ListEntry, MediaKind, Profile, Status};
use crate::ui::cards::status_menu;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, RADIUS, Theme};
use crate::ui::widgets::{heading, link, name_and_facts, paint_line, paint_picture, progress_line};
use crate::util::format::count;

/// How many of each there are here.
const SHOWN: usize = 6;

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
    if profile.is_own {
        let list = cx.backend.anilist.list();
        watching(ui, cx, list.entries().iter());
        completed(ui, cx, list.entries().iter());
    }
    genres(ui, cx, profile);
}

fn watching<'a>(ui: &mut Ui, cx: &mut Cx<'_>, list: impl Iterator<Item = &'a ListEntry>) {
    let mut entries: Vec<_> = list.filter(|e| e.status.is_watching()).collect();
    if entries.is_empty() {
        return;
    }
    entries.sort_by_key(|e| Reverse(e.updated_at));
    heading(ui, "Watching now", None);
    for entry in entries.into_iter().take(SHOWN) {
        let total = entry.media.episodes.unwrap_or(0);
        let facts = match total {
            0 => format!("Episode {}", entry.progress),
            total => format!("Episode {} of {total}", entry.progress),
        };
        let share = (total > 0).then(|| entry.progress as f32 / total as f32);
        entry_row(ui, cx, entry, &facts, share);
    }
    ui.add_space(24.0);
}

fn completed<'a>(ui: &mut Ui, cx: &mut Cx<'_>, list: impl Iterator<Item = &'a ListEntry>) {
    let mut entries: Vec<_> = list.filter(|e| e.status == Status::Completed).collect();
    if entries.is_empty() {
        return;
    }
    entries.sort_by_key(|e| Reverse(e.finished_at()));
    heading(ui, "Completed", Some(entries.len()));
    for entry in entries.into_iter().take(SHOWN) {
        let episodes = entry.media.episodes.filter(|n| *n > 0);
        let facts = [
            entry
                .completed_at
                .short()
                .map(|date| format!("Finished {date}")),
            episodes.map(|n| count(n as usize, "episode")),
            (entry.score > 0.0).then(|| format!("Scored {}", entry.score / 10.0)),
        ];
        let facts: Vec<String> = facts.into_iter().flatten().collect();
        entry_row(ui, cx, entry, &facts.join(" · "), None);
    }
    let color = Theme::of(ui.ctx()).muted;
    ui.add_space(4.0);
    if link(ui, RichText::new("See all").size(13.0).color(color)) {
        cx.open(Route::List(MediaKind::Anime, Status::Completed));
    }
    ui.add_space(24.0);
}

fn entry_row(ui: &mut Ui, cx: &mut Cx<'_>, entry: &ListEntry, facts: &str, share: Option<f32>) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 66.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let title = cx.title(&entry.media);
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, title));
    if response.hovered() || response.has_focus() {
        let ground = rect.expand2(vec2(6.0, 0.0));
        ui.painter().rect_filled(ground, RADIUS, theme.ink(0.05));
    }
    let cover = Rect::from_min_size(rect.min + vec2(0.0, 5.0), vec2(38.0, 56.0));
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    let words = rect.with_min_x(cover.right() + 12.0);
    name_and_facts(ui, words, title, facts, theme.muted);
    if let Some(share) = share {
        let line = Rect::from_min_max(pos2(words.left(), rect.bottom() - 9.0), rect.max);
        progress_line(ui.painter(), line.with_max_y(line.top() + 3.0), share);
    }
    paint_picture(ui, cx.images, entry.media.cover(), cover, 4.0, 1.0);
    if response.clicked() {
        cx.open_media(&entry.media);
    }
    Popup::context_menu(&response).show(|ui| status_menu(ui, cx, &entry.media, Some(entry)));
}

fn genres(ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
    let genres = &profile.statistics.anime.genres;
    let Some(most) = genres.iter().map(|g| g.count).max().filter(|n| *n > 0) else {
        return;
    };
    let theme = Theme::of(ui.ctx());
    heading(ui, "Top genres", None);
    for genre in genres {
        let size = vec2(ui.available_width(), 26.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &genre.genre));
        let color = if response.hovered() || response.has_focus() {
            theme.text
        } else {
            theme.muted
        };
        let painter = ui.painter();
        let at = pos2(rect.left(), rect.center().y - 8.0);
        paint_line(painter, at, &genre.genre, theme::sans(13.0), color, 96.0);
        let line = Rect::from_min_max(
            pos2(rect.left() + 108.0, rect.center().y - 3.0),
            pos2(rect.right() - 40.0, rect.center().y + 3.0),
        );
        progress_line(painter, line, genre.count as f32 / most as f32);
        let number = genre.count.to_string();
        let align = egui::Align2::RIGHT_CENTER;
        painter.text(rect.right_center(), align, number, theme::sans(12.5), color);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            cx.open(Route::Genre(MediaKind::Anime, genre.genre.clone()));
        }
    }
}
