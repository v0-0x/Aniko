//! What plugins add to the window: icons in the bar with something below
//! them, buttons on the pages of anime and manga, and web pages of their own.

mod paths;
mod tree;
mod web;

use std::collections::HashMap;
use std::sync::Arc;

use egui::{
    Align2, CursorIcon, Label, OpenUrl, Order, Popup, PopupCloseBehavior, Rect, RectAlign,
    Response, RichText, Role, ScrollArea, Sense, Ui, Vec2, WidgetInfo, vec2,
};
use lucide_icons::Icon;

use super::cx::{Action, Cx, Route};
use super::theme::{self, Theme};
use super::widgets::{Look, button, icon_button, menu_item, open_mark, paint_icon, paint_picture};
use crate::anilist::{Media, MediaKind};
use crate::backend::Backend;
use crate::extensions::browser::News;
use crate::extensions::plugins::{Button, Event, Plugin, Shown, Tray, WebPage, Wish};
use crate::images::extension_url;
use web::{Shape, Web};

type Running = Arc<Vec<Arc<Plugin>>>;

/// How wide an icon in the bar is.
const ICON: f32 = 35.0;
/// What plugins call the menus of cards.
const CARD: &str = "media-card-context";

/// What's open of the plugins.
#[derive(Default)]
pub struct Plugins {
    /// Those that ran when it was last looked, and the page they know of.
    known: Running,
    route: Option<Route>,
    /// The tray that's open, and whose it is.
    tray: Option<(String, String)>,
    /// The web pages that are shown, by their plugins and ids.
    webs: HashMap<(String, String), Web>,
}

impl Plugins {
    /// Tells them which page is open, and does what they ask for. Once a
    /// frame, before anything is drawn.
    pub fn update(
        &mut self,
        ui: &egui::Context,
        backend: &Backend,
        route: Option<&Route>,
        actions: &mut Vec<Action>,
    ) {
        let running = backend.extensions.plugins();
        self.tell_route(&running, route);
        for plugin in running.iter() {
            for message in plugin.board.take_messages() {
                let key = (plugin.id.clone(), message.page.clone());
                if let Some(web) = self.webs.get(&key) {
                    web.send(message);
                }
            }
            for wish in plugin.board.take_wishes() {
                self.fulfil(ui, plugin, wish, route, actions);
            }
        }
        let is_there = |(plugin, tray): &(String, String)| {
            let plugin = running.iter().find(|p| p.id == *plugin);
            plugin.is_some_and(|p| p.board.shown().trays.iter().any(|t| t.id == *tray))
        };
        if self.tray.as_ref().is_some_and(|open| !is_there(open)) {
            self.tray = None;
        }
        self.known = running;
    }

    fn tell_route(&mut self, running: &Running, route: Option<&Route>) {
        let is_new = self.route.as_ref() != route;
        if !is_new && Arc::ptr_eq(running, &self.known) {
            return;
        }
        let (path, query) = route.map_or(("/", serde_json::json!({})), paths::of);
        let knew = |plugin: &Arc<Plugin>| self.known.iter().any(|p| Arc::ptr_eq(p, plugin));
        for plugin in running.iter().filter(|p| is_new || !knew(p)) {
            plugin.send(&Event::Navigated {
                pathname: path.to_owned(),
                search_params: query.clone(),
            });
        }
        self.route = route.cloned();
    }

    fn fulfil(
        &mut self,
        ui: &egui::Context,
        plugin: &Plugin,
        wish: Wish,
        route: Option<&Route>,
        actions: &mut Vec<Action>,
    ) {
        match wish {
            Wish::Tray(id, true) => self.open_tray(plugin, &id),
            Wish::Tray(id, false) => {
                if self.is_open(plugin, &id) {
                    self.close_tray(plugin);
                }
            }
            Wish::Go { path, .. } if path.starts_with("http") => open_url(ui, &path),
            Wish::Go { path, query } => actions.push(Action::Open(paths::route(&path, &query))),
            Wish::Reload => actions.extend(route.cloned().map(Action::Replace)),
            Wish::OpenUrl(url) => open_url(ui, &url),
            Wish::Copy(text) => ui.copy_text(text),
        }
    }

    fn is_open(&self, plugin: &Plugin, tray: &str) -> bool {
        let open = self.tray.as_ref();
        open.is_some_and(|(id, open)| *id == plugin.id && open == tray)
    }

