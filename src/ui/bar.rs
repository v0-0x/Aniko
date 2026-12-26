//! The bar at the top: the pages, and what's about the app itself.

use std::sync::Arc;

use egui::{
    Align, Color32, CursorIcon, Direction, Galley, Image, Layout, Popup, Rect, Response, RichText,
    Role, Sense, Shape, TextureHandle, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::{Cx, Route};
use super::holiday;
use super::plugins;
use super::theme::{self, Theme};
use super::widgets::{BAR_HEIGHT, PAGE_MARGIN, icon_button, menu_item, open_mark, paint_icon};
use super::{account, bell, themes};
use crate::settings::Holiday;

/// The pages, the most used first: those that don't fit are under More.
const PAGES: [(Route, &str, Icon); 14] = [
    (Route::Home, "Home", Icon::House),
    (Route::Search, "Search", Icon::Search),
    (Route::Discover, "Discover", Icon::Compass),
    (Route::Library, "Library", Icon::HardDrive),
    (Route::Lists, "My lists", Icon::ListChecks),
    (Route::Schedule, "Schedule", Icon::CalendarDays),
    (Route::Manga, "Manga", Icon::BookOpen),
    (Route::Downloads, "Downloads", Icon::Download),
    (Route::Torrents, "Torrents", Icon::Magnet),
    (Route::AutoDownloader, "Auto downloader", Icon::Rss),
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
        Route::Library => cx.backend.files().unmatched.len(),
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
        Route::LibraryTools(_) => &Route::Library,
        Route::SettingsAt(_) => &Route::Settings,
        route => route,
    }
}

pub struct Bar<'a> {
    pub logo: &'a TextureHandle,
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
        let content = rect.shrink2(vec2(PAGE_MARGIN, 0.0));

        let mut back = false;
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                if self.brand(ui).clicked() {
                    cx.open(Route::Home);
                }
                back = self.can_go_back && icon_button(ui, Icon::ArrowLeft, "Back").clicked();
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
        let (shown, more) = pages.split_at(fitting(rect.width()));
        let hidden_count = more.iter().map(|(.., count)| count).sum();
        let width = shown
            .iter()
            .map(|(_, name, _, count)| link_width(ui, name, *count))
            .sum::<f32>()
            + link_width(ui, "More", hidden_count)
            + MORE_MARK;
        let left = (content.center().x - width / 2.0).max(content.left() + 170.0);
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
                let mark = link.rect.right_center() - vec2(MORE_MARK, 0.0);
                let color = Theme::of(ui.ctx()).ink(0.65);
                paint_icon(ui.painter(), mark, Icon::ChevronDown, 14.0, color);
                Popup::menu(&link).show(|ui| {
                    for (route, name, icon, count) in more {
                        let name = match count {
                            0 => (*name).to_owned(),
                            count => format!("{name} ({count})"),
                        };
                        if menu_item(ui, *icon, &name) {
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
                ui.add_space(6.0);
                let settings = icon_button(ui, Icon::Settings, "Settings");
                let is_open = section(self.route) == &Route::Settings;
                open_mark(ui, &settings, is_open, settings.rect.bottom());
                if settings.clicked() && !is_open {
                    cx.open(Route::Settings);
                }
                themes::show(ui, cx);
                bell::show(ui, cx);
                scan_status(ui, cx);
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
            let colors = [theme.background.gamma_multiply(0.85), Color32::TRANSPARENT];
            painter.add(Shape::gradient_rect(rect, Direction::TopDown, colors));
        }
    }

    fn brand(&self, ui: &mut Ui) -> Response {
        let theme = Theme::of(ui.ctx());
        let name = ui
            .painter()
            .layout_no_wrap("Sabiko".to_owned(), theme::bold(18.0), theme.text);
        let size = vec2(32.0 + 10.0 + name.size().x, 40.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Sabiko home"));
        let center = rect.left_center() + vec2(16.0, 0.0);
        let logo = Rect::from_center_size(center, Vec2::splat(32.0));
        Image::from_texture((self.logo.id(), logo.size())).paint_at(ui, logo);
        holiday::icon::paint_on_logo(ui.painter(), logo, self.holiday);
        let at = rect.left_center() + vec2(42.0, -name.size().y / 2.0);
        ui.painter().galley(at, name, theme.text);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

/// Room for the arrow next to More.
const MORE_MARK: f32 = 14.0;

fn link_text(ui: &Ui, name: &str) -> Arc<Galley> {
    let font = theme::medium(14.0);
    ui.painter()
        .layout_no_wrap(name.to_owned(), font, Color32::PLACEHOLDER)
}

/// How many things a page has going on, for next to its name.
fn count_text(ui: &Ui, count: usize) -> Option<Arc<Galley>> {
    let text = match count {
        0 => return None,
        1..100 => count.to_string(),
        _ => "99+".to_owned(),
    };
    let font = theme::sans(11.0);
    let painter = ui.painter();
    Some(painter.layout_no_wrap(text, font, Color32::PLACEHOLDER))
}

/// How much wider a link is for its count.
fn count_room(text: &Galley) -> f32 {
    text.size().x.max(6.0) + 18.0
}

fn link_width(ui: &Ui, name: &str, count: usize) -> f32 {
    let count = count_text(ui, count).map_or(0.0, |text| count_room(&text));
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
    if let Some(count) = count_text(ui, count) {
        let left = space.left_center() + vec2(12.0 + text.size().x + 6.0, 0.0);
        let size = vec2(count_room(&count) - 6.0, 18.0);
        let pill = Rect::from_min_size(left - vec2(0.0, 9.0), size);
        ui.painter().rect_filled(pill, 9.0, theme.ink(0.12));
        let at = pill.center() - count.size() / 2.0;
        ui.painter().galley(at, count, theme.ink(0.85));
    }
    ui.painter().galley(
        space.left_center() + vec2(12.0, -text.size().y / 2.0),
        text,
        color,
    );
    let mut word = response.clone();
    word.rect = space.shrink2(vec2(12.0, 0.0));
    open_mark(ui, &word, is_open, space.bottom());
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// While the library is being scanned: how far it is.
fn scan_status(ui: &mut Ui, cx: &Cx<'_>) {
    if let Some(progress) = cx.backend.scan_progress() {
        let theme = Theme::of(ui.ctx());
        let text = match progress.total {
            0 => "Scanning".to_owned(),
            total => format!("Scanning {}/{total}", progress.done),
        };
        ui.label(RichText::new(text).size(12.0).color(theme.muted));
        ui.add(egui::Spinner::new().size(14.0).color(theme.accent))
            .on_hover_text(&progress.message);
        ui.add_space(6.0);
    }
}
