//! The buttons above the pages.

use egui::{
    Align, Color32, CursorIcon, Direction, Frame, Layout, Margin, Rect, Response, RichText, Role,
    Sense, Shape, UiBuilder, Vec2, WidgetInfo, vec2,
};
use lucide_icons::Icon;

use super::{MangaReaderPage, ZOOM_STEP, chapter_name, is_fullscreen, is_tall, toggle_fullscreen};
use crate::settings::{MangaSettings, ReadingDirection, ReadingMode};
use crate::ui::cx::{Action, Cx};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Hint, focus_line, menu, menu_choice, menu_label, menu_line, paint_icon, paint_in_line,
};

/// How far down the shade behind them goes.
const HEIGHT: f32 = 64.0;
const SIDE: f32 = 36.0;
const GAP: f32 = 4.0;

const MODES: [(ReadingMode, &str, Icon); 3] = [
    (ReadingMode::Double, "Two pages", Icon::BookOpen),
    (ReadingMode::Paged, "Single page", Icon::RectangleVertical),
    (ReadingMode::LongStrip, "Long strip", Icon::Rows3),
];

fn white(strength: f32) -> Color32 {
    Color32::WHITE.gamma_multiply(strength)
}

impl MangaReaderPage {
    /// `shown` is how much of them is, and `pages` those on the screen and how
    /// many there are.
    pub fn bar(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        shown: f32,
        is_strip: bool,
        pages: Option<(Vec<usize>, usize)>,
    ) {
        self.has_menu = false;
        let window = ui.max_rect();
        let place = window.with_max_y(window.top() + HEIGHT);
        let pointer = ui.input(|i| i.pointer.hover_pos());
        self.is_on_bar = pointer.is_some_and(|at| place.contains(at));
        if shown == 0.0 {
            return;
        }
        let colors = [Color32::from_black_alpha(217), Color32::TRANSPARENT];
        let colors = colors.map(|color| color.gamma_multiply(shown));
        ui.painter()
            .add(Shape::gradient_rect(place, Direction::TopDown, colors));

        let at = place.min + vec2(12.0, 10.0);
        let row = Rect::from_min_size(at, vec2(place.width() - 24.0, SIDE));
        let part = |layout| UiBuilder::new().max_rect(row).layout(layout);
        ui.scope_builder(part(Layout::left_to_right(Align::Min)), |ui| {
            ui.set_opacity(shown);
            if round_button(ui, true, Icon::ArrowLeft, "Back").clicked() {
                cx.actions.push(Action::Back);
            }
        });
        let layout = Layout::right_to_left(Align::Min);
        let buttons = ui.scope_builder(part(layout), |ui| {
            ui.set_opacity(shown);
            ui.spacing_mut().item_spacing.x = GAP;
            self.bar_buttons(ui, cx);
            let mut left = ui.cursor().right();
            if let Some((spread, count)) = pages {
                let numbers: Vec<_> = spread.iter().map(|i| (i + 1).to_string()).collect();
                let text = format!("{} / {count}", numbers.join("–"));
                let painter = ui.painter();
                let text = painter.layout_no_wrap(text, theme::sans(13.0), white(0.6));
                left -= 8.0 + text.size().x;
                let top = row.top() + 17.0 - text.size().y / 2.0;
                painter.galley(egui::pos2(left, top.floor()), text, white(0.6));
                left -= 8.0;
            }
            left
        });

        let at = row.min + vec2(SIDE + GAP + 8.0, 6.0);
        let width = buttons.inner - GAP - 8.0 - at.x;
        let name = self.chapter().map_or("Loading…".to_owned(), chapter_name);
        let mut painter = ui.painter().clone();
        painter.set_opacity(shown);
        paint_in_line(
            &painter,
            at,
            20.0,
            &name,
            theme::medium(14.0),
            white(1.0),
            width,
        );
        if is_strip && cx.settings.manga.reading_mode != ReadingMode::LongStrip {
            let text = "Shown as one long strip";
            let at = at + vec2(0.0, 20.0);
            paint_in_line(
                &painter,
                at,
                16.0,
                text,
                theme::sans(12.0),
                white(0.5),
                width,
            );
        }
    }

