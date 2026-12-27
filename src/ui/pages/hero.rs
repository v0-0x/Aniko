//! What the large pictures at the top of Home and Discover share.

use egui::text::TextFormat;
use egui::{
    Align, Color32, CursorIcon, Direction, Layout, Pos2, Rect, Response, Role, Sense, Shape, Ui,
    UiBuilder, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use crate::ui::images::Images;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    BAR_HEIGHT, ease, page_margin, paint_filling, paragraph, paragraph_of, round_arrow,
};

/// How round the box of the buttons in its corner is.
const RADIUS: u8 = 8;
/// How far below the bar that is.
const BELOW_BAR: f32 = 12.0;
/// How wide its words get at most.
const WORDS: f32 = 768.0;

/// The most marks there are.
const MARKS: usize = 8;

/// The picture that's shown, and the one before, which it fades in over.
#[derive(Default)]
pub struct Hero {
    shown: String,
    before: String,
    /// When it was changed.
    since: f64,
}

impl Hero {
    /// Takes the room there is for one.
    pub fn allocate(ui: &mut Ui) -> Rect {
        let window = ui.ctx().content_rect().height();
        let size = vec2(ui.available_width(), (window * 0.66).clamp(420.0, 680.0));
        ui.allocate_exact_size(size, Sense::hover()).0
    }

    /// Paints the picture at `url`, fading into the page below it and under
    /// the words at its left.
    pub fn show(&mut self, ui: &Ui, images: &mut Images, url: &str, rect: Rect) {
        let theme = Theme::of(ui.ctx());
        ui.painter().rect_filled(rect, 0.0, theme.panel);
        let now = ui.input(|i| i.time);
        if self.shown != url {
            self.before = std::mem::replace(&mut self.shown, url.to_owned());
            self.since = now;
        }
        let arrived = self.arrived(ui, 0.5);
        let mut paint = |url: &str, strength| {
            if let Some(picture) = images.get(ui.ctx(), url, rect.width()) {
                paint_filling(ui, &picture, rect, 0.0, strength);
            }
        };
        if arrived < 1.0 {
            paint(&self.before, 1.0);
        }
        paint(&self.shown, arrived);
        fade_into_page(ui, theme.background, rect);
    }

    /// How far it is with that, or with what else takes this long, 0 to 1.
    fn arrived(&self, ui: &Ui, time: f64) -> f32 {
        let since = ui.input(|i| i.time) - self.since;
        if since >= time || ui.style().animation_time == 0.0 {
            return 1.0;
        }
        ui.ctx().request_repaint();
        ease((since / time) as f32)
    }

    /// The words over it, from the bottom up: they come up with the picture.
    pub fn words(&self, ui: &mut Ui, rect: Rect, bottom: f32, add: impl FnOnce(&mut Ui)) {
        let arrived = self.arrived(ui, 0.28);
        let left = rect.left() + page_margin(ui.ctx());
        let right = (left + WORDS).min(rect.right() - page_margin(ui.ctx()) - 220.0);
        let words = Rect::from_min_max(pos2(left, rect.top()), pos2(right, bottom));
        let words = words.translate(vec2(0.0, 6.0 * (1.0 - arrived)));
        let builder = UiBuilder::new()
            .id_salt("words")
            .max_rect(words)
            .layout(Layout::bottom_up(Align::Min));
        // Not a part of the page's layout, or that would go on below them.
        let mut ui = ui.new_child(builder);
        ui.multiply_opacity(arrived);
        ui.spacing_mut().item_spacing.y = 0.0;
        add(&mut ui);
    }
}

/// Darker, or lighter, the further down and to the left it is.
fn fade_into_page(ui: &Ui, ground: Color32, rect: Rect) {
    let fade = |rect, direction, from, to| {
        let colors = [ground.gamma_multiply(from), ground.gamma_multiply(to)];
        let shape = Shape::gradient_rect(rect, direction, colors);
        ui.painter().add(shape);
    };
    let middle = rect.center();
    // A little past the edge: a sliver of picture would show there.
    let whole = rect.with_max_y(rect.bottom() + 1.0);
    let end = whole.with_min_y(rect.top() + rect.height() * 0.8);
    fade(end, Direction::TopDown, 0.0, 1.0);
    let (upper, lower) = (whole.with_max_y(middle.y), whole.with_min_y(middle.y));
    fade(upper, Direction::TopDown, 0.05, 0.6);
    fade(lower, Direction::TopDown, 0.6, 1.0);
    let (left, right) = (whole.with_max_x(middle.x), whole.with_min_x(middle.x));
    fade(left, Direction::LeftToRight, 0.8, 0.25);
    fade(right, Direction::LeftToRight, 0.25, 0.0);
}

