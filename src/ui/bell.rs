//! The bell in the bar: what's new, and what happened.

use egui::{Align2, Popup, PopupCloseBehavior, Rect, ScrollArea, Sense, Ui, vec2};
use lucide_icons::Icon;

use super::cx::{Cx, Route};
use super::theme::{self, BAD, Theme};
use super::widgets::{Look, button, icon_button, paint_line, paint_picture, tabs};
use crate::anilist::MediaKind;
use crate::notifications::{self, AllNews, News};
use crate::util::format::ago;

const WIDTH: f32 = 400.0;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Tab {
    #[default]
    Shows,
    System,
}

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>) {
    let bell = icon_button(ui, Icon::Bell, "Notifications");
    let Some(news) = cx.mine.map(|mine| &mine.news) else {
        return;
    };
    let new = news.new_shows + news.new_system;
    if new > 0 {
        let theme = Theme::of(ui.ctx());
        let center = bell.rect.right_top() + vec2(-6.0, 7.0);
        let count = if new > 9 {
            "9+".to_owned()
        } else {
            new.to_string()
        };
        let font = theme::bold(10.0);
        let painter = ui.painter();
        let count = painter.layout_no_wrap(count, font, theme.on_accent);
        let size = vec2((count.size().x + 8.0).max(15.0), 15.0);
        let ground = Rect::from_center_size(center, size);
        painter.rect_filled(ground, 8.0, theme.accent);
        let at = Align2::CENTER_CENTER.anchor_size(center, count.size()).min;
        painter.galley(at, count, theme.on_accent);
    }
    let id = bell.id.with("tab");
    let opens = bell.clicked();
    let shown = Popup::menu(&bell)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_width(WIDTH);
            let first = if news.new_shows == 0 && news.new_system > 0 {
                Tab::System
            } else {
                Tab::Shows
            };
            let saved = ui.data(|d| d.get_temp::<Tab>(id)).filter(|_| !opens);
            let mut tab = saved.unwrap_or(first);
            let new = |n: usize| (n > 0).then_some(n);
            let options = [
                (Tab::Shows, "Shows", new(news.new_shows)),
                (Tab::System, "System", new(news.new_system)),
            ];
            tabs(ui, &mut tab, &options);
            ui.data_mut(|d| d.insert_temp(id, tab));
            list(ui, cx, news, tab);
            tab
        });
    // What was looked at isn't new once it's closed.
    if let Some(shown) = shown
        && shown.response.should_close()
    {
        let is_shows = shown.inner == Tab::Shows;
        let (shows, system) = (
            is_shows && news.new_shows > 0,
            !is_shows && news.new_system > 0,
        );
        if shows || system {
            notifications::mark_seen(cx.backend, shows, system);
        }
    }
}

fn list(ui: &mut Ui, cx: &mut Cx<'_>, news: &AllNews, tab: Tab) {
    let (items, nothing) = match tab {
        Tab::Shows => (&news.shows, "No new episodes or chapters this week."),
        Tab::System => (&news.system, "Nothing happened yet."),
    };
    if items.is_empty() {
        let theme = Theme::of(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 90.0), Sense::hover());
        let (at, font) = (rect.center(), theme::sans(13.0));
        ui.painter()
            .text(at, Align2::CENTER_CENTER, nothing, font, theme.muted);
        return;
    }
    let area = ScrollArea::vertical().max_height(460.0);
    area.min_scrolled_height(460.0).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for item in items {
            row(ui, cx, item);
        }
    });
    if tab == Tab::System && button(ui, Look::Word, Some(Icon::Trash2), "Clear").clicked() {
        notifications::clear_system(cx.backend);
    }
}

fn row(ui: &mut Ui, cx: &mut Cx<'_>, news: &News) {
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(WIDTH, 68.0), Sense::click());
    if response.hovered() && news.media.is_some() {
        let ground = theme.ink(0.08);
        ui.painter().rect_filled(rect, theme::RADIUS, ground);
    }
    let mut at = rect.min + vec2(8.0, 16.0);
    if !news.image.is_empty() {
        let cover = Rect::from_min_size(rect.min + vec2(8.0, 7.0), vec2(38.0, 54.0));
        ui.painter().rect_filled(cover, 4.0, theme.surface);
        paint_picture(ui, cx.images, &news.image, cover, 4.0, 1.0);
        at.x = cover.right() + 12.0;
    }
    let width = rect.right() - at.x - 8.0;
    let painter = ui.painter();
    let font = theme::medium(13.5);
    paint_line(painter, at, &news.title, font, theme.text, width);
    let text = format!("{} · {}", news.text, ago(news.at));
    let color = if news.is_bad { BAD } else { theme.muted };
    let at = at + vec2(0.0, 20.0);
    paint_line(painter, at, &text, theme::sans(12.5), color, width);
    let response = response.on_hover_text(&news.text);
    if let Some((kind, id)) = news.media.filter(|_| response.clicked()) {
        cx.open(match kind {
            MediaKind::Anime => Route::Anime(id),
            MediaKind::Manga => Route::MangaEntry(id),
        });
        ui.close();
    }
}