    /// From the right.
    fn bar_buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let button = round_button;
        if button(ui, self.has_next(), Icon::ChevronsRight, "Next chapter").clicked() {
            self.go_on(cx);
        }
        let has_previous = self.at.chapter > 0;
        if button(ui, has_previous, Icon::ChevronsLeft, "Previous chapter").clicked() {
            self.go_back(cx, 0);
        }
        let (symbol, label) = match is_fullscreen(ui.ctx()) {
            true => (Icon::Minimize, "Exit full screen (F)"),
            false => (Icon::Maximize, "Full screen (F)"),
        };
        if button(ui, true, symbol, label).clicked() {
            toggle_fullscreen(ui.ctx());
        }
        let mode = cx.settings.manga.reading_mode;
        let symbol = MODES.iter().find(|(m, ..)| *m == mode);
        let symbol = symbol.map_or(Icon::BookOpen, |(.., symbol)| *symbol);
        let window = ui.ctx().content_rect();
        let opener = button(ui, true, symbol, "Reading mode");
        let menu = menu(&opener).show(|ui| self.mode_menu(ui, cx, window));
        self.has_menu = menu.is_some();
        if self.has_menu {
            let ground = white(0.15);
            ui.painter()
                .circle_filled(opener.rect.center(), SIDE / 2.0, ground);
        }

        let zoom = |ui: &mut egui::Ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            if button(ui, self.zoom < 1.0, Icon::ZoomIn, "Zoom in (+)").clicked() {
                self.zoom_to(cx, self.zoom + ZOOM_STEP);
            }
            if percent(ui, self.zoom).clicked() {
                self.zoom_to(cx, 1.0);
            }
            if button(ui, self.zoom > 0.5, Icon::ZoomOut, "Zoom out (−)").clicked() {
                self.zoom_to(cx, self.zoom - ZOOM_STEP);
            }
        };
        ui.scope(zoom);
    }

    fn mode_menu(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, window: Rect) {
        let manga = &cx.settings.manga;
        let save = |change: &dyn Fn(&mut MangaSettings)| {
            let mut settings = cx.settings.clone();
            change(&mut settings.manga);
            cx.backend.save_settings(settings);
        };
        menu_label(ui, "Reading mode");
        for (mode, label, _) in MODES {
            if menu_choice(ui, manga.reading_mode == mode, label) {
                save(&|manga| manga.reading_mode = mode);
            }
        }
        if self.is_in_strips() || manga.reading_mode == ReadingMode::LongStrip {
            return;
        }
        menu_line(ui);
        menu_label(ui, "Reading direction");
        for (direction, label) in [
            (ReadingDirection::Rtl, "Right to left (manga)"),
            (ReadingDirection::Ltr, "Left to right"),
        ] {
            if menu_choice(ui, manga.direction == direction, label) {
                save(&|manga| manga.direction = direction);
            }
        }
        if manga.reading_mode != ReadingMode::Double {
            return;
        }
        menu_line(ui);
        if is_tall(window) {
            let text = RichText::new("One page at a time in a tall window").size(12.0);
            let text = text.color(Theme::of(ui.ctx()).faint);
            let frame = Frame::new().inner_margin(Margin::symmetric(8, 6));
            frame.show(ui, |ui| ui.label(text));
        } else if let Some(id) = self.chapter().map(|c| c.id.clone()) {
            let is_shifted = self.shifted.contains(&id);
            if menu_choice(ui, is_shifted, "Shift pairs by one page") && !self.shifted.remove(&id) {
                self.shifted.insert(id);
            }
        }
    }
}

/// An icon with a round ground under the pointer.
fn round_button(ui: &mut egui::Ui, is_on: bool, symbol: Icon, label: &str) -> Response {
    let show = |ui: &mut egui::Ui| {
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(SIDE), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, is_on, label));
        let hover = ui.ctx().animate_bool(response.id, response.hovered());
        let painter = ui.painter();
        painter.circle_filled(rect.center(), SIDE / 2.0, white(0.15 * hover));
        focus_line(painter, &response);
        let color = white(egui::lerp(0.85..=1.0, hover));
        paint_icon(painter, rect.center(), symbol, 18.0, color);
        response
    };
    let response = ui
        .scope(|ui| {
            if !is_on {
                ui.disable();
                ui.multiply_opacity(0.6);
            }
            show(ui)
        })
        .inner;
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .hint(label)
}

/// How large the pages are; a click makes them fill the window again.
fn percent(ui: &mut egui::Ui, zoom: f32) -> Response {
    let (rect, response) = ui.allocate_exact_size(vec2(44.0, SIDE), Sense::click());
    let text = format!("{}%", (zoom * 100.0).round());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &text));
    let color = white(if response.hovered() { 1.0 } else { 0.6 });
    let text = ui.painter().layout_no_wrap(text, theme::sans(13.0), color);
    let at = rect.center() - text.size() / 2.0;
    ui.painter().galley(at.floor(), text, color);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .hint("Fit (0)")
}