    fn open_tray(&mut self, plugin: &Plugin, id: &str) {
        let shown = plugin.board.shown();
        let has_content = shown.trays.iter().any(|t| t.id == id && t.has_content);
        if has_content && !self.is_open(plugin, id) {
            self.tray = Some((plugin.id.clone(), id.to_owned()));
            plugin.send(&Event::TrayOpened { id: id.to_owned() });
        }
    }

    fn close_tray(&mut self, plugin: &Plugin) {
        if let Some((_, id)) = self.tray.take_if(|(open, _)| *open == plugin.id) {
            plugin.send(&Event::TrayClosed { id });
        }
    }

    /// Closes the web pages that weren't drawn in this frame.
    pub fn end_frame(&mut self) {
        self.webs.retain(|(plugin, page), web| {
            let is_seen = std::mem::take(&mut web.is_seen);
            let plugin = self.known.iter().find(|p| p.id == *plugin);
            if let Some(plugin) = plugin.filter(|_| !is_seen) {
                plugin.send(&Event::PageClosed { id: page.clone() });
            }
            is_seen
        });
    }

    /// Shows a web page of a plugin, which is known by `id`.
    fn web(&mut self, ui: &mut Ui, plugin: &Plugin, id: &str, html: &str, shape: Shape) {
        let key = (plugin.id.clone(), id.to_owned());
        let mut web = self.webs.remove(&key);
        let news = Web::show(&mut web, ui, html, shape);
        if let Some(web) = web {
            self.webs.insert(key, web);
        }
        for news in news {
            let id = id.to_owned();
            match news {
                News::Drawn => {}
                News::Loaded => plugin.send(&Event::PageLoaded { id }),
                News::Sent { name, payload } => {
                    plugin.send(&Event::PageSent { id, name, payload });
                }
                News::OpenUrl(url) => open_url(ui.ctx(), &url),
                News::Copied(text) => ui.copy_text(text),
            }
        }
    }
}

fn open_url(ui: &egui::Context, url: &str) {
    if url.starts_with("https://") || url.starts_with("http://") {
        ui.open_url(OpenUrl::new_tab(url));
    }
}

/// Each plugin that runs, with what it shows.
fn all(cx: &Cx<'_>) -> Vec<(Arc<Plugin>, Arc<Shown>)> {
    let running = cx.backend.extensions.plugins();
    let shown = running.iter().map(|p| (Arc::clone(p), p.board.shown()));
    shown.collect()
}

// --- in the bar ------------------------------------------------------------------------

/// Something of a plugin in the bar.
enum Spot<'a> {
    Tray(&'a Plugin, &'a Tray),
    Page(&'a Plugin, &'a WebPage),
}

impl Spot<'_> {
    fn icon(&self) -> &str {
        match self {
            Self::Tray(_, tray) => &tray.icon,
            Self::Page(plugin, _) => &plugin.icon,
        }
    }

    fn name(&self) -> &str {
        let (plugin, name) = match self {
            Self::Tray(plugin, tray) => (plugin, Some(&tray.hint)),
            Self::Page(plugin, page) => (plugin, page.in_bar.as_ref()),
        };
        name.filter(|name| !name.is_empty()).unwrap_or(&plugin.name)
    }

    fn click(&self, cx: &mut Cx<'_>) {
        match self {
            Self::Tray(plugin, tray) => {
                let id = tray.id.clone();
                plugin.send(&Event::TrayClicked { id });
                if cx.plugins.is_open(plugin, &tray.id) {
                    cx.plugins.close_tray(plugin);
                } else {
                    cx.plugins.open_tray(plugin, &tray.id);
                }
            }
            Self::Page(plugin, page) => cx.open(Route::Plugin {
                plugin: plugin.id.clone(),
                page: page.id.clone(),
            }),
        }
    }
}

/// The plugins' icons, from the right to at most `left`.
pub fn icons(ui: &mut Ui, cx: &mut Cx<'_>, route: &Route, left: f32) {
    let all = all(cx);
    let pages = all.iter().flat_map(|(plugin, shown)| {
        let pages = shown.pages.iter();
        let in_bar = pages.filter(|page| page.in_bar.is_some() && !page.is_hidden);
        in_bar.map(|page| Spot::Page(plugin, page))
    });
    let trays = all.iter().flat_map(|(plugin, shown)| {
        let trays = shown.trays.iter();
        trays.map(|tray| Spot::Tray(plugin, tray))
    });
    let spots: Vec<_> = pages.chain(trays).collect();
    if spots.is_empty() {
        return;
    }
    let room = ui.cursor().right() - left;
    let mut fitting = (room / (ICON + 2.0)).max(1.0) as usize;
    if fitting < spots.len() {
        // One of them is for the others.
        fitting -= 1;
    }
    let (shown, others) = spots.split_at(fitting.min(spots.len()));
    if !others.is_empty() {
        let more = icon_button(ui, Icon::Ellipsis, "More plugins");
        Popup::menu(&more).show(|ui| {
            for spot in others {
                if menu_item(ui, Icon::Puzzle, spot.name()) {
                    spot.click(cx);
                }
            }
        });
        for spot in others {
            content(ui, cx, spot, &more);
        }
    }
    for spot in shown.iter().rev() {
        let response = icon(ui, cx, spot, route);
        if response.clicked() {
            spot.click(cx);
        }
        content(ui, cx, spot, &response);
    }
}

