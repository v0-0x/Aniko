//! The library as rows, with what's on the disk.

use std::collections::HashSet;

use egui::{CursorIcon, Popup, Rect, RichText, Sense, pos2, vec2};
use lucide_icons::Icon;

use super::open;
use crate::anilist::{MediaId, MediaKind};
use crate::library::{Kind, LocalFile};
use crate::player::Play;
use crate::shelf::Shelved;
use crate::ui::cards::format_name;
use crate::ui::cx::{Cx, Route};
use crate::ui::library_menu::files_menu;
use crate::ui::pages::media_head::set_progress;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, icon_button, list_row, menu_item, paint_line, paint_picture,
};
use crate::util::format::{ago, count, file_size, ranges};

const HEIGHT: f32 = 100.0;

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>, anime: &Shelved, opened: &mut HashSet<MediaId>) {
    let id = anime.media.id;
    let mut is_open = opened.contains(&id);
    ui.push_id(id, |ui| {
        let mut toggles = false;
        let (row, rect) = list_row(ui, HEIGHT, 210.0, |ui| {
            let (symbol, label) = files_word(is_open);
            toggles = icon_button(ui, symbol, label).clicked();
            let is_here = !anime.dir.as_os_str().is_empty();
            if is_here && icon_button(ui, Icon::FolderOpen, "Open folder").clicked() {
                open(cx, &anime.dir);
            }
            if let Some(next) = &anime.next {
                let label = match anime.media.is_movie() {
                    true => "Play".to_owned(),
                    false => format!("Ep {}", next.episode),
                };
                if button(ui, Look::Word, Some(Icon::Play), &label).clicked() {
                    cx.play(Play::File(next.path.clone()));
                }
            }
        });
        if ui.is_rect_visible(rect) {
            words(ui, cx, anime, rect);
        }
        let row = row.on_hover_cursor(CursorIcon::PointingHand);
        Popup::context_menu(&row).show(|ui| {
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
            let (symbol, label) = files_word(is_open);
            toggles |= menu_item(ui, symbol, label);
            files_menu(ui, cx, id);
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
            for file in &anime.files {
                file_row(ui, cx, anime, file);
            }
            if anime.dir.as_os_str().is_empty() {
                ui.add_space(14.0);
                return;
            }
            let dir = RichText::new(anime.dir.to_string_lossy()).size(12.0);
            ui.add_space(6.0);
            ui.label(dir.color(Theme::of(ui.ctx()).faint));
            ui.add_space(14.0);
        }
    });
}

fn files_word(is_open: bool) -> (Icon, &'static str) {
    match is_open {
        true => (Icon::ChevronUp, "Hide the files"),
        false => (Icon::ChevronDown, "Show the files"),
    }
}

/// The cover, what the anime is, and what there is of it.
fn words(ui: &egui::Ui, cx: &mut Cx<'_>, anime: &Shelved, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let media = &anime.media;
    let size = vec2(54.0, 80.0);
    let cover = Rect::from_min_size(rect.left_center() - vec2(0.0, size.y / 2.0), size);
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);

    let painter = ui.painter();
    let at = pos2(cover.right() + 16.0, rect.center().y - 33.0);
    let width = rect.right() - at.x;
    let title = cx.title(media);
    paint_line(painter, at, title, theme::medium(15.0), theme.text, width);
    let at = at + vec2(0.0, 24.0);
    let font = theme::sans(13.0);
    paint_line(painter, at, &about(anime), font.clone(), theme.muted, width);
    let at = at + vec2(0.0, 21.0);
    let there = on_disk(anime);
    paint_line(painter, at, &there, font, theme.muted, width);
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
                facts.push(format!("{} of {total} watched", entry.progress));
            }
        }
        None => facts.push("Not on your list".to_owned()),
    }
    facts.join(" · ")
}

fn on_disk(anime: &Shelved) -> String {
    let total = anime.media.total_episodes();
    let mut facts = vec![if anime.media.is_movie() {
        "Movie".to_owned()
    } else if anime.episodes.is_empty() {
        "No episodes".to_owned()
    } else {
        let mut text = format!("Ep {}", ranges(&anime.episodes));
        if total > 0 {
            text += &format!(" ({} of {total})", anime.episodes.len());
        }
        text
    }];
    if anime.unwatched > 0 {
        facts.push(format!("{} unwatched", anime.unwatched));
    }
    let is_other = |f: &&LocalFile| f.kind != Kind::Main;
    let others = anime.files.iter().filter(is_other).count();
    if others > 0 {
        facts.push(count(others, "extra"));
    }
    facts.extend(anime.resolutions.iter().take(2).cloned());
    facts.extend(anime.groups.iter().take(2).cloned());
    facts.push(file_size(anime.size));
    facts.push(format!("added {}", ago(anime.added)));
    facts.join(" · ")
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
    let size = vec2(ui.available_width(), 34.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if !ui.is_rect_visible(rect) {
        return;
    }
    let end = rect.with_min_x(rect.right() - 40.0);
    let middle = rect.with_max_x(end.left());
    let row = ui.interact(middle, ui.scope_id().with(&file.path), Sense::click());
    let row = row.on_hover_cursor(CursorIcon::PointingHand);
    let painter = ui.painter();
    if row.hovered() {
        painter.rect_filled(middle, theme::RADIUS, theme.ink(0.06));
    }
    let color = if is_watched { theme.faint } else { theme.text };
    let number = match file.kind {
        Kind::Main if anime.media.is_movie() => "Movie".to_owned(),
        Kind::Main => format!("Ep {}", file.episode),
        Kind::Special => "Special".to_owned(),
        Kind::Extra => "Extra".to_owned(),
    };
    let at = middle.left_top() + vec2(70.0, 8.0);
    paint_line(painter, at, &number, theme::medium(13.0), color, 70.0);
    let host = file.host.as_ref().map(|host| format!("on {}", host.name));
    let facts = [
        host.unwrap_or_default(),
        file.parsed.resolution.clone(),
        file_size(file.size),
    ];
    let facts = facts.into_iter().filter(|f| !f.is_empty());
    let facts = facts.collect::<Vec<_>>().join(" · ");
    let facts = painter.layout_no_wrap(facts, theme::sans(12.5), theme.faint);
    let end_at = middle.right() - facts.size().x - 10.0;
    painter.galley(pos2(end_at, at.y), facts, theme.faint);
    let at = at + vec2(80.0, 0.0);
    let (font, width) = (theme::sans(13.0), end_at - at.x - 14.0);
    paint_line(painter, at, &file.name(), font, color, width);
    if is_episode {
        let symbol = if is_watched {
            Icon::CheckCheck
        } else {
            Icon::Check
        };
        let builder = egui::UiBuilder::new().max_rect(end);
        let clicked = ui.scope_builder(builder, |ui| icon_button(ui, symbol, label).clicked());
        if clicked.inner {
            mark(cx);
        }
    }
    if row.clicked() {
        cx.play(Play::File(file.path.clone()));
    }
    Popup::context_menu(&row).show(|ui| {
        if menu_item(ui, Icon::Play, "Play") {
            cx.play(Play::File(file.path.clone()));
        }
        if is_episode && menu_item(ui, Icon::CheckCheck, label) {
            mark(cx);
        }
    });
}
