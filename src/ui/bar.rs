//! The bar at the top: the pages, and what's about the app itself.

use egui::{
    Align, Color32, CursorIcon, Direction, Image, Layout, Popup, Rect, Response, RichText, Role,
    Sense, Shape, TextureHandle, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::{Action, Cx, Route};
use super::theme::{self, THEMES, Theme};
use super::widgets::{
    BAR_HEIGHT, PAGE_MARGIN, icon_button, menu_choice, menu_item, menu_label, open_mark,
    paint_icon, paint_picture,
};
use crate::util::format::count;

const PAGES: [(Route, &str); 6] = [
    (Route::Home, "Home"),
    (Route::Search, "Search"),
    (Route::Discover, "Discover"),
    (Route::Library, "Library"),
    (Route::Lists, "My lists"),
    (Route::Schedule, "Schedule"),
];

pub struct Bar<'a> {
    pub logo: &'a TextureHandle,
    pub route: &'a Route,
    pub can_go_back: bool,
    /// The page below was scrolled: the bar isn't see-through then.
    pub is_scrolled: bool,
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
        let width = 520.0;
        let left = (content.center().x - width / 2.0).max(content.left() + 170.0);
        let middle = Rect::from_min_size(pos2(left, rect.top()), vec2(width, BAR_HEIGHT));
        ui.scope_builder(egui::UiBuilder::new().max_rect(middle), |ui| {
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                for (route, name) in PAGES {
                    let is_open = *self.route == route;
                    if page_link(ui, name, is_open).clicked() && !is_open {
                        cx.open(route);
                    }
                }
            });
        });
        ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                account(ui, cx);
                ui.add_space(6.0);
                let settings = icon_button(ui, Icon::Settings, "Settings");
                let is_open = *self.route == Route::Settings;
                open_mark(ui, &settings, is_open, settings.rect.bottom());
                if settings.clicked() && !is_open {
                    cx.open(Route::Settings);
                }
                themes(ui, cx);
                scan_status(ui, cx);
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
        let at = rect.left_center() + vec2(42.0, -name.size().y / 2.0);
        ui.painter().galley(at, name, theme.text);
        response.on_hover_cursor(CursorIcon::PointingHand)
    }
}

fn page_link(ui: &mut Ui, name: &str, is_open: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let text =
        ui.painter()
            .layout_no_wrap(name.to_owned(), theme::medium(14.0), Color32::PLACEHOLDER);
    let (space, response) =
        ui.allocate_exact_size(vec2(text.size().x + 24.0, 40.0), Sense::click());
    response.widget_info(|| WidgetInfo::selected(Role::Tab, true, is_open, name));
    let is_bright = is_open || response.hovered() || response.has_focus();
    let color = if is_bright {
        theme.text
    } else {
        theme.ink(0.65)
    };
    ui.painter()
        .galley(space.center() - text.size() / 2.0, text, color);
    let mut word = response.clone();
    word.rect = space.shrink2(vec2(12.0, 0.0));
    open_mark(ui, &word, is_open, space.bottom());
    response.on_hover_cursor(CursorIcon::PointingHand)
}

fn themes(ui: &mut Ui, cx: &Cx<'_>) {
    let button = icon_button(ui, Icon::Palette, "Theme");
    Popup::menu(&button).show(|ui| {
        for theme in THEMES {
            if menu_choice(ui, cx.settings.ui.theme == theme.id, theme.name) {
                let mut settings = cx.settings.clone();
                settings.ui.theme = theme.id.to_owned();
                cx.backend.save_settings(settings);
            }
        }
    });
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

fn account(ui: &mut Ui, cx: &mut Cx<'_>) {
    let theme = Theme::of(ui.ctx());
    let viewer = cx.backend.anilist.viewer();
    let (rect, button) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::click());
    button.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Account"));
    let picture = rect.shrink(1.0);
    let line = egui::Stroke::new(1.0, theme.ink(0.2));
    ui.painter().circle_stroke(rect.center(), 16.0, line);
    match &viewer {
        Some(viewer) => paint_picture(ui, cx.images, &viewer.avatar.large, picture, 16.0, 1.0),
        None => paint_icon(ui.painter(), rect.center(), Icon::User, 16.0, theme.muted),
    }

    let button = button.on_hover_cursor(CursorIcon::PointingHand);
    Popup::menu(&button).show(|ui| {
        let Some(viewer) = viewer else {
            menu_label(ui, "Not logged in");
            if menu_item(ui, Icon::LogIn, "Log in with AniList") {
                cx.actions.push(Action::LogIn);
            }
            return;
        };
        menu_label(ui, &viewer.name);
        let waiting = cx.backend.anilist.queued_count();
        if waiting > 0 {
            menu_label(ui, &format!("{} to sync", count(waiting, "change")));
        }
        if menu_item(ui, Icon::RefreshCw, "Sync with AniList") {
            cx.backend.run(|b| b.sync_list());
        }
        if menu_item(ui, Icon::ExternalLink, "Open on AniList") {
            let url = format!("https://anilist.co/user/{}", viewer.name);
            ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        }
        ui.separator();
        if menu_item(ui, Icon::LogOut, "Log out") {
            cx.backend.logout();
        }
    });
}
