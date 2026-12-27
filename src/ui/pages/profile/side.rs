//! Next to the activity: what's being watched, what was finished last, and
//! the genres there's most of.

use egui::{CursorIcon, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};

use crate::anilist::{ListEntry, MediaKind, Profile, Status};
use crate::ui::cards::status_menu;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    context_menu, inside, noted_heading, paint_in_line, paint_picture, progress_line,
};
use crate::util::format::{count, thousands};

/// How many of each there are here.
const SHOWN: usize = 6;
/// Between its parts, and below their titles.
const BETWEEN: f32 = 32.0;
const BELOW_TITLE: f32 = 12.0;

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
    if profile.is_own {
        let list = cx.backend.anilist.list();
        watching(ui, cx, &list.watching());
        completed(ui, cx, &list.completed());
    }
    genres(ui, cx, profile);
}

fn watching(ui: &mut Ui, cx: &mut Cx<'_>, entries: &[&ListEntry]) {
    if entries.is_empty() {
        return;
    }
    noted_heading(ui, "Watching now", "");
    ui.add_space(BELOW_TITLE);
    for entry in entries.iter().take(SHOWN) {
        let total = entry.media.episodes.unwrap_or(0);
        let facts = match total {
            0 => format!("Episode {}", entry.progress),
            total => format!("Episode {} of {total}", entry.progress),
        };
        let share = (total > 0).then(|| entry.progress as f32 / total as f32);
        entry_row(ui, cx, entry, &facts, share);
    }
    ui.add_space(BETWEEN - BETWEEN_ROWS);
}

fn completed(ui: &mut Ui, cx: &mut Cx<'_>, entries: &[&ListEntry]) {
    if entries.is_empty() {
        return;
    }
    completed_title(ui, cx, entries.len());
    ui.add_space(BELOW_TITLE);
    for entry in entries.iter().take(SHOWN) {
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
        let facts = if facts.is_empty() {
            "Completed".to_owned()
        } else {
            facts.join(" · ")
        };
        entry_row(ui, cx, entry, &facts, None);
    }
    ui.add_space(BETWEEN - BETWEEN_ROWS);
}

/// The title with how many there are, and the way to all of them.
fn completed_title(ui: &mut Ui, cx: &mut Cx<'_>, count: usize) {
    const HEIGHT: f32 = 28.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let (font, width) = (theme::bold(20.0), size.x);
    let title = paint_in_line(
        painter,
        rect.min,
        HEIGHT,
        "Completed",
        font,
        theme.text,
        width,
    );
    let at = pos2(title.right() + 9.0, rect.top() + 8.0);
    let (number, font) = (thousands(count as i64), theme::medium(12.0));
    paint_in_line(painter, at, 17.0, &number, font, theme.faint, width);

    let font = theme::medium(13.0);
    let word = painter.layout_no_wrap("See all".to_owned(), font, theme.muted);
    // It's as far to the right as the rest: what's around it goes past that.
    let wide = vec2(word.size().x + 20.0, 19.5);
    let at = pos2(rect.right() + 10.0 - wide.x, rect.top() + 7.0);
    let place = Rect::from_min_size(at, wide);
    let link = inside(ui, "all", place, |ui| {
        ui.allocate_exact_size(wide, Sense::click()).1
    });
    link.widget_info(|| WidgetInfo::labeled(Role::Link, true, "See all"));
    let hover = ui.ctx().animate_bool(link.id, link.hovered());
    let painter = ui.painter();
    painter.rect_filled(place, theme::RADIUS, theme.ink(0.08 * hover));
    let color = theme.muted.lerp_to_gamma(theme.text, hover);
    let at = place.center() - word.size() / 2.0;
    painter.galley_with_override_text_color(at, word, color);
    if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        cx.open(Route::List(MediaKind::Anime, Status::Completed));
    }
}

const BETWEEN_ROWS: f32 = 4.0;

fn entry_row(ui: &mut Ui, cx: &mut Cx<'_>, entry: &ListEntry, facts: &str, share: Option<f32>) {
    const EDGE: f32 = 6.0;
    const TITLE: f32 = 20.25;
    const FACTS: f32 = 16.5;
    const LINE: f32 = 4.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 56.0 + 2.0 * EDGE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.add_space(BETWEEN_ROWS);
    let title = cx.title(&entry.media);
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, title));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, theme.ink(0.05 * hover));
    let cover = Rect::from_min_size(rect.min + vec2(EDGE, EDGE), vec2(40.0, 56.0));
    painter.rect_filled(cover, 6.0, theme.surface);

    let height = TITLE + FACTS + share.map_or(0.0, |_| EDGE + LINE);
    let mut at = pos2(cover.right() + 12.0, rect.center().y - height / 2.0);
    let width = rect.right() - EDGE - at.x;
    let font = theme::medium(13.5);
    paint_in_line(painter, at, TITLE, title, font, theme.text, width);
    at.y += TITLE;
    let font = theme::mono(11.0);
    paint_in_line(painter, at, FACTS, facts, font, theme.muted, width);
    at.y += FACTS + EDGE;
    if let Some(share) = share {
        let line = Rect::from_min_size(at, vec2(width, LINE));
        progress_line(painter, line, share);
    }
    paint_picture(ui, cx.images, entry.media.cover(), cover, 6.0, 1.0);
    if response.clicked() {
        cx.open_media(&entry.media);
    }
    context_menu(&response).show(|ui| status_menu(ui, cx, &entry.media, Some(entry)));
}

fn genres(ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
    const ROW: f32 = 19.5;
    const NAME: f32 = 96.0;
    const NUMBER: f32 = 32.0;
    const GAP: f32 = 12.0;
    const LINE: f32 = 8.0;
    let genres = &profile.statistics.anime.genres;
    let Some(most) = genres.iter().map(|g| g.count).max().filter(|n| *n > 0) else {
        return;
    };
    let theme = Theme::of(ui.ctx());
    noted_heading(ui, "Top genres", "");
    ui.add_space(BELOW_TITLE);
    for genre in genres {
        let size = vec2(ui.available_width(), ROW);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        ui.add_space(8.0);
        response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &genre.genre));
        let hover = ui.ctx().animate_bool(response.id, response.hovered());
        let color = theme.muted.lerp_to_gamma(theme.text, hover);
        let painter = ui.painter();
        let font = theme::sans(13.0);
        paint_in_line(painter, rect.min, ROW, &genre.genre, font, color, NAME);
        let line = Rect::from_min_max(
            pos2(rect.left() + NAME + GAP, rect.center().y - LINE / 2.0),
            pos2(rect.right() - NUMBER - GAP, rect.center().y + LINE / 2.0),
        );
        painter.rect_filled(line, LINE / 2.0, theme.ink(0.06));
        let share = genre.count as f32 / most as f32;
        let done = line.with_max_x(line.left() + line.width() * share);
        painter.rect_filled(done, LINE / 2.0, theme.accent.gamma_multiply(0.8));
        let (number, font) = (genre.count.to_string(), theme::sans(13.0));
        let wide = painter.layout_no_wrap(number.clone(), font.clone(), theme.muted);
        let at = pos2(rect.right() - wide.size().x, rect.top());
        paint_in_line(painter, at, ROW, &number, font, theme.muted, NUMBER);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            cx.open(Route::Genre(MediaKind::Anime, genre.genre.clone()));
        }
    }
}
