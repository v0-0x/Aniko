//! The bell in the bar: what's new, and what happened.

use egui::{Align, Align2, Layout, Margin, PopupCloseBehavior, Rect, Sense, Ui, vec2};
use lucide_icons::Icon;

use super::cx::{Cx, Route, Section};
use super::theme::{self, Theme};
use super::widgets::{
    Button, Hint, Size, bar_button, chips, fit_text, inside, menu, paint_icon, paint_line,
    paint_picture, scrolled_at,
};
use crate::anilist::MediaKind;
use crate::notifications::{self, AllNews, List, News, Topic};
use crate::util::format::short_ago;

const WIDTH: f32 = 358.0;

/// What's kept while it's open.
#[derive(Debug, Clone, Copy, Default)]
struct Open {
    list: List,
    /// Up to when each list was seen before it was shown: what's newer stays
    /// marked.
    seen: [Option<i64>; 2],
}

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>) {
    let bell = bar_button(ui, Icon::Bell, "Notifications", true);
    let Some(news) = cx.mine.map(|mine| &mine.news) else {
        return;
    };
    let counts = [List::Shows, List::System].map(|list| news.new_count(list));
    paint_count(ui, bell.rect, counts.iter().sum());
    let id = bell.id.with("open");
    if bell.clicked() {
        // At what's new, else where it was.
        let before: Open = ui.data(|d| d.get_temp(id)).unwrap_or_default();
        let list = match counts {
            [0, 0] => before.list,
            [0, _] => List::System,
            _ => List::Shows,
        };
        let open = Open {
            list,
            seen: [None; 2],
        };
        ui.data_mut(|d| d.insert_temp(id, open));
    }
    menu(&bell)
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
        .gap(8.0)
        .style(|style: &mut egui::Style| {
            style.spacing.menu_margin = Margin::same(1);
            style.spacing.item_spacing = egui::Vec2::ZERO;
        })
        .show(|ui| {
            ui.set_width(WIDTH);
            let mut open: Open = ui.data(|d| d.get_temp(id)).unwrap_or_default();
            let new = counts.map(|n| (n > 0).then_some(n));
            let options = [
                (List::Shows, "Shows", new[0]),
                (List::System, "System", new[1]),
            ];
            let size = vec2(WIDTH, 44.0);
            let (head, _) = ui.allocate_exact_size(size, Sense::hover());
            let line = Theme::of(ui.ctx()).line();
            ui.painter().hline(head.x_range(), head.bottom(), line);
            inside(ui, "head", head.shrink2(vec2(8.0, 6.0)), |ui| {
                ui.horizontal(|ui| {
                    chips(ui, &mut open.list, &options);
                    let can_clear = open.list == List::System && !news.of(open.list).is_empty();
                    let end = Layout::right_to_left(Align::Center);
                    ui.with_layout(end, |ui| {
                        let clear = Button::new("Clear").size(Size::Small);
                        if can_clear && clear.show(ui).clicked() {
                            notifications::clear_system(cx.backend);
                        }
                    });
                });
            });
            let before = &mut open.seen[open.list as usize];
            let seen = *before.get_or_insert(news.seen(open.list));
            // The latest comes first.
            if let Some(latest) = news.of(open.list).first()
                && latest.at > news.seen(open.list)
            {
                notifications::mark_seen(cx.backend, open.list, latest.at);
            }
            ui.data_mut(|d| d.insert_temp(id, open));
            show_list(ui, cx, news, open.list, seen);
        });
}

/// How much is new, at the bell's corner.
fn paint_count(ui: &Ui, bell: Rect, new: usize) {
    if new == 0 {
        return;
    }
    let theme = Theme::of(ui.ctx());
    let center = bell.right_top() + vec2(-6.0, 6.0);
    let count = match new {
        1..=9 => new.to_string(),
        _ => "9+".to_owned(),
    };
    let painter = ui.painter();
    let count = painter.layout_no_wrap(count, theme::bold(10.0), theme.on_accent);
    let size = vec2((count.size().x + 8.0).max(16.0), 16.0);
    let ground = Rect::from_center_size(center, size);
    painter.rect_filled(ground, 8.0, theme.accent);
    let at = Align2::CENTER_CENTER.anchor_size(center, count.size()).min;
    painter.galley(at, count, theme.on_accent);
}

