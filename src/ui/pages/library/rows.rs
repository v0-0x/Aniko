//! The library as rows, with what's on the disk.

use std::collections::HashSet;

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Color32, CursorIcon, Id, Rect, Role, Sense, Stroke, StrokeKind, Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::{ROUNDER, open};
use crate::anilist::{MediaId, MediaKind};
use crate::library::{Kind, LocalFile};
use crate::player::Play;
use crate::shelf::Shelved;
use crate::ui::cards::format_name;
use crate::ui::cx::{Cx, Route};
use crate::ui::library_menu::{files_menu, has_own_files};
use crate::ui::pages::media_head::set_progress;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Hint, Look, Size, context_menu, fit_text, list_row, menu_item, menu_line, paint_icon,
    paint_line, paint_picture, paint_solid,
};
use crate::util::format::{ago, count, file_size, ranges};

/// How high a row is, and one of a file.
const HEIGHT: f32 = 129.0;
const FILE: f32 = 44.0;

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>, anime: &Shelved, opened: &mut HashSet<MediaId>) {
    let id = anime.media.id;
    let mut is_open = opened.contains(&id);
    ui.push_id(id, |ui| {
        let mut toggles = false;
        let files_word = if is_open { "Hide files" } else { "Show files" };
        let (row, rect) = list_row(ui, HEIGHT, 180.0, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let small = |button: Button<'_>, ui: &mut egui::Ui| {
                let button = button.look(Look::Word).size(Size::Small).rounded(ROUNDER);
                button.show(ui).clicked()
            };
            let symbol = if is_open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            };
            toggles = small(Button::icon(symbol, files_word), ui);
            let is_here = !anime.dir.as_os_str().is_empty();
            if is_here && small(Button::icon(Icon::FolderOpen, "Open folder"), ui) {
                open(cx, &anime.dir);
            }
            if let Some(next) = &anime.next {
                let label = match anime.media.is_movie() {
                    true => "Play".to_owned(),
                    false => format!("Ep {}", next.episode),
                };
                if small(Button::new(&label).solid(Icon::Play), ui) {
                    cx.play(Play::File(next.path.clone()));
                }
            }
        });
        if ui.is_rect_visible(rect) {
            words(ui, cx, anime, rect.with_max_y(rect.bottom() - 1.0));
        }
        let row = row.on_hover_cursor(CursorIcon::PointingHand);
        context_menu(&row).show(|ui| {
            if let Some(next) = &anime.next {
                let label = match anime.media.is_movie() {
                    true => "Play".to_owned(),
                    false => format!("Play episode {}", next.episode),
                };
                if menu_item(ui, Icon::Play, &label) {
                    cx.play(Play::File(next.path.clone()));
                }
            }
            if menu_item(ui, Icon::Info, "Anime page") {
                cx.open(Route::Anime(id));
            }
            toggles |= menu_item(ui, Icon::List, files_word);
            if has_own_files(cx, id) {
                menu_line(ui);
                files_menu(ui, cx, id);
            }
        });
        if row.clicked() {
            cx.open(Route::Anime(id));
        }
        if toggles {
            is_open = !is_open;
            if !opened.remove(&id) {
                opened.insert(id);
            }
        }
        if is_open {
            files(ui, cx, anime);
        }
    });
}