/// Buttons in a box in its corner. How wide they are is only known once
/// they've been there.
pub fn tools(ui: &mut Ui, rect: Rect, name: &str, gap: f32, add: impl FnOnce(&mut Ui)) {
    const HEIGHT: f32 = 40.0;
    const INSET: f32 = 4.0;
    let corner = rect.right_top() + vec2(-page_margin(ui.ctx()), BAR_HEIGHT + BELOW_BAR);
    let id = ui.scope_id().with(name);
    let width: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let ground = Rect::from_min_max(
        corner - vec2(width + 2.0 * INSET, 0.0),
        corner + vec2(0.0, HEIGHT),
    );
    if width > 0.0 {
        let glass = Theme::of(ui.ctx()).glass();
        ui.painter().rect_filled(ground, RADIUS, glass);
    }
    let space = Rect::from_min_max(
        pos2(rect.left(), corner.y),
        ground.right_bottom() - vec2(INSET, 0.0),
    );
    let builder = UiBuilder::new()
        .id_salt(name)
        .max_rect(space)
        .layout(Layout::right_to_left(Align::Center));
    let mut buttons = ui.new_child(builder);
    buttons.spacing_mut().item_spacing.x = gap;
    add(&mut buttons);
    let shown = space.right() - buttons.min_rect().left();
    if shown != width {
        ui.data_mut(|d| d.insert_temp(id, shown));
        ui.ctx().request_repaint();
    }
}

/// Buttons below the words, where they're laid out from the bottom up.
pub fn buttons(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let size = vec2(ui.available_width(), 36.0);
    ui.allocate_ui_with_layout(size, Layout::left_to_right(Align::Center), add);
}

/// The small words above the title.
pub fn label(ui: &mut Ui, text: &str) {
    let color = Theme::of(ui.ctx()).over_art(0.65);
    paragraph(ui, text, theme::medium(12.0), color, 18.0, 1);
}

/// The title, which can lead somewhere.
pub fn title(ui: &mut Ui, text: &str, is_link: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let font = theme::bold(44.0);
    let color = Color32::PLACEHOLDER;
    let galley = {
        let mut job = egui::text::LayoutJob::default();
        let format = TextFormat {
            line_height: Some(48.4),
            ..TextFormat::simple(font, color)
        };
        job.append(text, 0.0, format);
        job.wrap.max_width = ui.available_width();
        job.wrap.max_rows = 2;
        ui.painter().layout_job(job)
    };
    let size = vec2(galley.size().x, 48.4 * galley.rows.len() as f32);
    let sense = if is_link {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    let role = if is_link { Role::Link } else { Role::Heading };
    response.widget_info(|| WidgetInfo::labeled(role, true, text));
    let is_lit = is_link && response.hovered();
    let color = theme.over_art(if is_lit { 0.85 } else { 1.0 });
    ui.painter().galley(rect.min, galley, color);
    if is_link {
        response.on_hover_cursor(CursorIcon::PointingHand)
    } else {
        response
    }
}

/// A line about it, some of it fainter.
pub fn facts(ui: &mut Ui, parts: &[(&str, f32)]) {
    let theme = Theme::of(ui.ctx());
    let format = |strength| TextFormat::simple(theme::sans(15.0), theme.over_art(strength));
    let parts = parts
        .iter()
        .map(|(text, strength)| (*text, format(*strength)));
    paragraph_of(ui, parts, 22.5, 1);
}

/// Buttons to the one before and after `shown`, and a mark for each, all of
/// them ending at `right`.
pub fn arrows(ui: &mut Ui, shown: &mut usize, count: usize, right: Pos2) {
    let theme = Theme::of(ui.ctx());
    if round_arrow(ui, right - vec2(16.0, 0.0), Icon::ChevronRight, "Next") {
        *shown = (*shown + 1) % count;
    }
    if round_arrow(ui, right - vec2(52.0, 0.0), Icon::ChevronLeft, "Previous") {
        *shown = (*shown + count - 1) % count;
    }
    let mut x = right.x - 80.0;
    for index in (0..count.min(MARKS)).rev() {
        let is_shown = index == *shown;
        let id = ui.scope_id().with(("mark", index));
        let width = 10.0 + 10.0 * ui.ctx().animate_bool_with_time(id, is_shown, 0.3);
        let mark = Rect::from_min_size(pos2(x - width, right.y - 2.0), vec2(width, 4.0));
        let response = ui.interact(mark.expand2(vec2(3.0, 9.0)), id, Sense::click());
        let label = format!("Show {}", index + 1);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_shown, &label));
        let strength = match is_shown {
            true => 1.0,
            false if response.hovered() || response.has_focus() => 0.5,
            false => 0.3,
        };
        ui.painter()
            .rect_filled(mark, 2.0, theme.over_art(strength));
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            *shown = index;
        }
        x -= width + 6.0;
    }
}