fn show_list(ui: &mut Ui, cx: &mut Cx<'_>, news: &AllNews, list: List, seen: i64) {
    let items = news.of(list);
    if items.is_empty() {
        let theme = Theme::of(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(WIDTH, 68.0), Sense::hover());
        let at = rect.left_center() + vec2(16.0, 0.0);
        let font = theme::sans(13.0);
        ui.painter()
            .text(at, Align2::LEFT_CENTER, "Nothing new", font, theme.muted);
        return;
    }
    let height = ui.ctx().content_rect().height() * 0.7 - 46.0;
    scrolled_at(height).show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for item in items {
            row(ui, cx, item, item.at > seen);
        }
    });
}

/// What stands for it where it has no picture.
fn icon_of(topic: Topic) -> Icon {
    match topic {
        Topic::Show => Icon::Info,
        Topic::Downloaded => Icon::Download,
        Topic::Scan => Icon::FolderSearch,
        Topic::AutoDownload => Icon::Rss,
        Topic::Update => Icon::RefreshCw,
        Topic::Waiting => Icon::CloudOff,
        Topic::DownloadFailed | Topic::ScanFailed | Topic::Error => Icon::TriangleAlert,
    }
}

/// The page it leads to.
fn route_of(news: &News) -> Option<Route> {
    match news.topic {
        Topic::DownloadFailed => Some(Route::Downloads),
        Topic::Scan | Topic::ScanFailed => Some(Route::Library),
        Topic::AutoDownload => Some(Route::AutoDownloader),
        Topic::Update => Some(Route::SettingsAt(Section::Updates)),
        Topic::Waiting | Topic::Error => None,
        Topic::Show | Topic::Downloaded => {
            let (kind, id) = news.media?;
            Some(match kind {
                MediaKind::Anime => Route::Anime(id),
                MediaKind::Manga => Route::MangaEntry(id),
            })
        }
    }
}

fn row(ui: &mut Ui, cx: &mut Cx<'_>, news: &News, is_new: bool) {
    const TIME: f32 = 60.0;
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(vec2(WIDTH, 69.0), Sense::click());
    let route = route_of(news);
    if (response.hovered() || response.has_focus()) && route.is_some() {
        ui.painter().rect_filled(rect, 0.0, theme.surface);
    }
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), theme.line());
    let picture = Rect::from_min_size(rect.min + vec2(12.0, 10.0), vec2(34.0, 48.0));
    ui.painter().rect_filled(picture, 4.0, theme.surface);
    let icon = icon_of(news.topic);
    let is_bad = news.topic.is_bad();
    if news.image.is_empty() {
        let color = if is_bad { theme.bad() } else { theme.muted };
        paint_icon(ui.painter(), picture.center(), icon, 16.0, color);
    } else {
        paint_picture(ui, cx.images, &news.image, picture, 4.0, 1.0);
    }
    let at = picture.right_top() + vec2(12.0, 2.0);
    let width = rect.right() - at.x - TIME;
    let painter = ui.painter();
    let font = theme::medium(13.0);
    paint_line(painter, at, &news.title, font, theme.text, width);
    let color = if is_bad { theme.bad() } else { theme.muted };
    let text = fit_text(painter, &news.text, theme::sans(12.0), color, width, 2);
    painter.galley(at + vec2(0.0, 20.0), text, color);
    let end = rect.right_top() + vec2(-12.0, 13.0);
    let time = painter.text(
        end,
        Align2::RIGHT_TOP,
        short_ago(news.at),
        theme::medium(12.0),
        theme.faint,
    );
    if is_new {
        let dot = time.left_center() - vec2(9.0, 0.0);
        painter.circle_filled(dot, 3.0, theme.accent);
    }
    let response = response.hint(&news.text);
    if response.clicked()
        && let Some(route) = route
    {
        cx.open(route);
        ui.close();
    }
}
