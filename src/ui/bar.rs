//! The bar at the top: the pages, and what's about the app itself.

use std::sync::Arc;

use egui::{
    Align, Color32, CursorIcon, Direction, Galley, Layout, Rect, Response, Role, Sense, Shape, Ui,
    Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::brand;
use super::cx::{Cx, Route, ToolsTab};
use super::holiday;
use super::plugins;
use super::theme::{self, Theme};
use super::widgets::{
    BAR_HEIGHT, Button, Count, Item, Size, bar_button, menu, open_mark, page_margin, paint_icon,
};
use super::{account, bell, themes};
use crate::settings::Holiday;

/// The pages, the most used first: those that don't fit are under More.
const PAGES: [(Route, &str, Icon); 15] = [
    (Route::Home, "Home", Icon::House),
    (Route::Search, "Search", Icon::Search),
    (Route::Discover, "Discover", Icon::Compass),
    (Route::Library, "Local library", Icon::HardDrive),
    (Route::Lists, "My lists", Icon::ListChecks),
    (Route::Schedule, "Schedule", Icon::CalendarDays),
    (Route::Manga, "Manga", Icon::BookOpen),
    (Route::Downloads, "Downloads", Icon::Download),
    (Route::Torrents, "Torrents", Icon::Magnet),
    (Route::AutoDownloader, "Auto downloader", Icon::Rss),
    (
        Route::LibraryTools(ToolsTab::Unmatched),
        "Library tools",
        Icon::FolderSearch,
    ),
    (Route::Extensions, "Extensions", Icon::Puzzle),
    (Route::Playlists, "Playlists", Icon::ListVideo),
    (Route::Stats, "Stats", Icon::ChartColumn),
    (Route::Server, "Server", Icon::Server),
];

/// How many of them fit in a window this wide.
fn fitting(width: f32) -> usize {
    match width {
        1240.0.. => 8,
        1080.0.. => 6,
        860.0.. => 4,
        _ => 3,
    }
}

/// How many things a page has going on.
fn under_way(cx: &Cx<'_>, route: &Route) -> usize {
    match route {
        Route::Downloads => cx.backend.downloads.active_count(),
        Route::Torrents if cx.settings.torrent.show_active_count => {
            cx.backend.torrents.active_count()
        }
        Route::LibraryTools(_) => cx.backend.files().unmatched.len(),
        Route::Manga => cx.backend.manga_downloads.active_count(),
        _ => 0,
    }
}

/// The page of the bar a route belongs to.
fn section(route: &Route) -> &Route {
    match route {
        Route::MangaEntry(_) | Route::MangaReader(..) => &Route::Manga,
        Route::Genre(..) | Route::Find(_) | Route::SearchManga => &Route::Search,
        Route::List(..) => &Route::Lists,
        Route::Playlist(_) => &Route::Playlists,
        Route::Year(_) => &Route::Stats,
        Route::Marketplace => &Route::Extensions,
        Route::LibraryTools(_) => &Route::LibraryTools(ToolsTab::Unmatched),
        Route::SettingsAt(_) => &Route::Settings,
        route => route,
    }
}

pub struct Bar<'a> {
    pub route: &'a Route,
    pub can_go_back: bool,
    /// The page below was scrolled: the bar isn't see-through then.
    pub is_scrolled: bool,
    pub holiday: Holiday,
}