fn icon(ui: &mut Ui, cx: &mut Cx<'_>, spot: &Spot<'_>, route: &Route) -> Response {
    let theme = Theme::of(ui.ctx());
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(ICON), Sense::click());
    let name = spot.name();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, name));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    painter.rect_filled(rect, theme::RADIUS, theme.ink(0.1 * hover));
    let color = theme.ink(0.75 + 0.25 * hover);
    picture(ui, cx, rect.shrink(7.5), spot.icon(), color);
    let is_open = match spot {
        Spot::Tray(plugin, tray) => cx.plugins.is_open(plugin, &tray.id),
        Spot::Page(plugin, page) => {
            matches!(route, Route::Plugin { plugin: p, page: id } if *p == plugin.id && *id == page.id)
        }
    };
    open_mark(ui, &response, is_open, rect.bottom());
    if let Spot::Tray(_, tray) = spot
        && !tray.badge.is_empty()
    {
        let painter = ui.painter();
        let font = theme::bold(9.5);
        let text = painter.layout_no_wrap(tray.badge.clone(), font, theme.on_accent);
        let size = vec2((text.size().x + 8.0).max(15.0), 15.0);
        let place = Align2::RIGHT_TOP.anchor_size(rect.right_top(), size);
        painter.rect_filled(place, 8.0, theme.accent);
        let at = place.center() - text.size() / 2.0;
        painter.galley(at, text, theme.on_accent);
    }
    response
        .on_hover_text(name)
        .on_hover_cursor(CursorIcon::PointingHand)
}

/// A plugin's icon, or what stands for one.
fn picture(ui: &Ui, cx: &mut Cx<'_>, rect: Rect, url: &str, color: egui::Color32) {
    if url.is_empty() {
        paint_icon(ui.painter(), rect.center(), Icon::Puzzle, 17.0, color);
    } else {
        paint_picture(ui, cx.images, &extension_url(url), rect, 4.0, 1.0);
    }
}

/// What's below a tray's icon while it's open.
fn content(ui: &Ui, cx: &mut Cx<'_>, spot: &Spot<'_>, below: &Response) {
    let Spot::Tray(plugin, tray) = spot else {
        return;
    };
    if !cx.plugins.is_open(plugin, &tray.id) {
        return;
    }
    let theme = Theme::of(ui.ctx());
    let window = ui.ctx().content_rect().size();
    let width = tray.width.clamp(160.0, (window.x - 60.0).max(160.0));
    let popup = Popup::from_response(below)
        .id(egui::Id::unique(("tray", &plugin.id, &tray.id)))
        .open(true)
        .align(RectAlign::BOTTOM_END)
        // Those inside of it close by themselves; see below.
        .close_behavior(PopupCloseBehavior::IgnoreClicks);
    let shown = popup.show(|ui| {
        ui.set_width(width);
        ui.set_max_height(window.y - 100.0);
        ui.spacing_mut().item_spacing.y = 8.0;
        ui.horizontal(|ui| {
            ui.add_space(4.0);
            if !tray.icon.is_empty() {
                let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                picture(ui, cx, rect, &tray.icon, theme.text);
            }
            let name = RichText::new(&plugin.name).font(theme::medium(13.5));
            ui.add(Label::new(name).truncate());
        });
        ui.separator();
        let area = ScrollArea::vertical()
            .max_height((window.y - 160.0).max(120.0))
            .auto_shrink([false, true]);
        area.show(ui, |ui| {
            ui.set_min_height(tray.min_height.min(window.y - 160.0));
            egui::Frame::new().inner_margin(4).show(ui, |ui| {
                if let Some(tree) = &tray.tree {
                    tree::show(ui, cx, plugin, &tray.id, tree);
                }
            });
        });
    });
    let is_alone = !ui.ctx().memory(|m| m.top_modal_layer().is_some());
    let is_left = ui.input(|i| {
        let pressed = i.pointer.primary_pressed();
        pressed.then(|| i.pointer.interact_pos()).flatten()
    });
    // A click on the page below, or in the bar.
    let is_left = is_left.is_some_and(|at| {
        let layer = ui.ctx().layer_id_at(at);
        layer.is_none_or(|layer| layer.order == Order::Background) && !below.rect.contains(at)
    });
    let is_closed = shown.is_some_and(|shown| shown.response.should_close());
    if is_alone && (is_left || is_closed) {
        cx.plugins.close_tray(plugin);
    }
}