/// An anime's files and where they are, below its row.
fn files(ui: &mut egui::Ui, cx: &mut Cx<'_>, anime: &Shelved) {
    let theme = Theme::of(ui.ctx());
    let line = ui.cursor().top() - 1.0;
    // The row's line belongs below them.
    let across = ui.max_rect().x_range();
    ui.painter().hline(across, line, (1.0, theme.background));
    for file in &anime.files {
        file_row(ui, cx, anime, file);
    }
    if !anime.dir.as_os_str().is_empty() {
        let size = vec2(ui.available_width(), 32.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let (painter, dir) = (ui.painter(), anime.dir.to_string_lossy());
        let at = rect.left_top() + vec2(8.0, 9.0);
        let font = theme::mono(11.0);
        paint_line(painter, at, &dir, font, theme.faint, rect.width() - 16.0);
    }
    ui.add_space(9.0);
    let bottom = ui.cursor().top() - 1.0;
    ui.painter().hline(across, bottom, theme.line());
}

/// The cover, what the anime is, and what there is of it.
fn words(ui: &egui::Ui, cx: &mut Cx<'_>, anime: &Shelved, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let media = &anime.media;
    let size = vec2(64.0, 96.0);
    let cover = Rect::from_min_size(rect.left_center() - vec2(0.0, size.y / 2.0), size);
    let painter = ui.painter();
    painter.rect_filled(cover, ROUNDER, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, ROUNDER, 1.0);
    let line = Stroke::new(1.0, theme.ink(0.1));
    painter.rect_stroke(cover, ROUNDER, line, StrokeKind::Outside);

    let at = pos2(cover.right() + 16.0, rect.center().y - 34.0);
    let width = rect.right() - at.x;
    let title = cx.title(media);
    paint_line(painter, at, title, theme::bold(15.0), theme.text, width);
    let at = at + vec2(0.0, 26.5);
    let font = theme::sans(13.0);
    paint_line(painter, at, &about(anime), font, theme.muted, width);
    let at = at + vec2(0.0, 25.5);
    let mut there = LayoutJob::default();
    for (part, color) in on_disk(anime, theme) {
        there.append(&part, 0.0, TextFormat::simple(theme::sans(13.0), color));
    }
    there.wrap = TextWrapping::truncate_at_width(width);
    painter.galley(at, painter.layout_job(there), theme.faint);
}

fn about(anime: &Shelved) -> String {
    let media = &anime.media;
    let total = media.total_episodes();
    let mut facts = vec![format_name(&media.format)];
    facts.extend(media.year().map(|year| year.to_string()));
    match &anime.entry {
        Some(entry) => {
            facts.push(entry.status.label(MediaKind::Anime).to_owned());
            if total > 0 && !media.is_movie() {
                facts.push(format!("watched {}/{total}", entry.progress));
            }
        }
        None => facts.push("Not on your list".to_owned()),
    }
    facts.join(" · ")
}

/// The episodes there are, how many of them are new, and the rest faintly.
fn on_disk(anime: &Shelved, theme: Theme) -> [(String, Color32); 3] {
    let total = anime.media.total_episodes();
    let episodes = if anime.media.is_movie() {
        "Movie".to_owned()
    } else {
        let mut text = format!("Ep {}", ranges(&anime.episodes));
        if total > 0 {
            text += &format!(" ({}/{total})", anime.episodes.len());
        }
        text
    };
    let unwatched = match anime.unwatched {
        0 => String::new(),
        n => format!(" · {n} unwatched"),
    };
    let is_other = |f: &&LocalFile| f.kind != Kind::Main;
    let others = anime.files.iter().filter(is_other).count();
    let mut facts = Vec::new();
    if others > 0 {
        facts.push(format!("+{}", count(others, "extra")));
    }
    facts.extend(anime.resolutions.iter().take(2).cloned());
    facts.extend(anime.groups.iter().take(2).cloned());
    facts.push(file_size(anime.size));
    facts.push(format!("added {}", ago(anime.added)));
    let facts = facts.iter().map(|fact| format!(" · {fact}")).collect();
    [
        (episodes, theme.ink(0.85)),
        (unwatched, theme.accent_word()),
        (facts, theme.faint),
    ]
}

/// One of an anime's files, to play or to mark as watched.
fn file_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, anime: &Shelved, file: &LocalFile) {
    let theme = Theme::of(ui.ctx());
    let is_watched = anime.is_watched(file);
    let is_episode = file.kind == Kind::Main;
    let id = anime.media.id;
    let mark = |cx: &mut Cx<'_>| match is_watched {
        true => set_progress(cx, id, file.episode - 1),
        false => cx.backend.mark_watched(id, file.episode),
    };
    let label = match is_watched {
        true => "Mark as unwatched",
        false => "Mark as watched",
    };
    let size = vec2(ui.available_width(), FILE);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let row = ui.interact(rect, ui.scope_id().with(&file.path), Sense::click());
    let row = row.on_hover_cursor(CursorIcon::PointingHand);
    let is_lit = ui.rect_contains_pointer(rect);
    let painter = ui.painter();
    if is_lit {
        painter.rect_filled(rect, 0.0, theme.ink(0.04));
    }
    let middle = rect.center().y;
    let play = pos2(rect.left() + 23.0, middle);
    let color = if is_lit { theme.text } else { theme.muted };
    paint_solid(painter, play, Icon::Play, 12.0, color);
    let number = match file.kind {
        Kind::Main if anime.media.is_movie() => "Movie".to_owned(),
        Kind::Main => format!("Ep {}", file.episode),
        Kind::Special => "Special".to_owned(),
        Kind::Extra => "NC".to_owned(),
    };
    let faint = |strength: f32| match is_watched {
        true => theme.faint,
        false => theme.ink(strength),
    };
    let at = pos2(rect.left() + 48.0, middle - 8.5);
    paint_line(painter, at, &number, theme::bold(14.0), faint(1.0), 64.0);

    let small = |end: f32, text: &str| {
        let text = fit_text(painter, text, theme::sans(12.0), theme.faint, 200.0, 1);
        let at = pos2(end - text.size().x, middle - text.size().y / 2.0);
        painter.galley(at, text, theme.faint);
        at.x
    };
    let mut end = rect.right() - 8.0;
    let check = Rect::from_center_size(pos2(end - 14.0, middle), Vec2::splat(28.0));
    if is_episode {
        end -= 40.0;
    }
    small(end, &file_size(file.size));
    end -= 92.0;
    let host = file.host.as_ref().map(|host| format!("on {}", host.name));
    for fact in [&file.parsed.resolution, &host.unwrap_or_default()] {
        if !fact.is_empty() {
            end = small(end, fact) - 12.0;
        }
    }
    let at = at + vec2(76.0, 0.0);
    let (font, width) = (theme::sans(14.0), end - at.x);
    paint_line(painter, at, &file.name(), font, faint(0.85), width);
    let checked = is_episode && {
        let id = row.id.with("watched");
        check_mark(ui, check, id, is_watched, label)
    };
    if checked {
        mark(cx);
    }
    if row.clicked() {
        cx.play(Play::File(file.path.clone()));
    }
    context_menu(&row).show(|ui| {
        if menu_item(ui, Icon::Play, "Play") {
            cx.play(Play::File(file.path.clone()));
        }
        if is_episode && menu_item(ui, Icon::CheckCheck, label) {
            mark(cx);
        }
    });
}

/// Whether an episode was watched, to change that.
fn check_mark(ui: &mut egui::Ui, rect: Rect, id: Id, is_watched: bool, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let mark = ui.interact(rect, id, Sense::click());
    mark.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, is_watched, label));
    let painter = ui.painter();
    if mark.hovered() {
        painter.circle_filled(rect.center(), 14.0, theme.ink(0.08));
    }
    let (symbol, color) = match is_watched {
        true => (Icon::CheckCheck, theme.good()),
        false if mark.hovered() => (Icon::Check, theme.text),
        false => (Icon::Check, theme.faint),
    };
    paint_icon(painter, rect.center(), symbol, 14.0, color);
    let mark = mark.hint(label).on_hover_cursor(CursorIcon::PointingHand);
    mark.clicked()
}