impl Bar<'_> {
    /// Says whether to go back a page.
    pub fn show(&self, ui: &mut Ui, cx: &mut Cx<'_>) -> bool {
        let rect = ui.max_rect().with_max_y(ui.max_rect().top() + BAR_HEIGHT);
        self.paint_ground(ui, rect);
        // What's on the page below isn't clicked through the bar.
        ui.interact(rect, ui.scope_id().with("bar"), Sense::click());
        let content = rect.shrink2(vec2(page_margin(ui.ctx()), 0.0));

        let mut back = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if self.brand(ui).clicked() {
                    cx.open(Route::Home);
                }
                let arrow = Button::icon(Icon::ArrowLeft, "Back").size(Size::Small);
                back = self.can_go_back && arrow.show(ui).clicked();
            });
        });
        let has_hub = cx.backend.sharing.has_hub();
        let pages: Vec<_> = PAGES
            .into_iter()
            .filter(|(route, ..)| match route {
                Route::Manga => cx.settings.manga.enabled,
                Route::Server => has_hub,
                _ => true,
            })
            .map(|(route, name, icon)| {
                let count = under_way(cx, &route);
                (route, name, icon, count)
            })
            .collect();
        // As wide as the icons were the last time: they come after the pages.
        let icons_id = ui.scope_id().with("icons");
        let icons: f32 = ui.data(|d| d.get_temp(icons_id)).unwrap_or(0.0);
        let room = content.with_min_x(content.left() + BRAND);
        let room = room.with_max_x(content.right() - icons);
        let widths = |shown: usize| {
            let (shown, more) = pages.split_at(shown);
            let hidden_count = more.iter().map(|(.., count)| count).sum();
            let links = shown
                .iter()
                .map(|(_, name, _, count)| link_width(ui, name, *count));
            links.sum::<f32>() + link_width(ui, "More", hidden_count) + MORE_MARK
        };
        let usual = fitting(rect.width());
        let fit = (0..=usual).rev().find(|n| widths(*n) <= room.width());
        let fit = fit.unwrap_or(0);
        let width = widths(fit);
        let (shown, more) = pages.split_at(fit);
        let hidden_count = more.iter().map(|(.., count)| count).sum();
        let left = (content.center().x - width / 2.0)
            .min(room.right() - width)
            .max(room.left());
        let middle = Rect::from_min_size(pos2(left, rect.top()), vec2(width, BAR_HEIGHT));
        ui.scope_builder(egui::UiBuilder::new().max_rect(middle), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let open = section(self.route);
                for (route, name, _, count) in shown {
                    let is_open = open == route;
                    let link = page_link(ui, name, *count, is_open, 0.0);
                    if link.clicked() && self.route != route {
                        cx.open(route.clone());
                    }
                }
                let is_open = more.iter().any(|(route, ..)| open == route);
                let link = page_link(ui, "More", hidden_count, is_open, MORE_MARK);
                let mark = link.rect.right_center() - vec2(12.0 + 7.0, 0.0);
                let color = Theme::of(ui.ctx()).ink(0.5);
                paint_icon(ui.painter(), mark, Icon::ChevronDown, 14.0, color);
                menu(&link).show(|ui| {
                    ui.set_min_width(214.0);
                    for (route, name, icon, count) in more {
                        let item = Item::new(name).with(*icon).count(*count).tall();
                        if item.show(ui) {
                            cx.open(route.clone());
                        }
                    }
                });
            });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                account::show(ui, cx);
                ui.add_space(4.0);
                let settings = bar_button(ui, Icon::Settings, "Settings", false);
                let is_open = section(self.route) == &Route::Settings;
                let mut mark = settings.clone();
                mark.rect = mark.rect.shrink2(vec2(12.0, 2.0));
                open_mark(ui, &mark, is_open, mark.rect.bottom());
                if settings.clicked() && !is_open {
                    cx.open(Route::Settings);
                }
                bell::show(ui, cx);
                themes::show(ui, cx);
                let now = content.right() - ui.min_rect().left();
                if now != icons {
                    ui.data_mut(|d| d.insert_temp(icons_id, now));
                    ui.ctx().request_repaint();
                }
                plugins::icons(ui, cx, self.route, middle.right());
            });
        });
        back
    }

    fn paint_ground(&self, ui: &Ui, rect: Rect) {
        let theme = Theme::of(ui.ctx());
        let painter = ui.painter();
        if self.is_scrolled {
            painter.rect_filled(rect, 0.0, theme.background);
            painter.hline(rect.x_range(), rect.bottom() - 0.5, theme.line());
        } else {
            // Half as strong in the middle, and nothing at its foot.
            let ground = [0.85, 0.45, 0.0].map(|part| theme.background.gamma_multiply(part));
            let middle = rect.center().y;
            let halves = [
                (rect.with_max_y(middle), [ground[0], ground[1]]),
                (rect.with_min_y(middle), [ground[1], ground[2]]),
            ];
            for (half, colors) in halves {
                painter.add(Shape::gradient_rect(half, Direction::TopDown, colors));
            }
        }
    }

    fn brand(&self, ui: &mut Ui) -> Response {
        let theme = Theme::of(ui.ctx());
        let name =
            ui.painter()
                .layout_no_wrap(brand::NAME.to_owned(), theme::bold(19.0), theme.text);
        let size = vec2(32.0 + 10.0 + name.size().x, 40.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Aniko home"));
        let center = rect.left_center() + vec2(16.0, 0.0);
        let logo = Rect::from_center_size(center, Vec2::splat(32.0));
        brand::paint_logo(ui.painter(), logo);
        holiday::icon::paint_on_logo(ui.painter(), logo, self.holiday);
        let at = rect.left_center() + vec2(42.0, -name.size().y / 2.0);
        ui.painter().galley(at, name, theme.text);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// Room for the name, and the arrow back.
const BRAND: f32 = 150.0;
/// Room for the arrow next to More.
const MORE_MARK: f32 = 18.0;

fn link_text(ui: &Ui, name: &str) -> Arc<Galley> {
    let font = theme::medium(14.0);
    ui.painter()
        .layout_no_wrap(name.to_owned(), font, Color32::PLACEHOLDER)
}

fn link_width(ui: &Ui, name: &str, count: usize) -> f32 {
    let count = Count::of(ui, count).map_or(0.0, |count| count.width() + 6.0);
    link_text(ui, name).size().x + count + 24.0
}

/// `room` is left free after the name.
fn page_link(ui: &mut Ui, name: &str, count: usize, is_open: bool, room: f32) -> Response {
    let theme = Theme::of(ui.ctx());
    let text = link_text(ui, name);
    let size = vec2(link_width(ui, name, count) + room, 40.0);
    let (space, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_open, name));
    let is_bright = is_open || response.hovered() || response.has_focus();
    let color = if is_bright {
        theme.text
    } else {
        theme.ink(0.65)
    };
    if let Some(count) = Count::of(ui, count) {
        let left = space.left() + 12.0 + text.size().x + 6.0;
        count.paint(ui, left, space.center().y);
    }
    ui.painter().galley(
        space.left_center() + vec2(12.0, -text.size().y / 2.0),
        text,
        color,
    );
    let mut word = response.clone();
    word.rect = space.shrink2(vec2(12.0, 0.0));
    open_mark(ui, &word, is_open, space.bottom() - 2.0);
    response.on_hover_cursor(CursorIcon::PointingHand)
}