/// The dialogs that plugins opened.
pub fn dialogs(ui: &mut Ui, cx: &mut Cx<'_>) {
    for (plugin, shown) in all(cx) {
        for (id, dialog) in &shown.modals {
            tree::show(ui, cx, &plugin, id, dialog);
        }
    }
}

// --- on the pages ---------------------------------------------------------------------------

/// The plugins' web pages for a part of a page, as Seanime calls it.
pub fn slot(ui: &mut Ui, cx: &mut Cx<'_>, name: &str) {
    for (plugin, shown) in all(cx) {
        let is_here = |page: &&WebPage| page.slot == name && !page.is_hidden;
        for page in shown.pages.iter().filter(is_here) {
            if page.html.is_empty() {
                continue;
            }
            let width = ui.available_width();
            let shape = Shape {
                size: vec2(page.max_width.unwrap_or(width).min(width), page.height),
                runs_scripts: true,
                is_alone: false,
            };
            cx.plugins.web(ui, &plugin, &page.id, &page.html, shape);
            ui.add_space(12.0);
        }
    }
}

/// A web page of a plugin's that takes all there's room for. Says whether
/// it's there.
pub fn page(ui: &mut Ui, cx: &mut Cx<'_>, plugin: &str, id: &str, size: Vec2) -> bool {
    let running = cx.backend.extensions.plugins();
    let Some(plugin) = running.iter().find(|p| p.id == plugin) else {
        return false;
    };
    let shown = plugin.board.shown();
    let Some(page) = shown.page(id) else {
        return false;
    };
    let shape = Shape {
        size,
        runs_scripts: true,
        is_alone: true,
    };
    cx.plugins.web(ui, plugin, id, &page.html, shape);
    true
}

/// The plugins' buttons on the page of an anime or manga.
pub fn buttons(ui: &mut Ui, cx: &Cx<'_>, media: &Media) {
    for (plugin, shown) in all(cx) {
        for one in placed(&shown, "page-button", media) {
            let is_free = !one.is_disabled && !one.is_loading;
            let symbol = one.is_loading.then_some(Icon::LoaderCircle);
            let pressed = ui.add_enabled_ui(is_free, |ui| {
                let button = button(ui, Look::Word, symbol, &one.label);
                if one.hint.is_empty() {
                    button.clicked()
                } else {
                    button.on_hover_text(&one.hint).clicked()
                }
            });
            if pressed.inner {
                press(&plugin, one, media);
            }
        }
    }
}

/// The same in its menu.
pub fn menu_items(ui: &mut Ui, cx: &Cx<'_>, media: &Media) {
    items(ui, cx, media, "page-dropdown");
}

/// The same in the menu of its card.
pub fn card_items(ui: &mut Ui, cx: &Cx<'_>, media: &Media) {
    items(ui, cx, media, CARD);
}

fn items(ui: &mut Ui, cx: &Cx<'_>, media: &Media, place: &'static str) {
    for (plugin, shown) in all(cx) {
        for one in placed(&shown, place, media) {
            if !one.is_disabled && menu_item(ui, Icon::Puzzle, &one.label) {
                press(&plugin, one, media);
            }
        }
    }
}

fn placed<'a>(
    shown: &'a Shown,
    place: &'static str,
    media: &Media,
) -> impl Iterator<Item = &'a Button> {
    let (kind, other) = match media.kind() {
        MediaKind::Anime => ("anime", "manga"),
        MediaKind::Manga => ("manga", "anime"),
    };
    let is_here = move |one: &&Button| {
        if one.place == CARD {
            return place == CARD && one.only_for != other;
        }
        let rest = one.place.strip_prefix(kind);
        rest.and_then(|rest| rest.strip_prefix('-')) == Some(place)
    };
    shown.buttons.iter().filter(is_here)
}

fn press(plugin: &Plugin, button: &Button, media: &Media) {
    plugin.send(&Event::Action {
        id: button.id.clone(),
        media: serde_json::to_value(media).unwrap_or_default(),
    });
}
