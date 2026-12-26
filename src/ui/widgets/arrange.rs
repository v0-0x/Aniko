//! Where things go: grids, rows that move sideways, lists.

use std::sync::Arc;

use egui::{
    Color32, CursorIcon, Frame, Galley, Pos2, Rect, Response, Role, Sense, Ui, UiBuilder, Vec2,
    WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::paint::{ease, paint_icon, paint_in_line, paint_line, paint_waiting};
use crate::ui::theme::{self, RADIUS, Theme};

/// How long something takes to arrive, and how much later the next one does.
const ARRIVES: f64 = 0.3;
const NEXT: f64 = 0.02;
/// How many come one after another, and how many arrive at all: what's further
/// down is just there.
const IN_TURN: usize = 12;
const ARRIVING: usize = 40;

/// Pictures that come up one after another the first time they're shown.
struct Arrival(Option<f64>);

impl Arrival {
    fn of(ui: &Ui, name: &str) -> Self {
        if ui.style().animation_time == 0.0 {
            return Self(None);
        }
        let id = ui.scope_id().with(("arrival", name));
        let now = ui.input(|i| i.time);
        let start = ui.data_mut(|d| *d.get_temp_mut_or(id, now));
        let last = ARRIVES + NEXT * IN_TURN as f64;
        Self(Some(now - start).filter(|since| *since < last))
    }

    /// Shows the one at `index` as far as it has come.
    fn show(&self, ui: &mut Ui, index: usize, rect: Rect, show: impl FnOnce(&mut Ui, Rect)) {
        let since = self.0.filter(|_| index < ARRIVING);
        let share = since.map_or(1.0, |since| {
            let own = since - NEXT * index.min(IN_TURN - 1) as f64;
            ease((own / ARRIVES) as f32)
        });
        if share >= 1.0 {
            return show(ui, rect);
        }
        ui.request_repaint();
        let before = ui.opacity();
        ui.multiply_opacity(share);
        show(ui, rect.translate(vec2(0.0, 6.0 * (1.0 - share))));
        ui.set_opacity(before);
    }
}

/// Lays `count` equally large things out in as many columns as fit, and shows
/// those that can be seen. `height` tells how high one is for its width.
pub fn grid(
    ui: &mut Ui,
    count: usize,
    min_width: f32,
    height: impl Fn(f32) -> f32,
    show: impl FnMut(&mut Ui, usize, Rect),
) {
    grid_apart(ui, count, min_width, vec2(16.0, 24.0), height, show);
}

/// The same with this much space between them.
pub fn grid_apart(
    ui: &mut Ui,
    count: usize,
    min_width: f32,
    gap: Vec2,
    height: impl Fn(f32) -> f32,
    mut show: impl FnMut(&mut Ui, usize, Rect),
) {
    if count == 0 {
        return;
    }
    let available = ui.available_width();
    let columns = (((available + gap.x) / (min_width + gap.x)) as usize).max(1);
    let width = (available - gap.x * (columns - 1) as f32) / columns as f32;
    let height = height(width);
    let rows = count.div_ceil(columns);
    let total = vec2(available, rows as f32 * (height + gap.y) - gap.y);
    let (area, _) = ui.allocate_exact_size(total, Sense::hover());

    let arrival = Arrival::of(ui, "grid");
    let seen = ui.clip_rect();
    let row_at = |y: f32| ((y - area.top()) / (height + gap.y)).max(0.0) as usize;
    let first = row_at(seen.top());
    let last = (row_at(seen.bottom()) + 1).min(rows);
    for index in first * columns..(last * columns).min(count) {
        let cell = vec2((index % columns) as f32, (index / columns) as f32);
        let at = area.min + cell * (vec2(width, height) + gap);
        let rect = Rect::from_min_size(at, vec2(width, height));
        arrival.show(ui, index, rect, |ui, rect| show(ui, index, rect));
    }
}

/// Where posters will be, while they're being looked up: their shapes, coming
/// and going softly.
pub fn waiting_posters(ui: &mut Ui, width: f32) {
    const HOW_MANY: usize = 12;
    let height = |width: f32| width * 1.5 + 24.0;
    grid(ui, HOW_MANY, width, height, |ui, _, rect| {
        paint_waiting(ui, rect.with_max_y(rect.bottom() - 24.0), RADIUS);
        let mut words = rect.with_min_y(rect.bottom() - 14.0);
        words.set_width(rect.width() * 0.75);
        paint_waiting(ui, words, 4);
    });
}

/// Words with something at the other end of their row, `width` wide: below
/// them where there's no room for both. `end` starts at the right.
pub fn with_end<R>(
    ui: &mut Ui,
    width: f32,
    start: impl FnOnce(&mut Ui),
    end: impl FnOnce(&mut Ui) -> R,
) -> R {
    const HEIGHT: f32 = 36.0;
    const GAP: f32 = 12.0;
    let area = ui.available_rect_before_wrap();
    // Those that are lower than a field are in its middle.
    let words = area.with_min_y(area.top() + 2.0);
    let words = inside(ui, "start", words, |ui| {
        start(ui);
        ui.min_rect()
    });
    let is_beside = words.right() + GAP + width <= area.right() && words.height() <= HEIGHT;
    let top = if is_beside {
        area.top()
    } else {
        words.bottom() + GAP
    };
    let at = pos2(area.right() - width, top);
    let rect = Rect::from_min_size(at, vec2(width, HEIGHT));
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let builder = UiBuilder::new()
        .id_salt("end")
        .max_rect(rect)
        .layout(layout);
    let shown = end(&mut ui.new_child(builder));
    ui.advance_cursor_after_rect(Rect::from_min_max(area.min, rect.max));
    shown
}

/// A row of equally large things. Arrows at its ends move it sideways: they're
/// there while it's pointed at.
pub fn row(
    ui: &mut Ui,
    name: &str,
    count: usize,
    size: Vec2,
    mut show: impl FnMut(&mut Ui, usize, Rect),
) {
    const GAP: f32 = 16.0;
    /// Room at its ends for what's larger than it was.
    const OVER: f32 = 8.0;
    let available = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(available, size.y), Sense::hover());
    if !ui.is_rect_visible(area) {
        return;
    }
    let id = ui.scope_id().with(("row", name));
    let step = size.x + GAP;
    let furthest = (count as f32 * step - GAP - available).max(0.0);
    let offset: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let time = ui.style().animation_time * 2.0;
    let shown = ui
        .ctx()
        .animate_value_with_time(id.with("shown"), offset, time);

    let mut row = ui.new_child(UiBuilder::new().id_salt(name).max_rect(area));
    row.set_clip_rect(area.expand(OVER).intersect(ui.clip_rect()));
    let arrival = Arrival::of(ui, name);
    let first = ((shown - OVER) / step).max(0.0) as usize;
    let last = (((shown + available + OVER) / step).ceil() as usize).min(count);
    for index in first..last {
        let x = area.left() + index as f32 * step - shown;
        let rect = Rect::from_min_size(pos2(x, area.top()), size);
        arrival.show(&mut row, index, rect, |ui, rect| show(ui, index, rect));
    }

    let is_near = ui.rect_contains_pointer(area.expand2(vec2(24.0, OVER)));
    let strength = ui.ctx().animate_bool(id.with("near"), is_near);
    if strength == 0.0 {
        return;
    }
    let y = area.top() + size.y * 0.38;
    let mut arrow = |x: f32, symbol, label| {
        let before = ui.opacity();
        ui.multiply_opacity(strength);
        let is_clicked = row_arrow(ui, pos2(x, y), symbol, label);
        ui.set_opacity(before);
        is_clicked
    };
    let page = available * 0.85;
    let mut target = offset;
    if offset > OVER && arrow(area.left() + 6.0, Icon::ChevronLeft, "Back") {
        target -= page;
    }
    if offset < furthest - OVER && arrow(area.right() - 6.0, Icon::ChevronRight, "More") {
        target += page;
    }
    // It stops at the start of one of them.
    let target = (target / step).round() * step;
    ui.data_mut(|d| d.insert_temp(id, target.clamp(0.0, furthest)));
}

fn row_arrow(ui: &mut Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    round_button(ui, center, 36.0, symbol, label, |hover| {
        let ground = theme.raised.lerp_to_gamma(theme.bright, hover);
        (ground, theme.text)
    })
}

/// A round button over artwork.
pub fn round_arrow(ui: &mut Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    round_button(ui, center, 38.0, symbol, label, |hover| {
        let ground = Color32::from_black_alpha(160 + (60.0 * hover) as u8);
        (ground, Color32::WHITE)
    })
}

/// `colors` are those of its ground and its icon.
fn round_button(
    ui: &mut Ui,
    center: Pos2,
    size: f32,
    symbol: Icon,
    label: &str,
    colors: impl FnOnce(f32) -> (Color32, Color32),
) -> bool {
    let rect = Rect::from_center_size(center, Vec2::splat(size));
    let id = ui.scope_id().with((label, center.y as i32));
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let (ground, color) = colors(hover);
    let painter = ui.painter();
    painter.circle_filled(center, size / 2.0, ground);
    paint_icon(painter, center, symbol, 20.0, color);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Runs `add` in `rect`, without moving what's laid out around it.
pub fn inside<R>(
    ui: &mut Ui,
    id: impl egui::AsIdSalt,
    rect: Rect,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let layout = egui::Layout::top_down(egui::Align::Min);
    let builder = UiBuilder::new().id_salt(id).max_rect(rect).layout(layout);
    add(&mut ui.new_child(builder))
}

/// Things next to each other, all together in the middle of the page.
pub fn in_middle(ui: &mut Ui, id: impl egui::AsIdSalt, add: impl FnOnce(&mut Ui)) {
    let id = ui.scope_id().with(id);
    // Their width is known once they're there.
    let width: f32 = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    ui.horizontal(|ui| {
        ui.add_space(((ui.available_width() - width) / 2.0).max(0.0));
        let shown = ui.horizontal(add).response.rect.width();
        if (shown - width).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, shown));
            ui.ctx().request_discard("its middle is known now");
        }
    });
}

/// Buttons and words at the right of `rect`, the last of them first. Gives
/// where the first of them starts.
pub fn at_end(ui: &mut Ui, rect: Rect, add: impl FnOnce(&mut Ui)) -> f32 {
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let builder = UiBuilder::new()
        .id_salt("end")
        .max_rect(rect)
        .layout(layout);
    let mut end = ui.new_child(builder);
    add(&mut end);
    end.min_rect().left().min(rect.right())
}

/// Rows as in [`seen_rows`], with a line around all of them and between them.
pub fn framed_rows(ui: &mut Ui, height: f32, count: usize, mut show: impl FnMut(&mut Ui, usize)) {
    let line = Theme::of(ui.ctx()).line();
    framed(ui, |ui| {
        // The line below each is part of its height.
        seen_rows(ui, height, count, |ui, index| {
            let rect = ui.max_rect();
            if index + 1 < count {
                ui.painter()
                    .hline(rect.x_range(), rect.bottom() - 0.5, line);
            }
            show(ui, index);
        });
        ui.add_space(-1.0 - ui.spacing().item_spacing.y);
    });
}

/// Things that belong together, with a line around them.
pub fn framed<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let line = Theme::of(ui.ctx()).line();
    let frame = Frame::new().stroke(line).corner_radius(12);
    frame.show(ui, add).inner
}

/// A row on a hairline with its buttons at the right, the last of them first.
/// Also gives where the rest of it goes.
pub fn list_row(
    ui: &mut Ui,
    height: f32,
    buttons_width: f32,
    add_buttons: impl FnOnce(&mut Ui),
) -> (Response, Rect) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), height);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), theme.line());
    let buttons = rect.with_min_x(rect.right() - buttons_width);
    let builder = UiBuilder::new()
        .max_rect(buttons)
        .layout(egui::Layout::right_to_left(egui::Align::Center));
    // Not a scope: that would move where the next row goes.
    let mut ui = ui.new_child(builder);
    ui.spacing_mut().item_spacing.x = 2.0;
    add_buttons(&mut ui);
    (response, rect.with_max_x(buttons.left() - 12.0))
}

/// Passes over a row that can't be seen. Says whether it did.
pub fn is_unseen(ui: &mut Ui, height: f32) -> bool {
    let size = vec2(ui.available_width(), height);
    let is_unseen = !ui.is_rect_visible(Rect::from_min_size(ui.cursor().min, size));
    if is_unseen {
        ui.allocate_space(size);
    }
    is_unseen
}

/// Any number of rows as high as each other, of which only those that can be
/// seen are made.
pub fn seen_rows(ui: &mut Ui, height: f32, count: usize, mut show: impl FnMut(&mut Ui, usize)) {
    let size = vec2(ui.available_width(), height * count as f32);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let seen = ui.clip_rect();
    let row_at = |y: f32| ((y - area.top()) / height).max(0.0) as usize;
    for index in row_at(seen.top())..(row_at(seen.bottom()) + 1).min(count) {
        let top = area.top() + index as f32 * height;
        let row = Rect::from_min_size(pos2(area.left(), top), vec2(size.x, height));
        inside(ui, ("row", index), row, |ui| show(ui, index));
    }
}

/// What something is and more about it, on two lines in the middle of `rect`.
pub fn name_and_facts(ui: &Ui, rect: Rect, name: &str, facts: &str, color: Color32) {
    let theme = Theme::of(ui.ctx());
    let (painter, width) = (ui.painter(), rect.width());
    let at = pos2(rect.left(), rect.center().y - 21.0);
    paint_line(painter, at, name, theme::medium(14.0), theme.text, width);
    let at = at + vec2(0.0, 22.0);
    paint_line(painter, at, facts, theme::sans(12.5), color, width);
}

/// Lines of words in the middle of `rect`, each as high as said, with so much
/// room `below` them. Gives where that is.
pub fn words_in_middle(ui: &Ui, rect: Rect, lines: &[(Arc<Galley>, f32)], below: f32) -> Rect {
    const GAP: f32 = 2.0;
    let height: f32 = lines.iter().map(|(_, height)| height + GAP).sum();
    let mut top = rect.center().y - (height - GAP + below) / 2.0;
    for (words, height) in lines {
        let at = pos2(rect.left(), top + ((height - words.size().y) / 2.0).floor());
        let color = Theme::of(ui.ctx()).text;
        ui.painter().galley(at, Arc::clone(words), color);
        top += height + GAP;
    }
    let rect = rect.with_min_y(top - GAP);
    rect.with_max_y(rect.top() + below)
}

/// The same, larger: a title and facts as the lists of a page have them.
pub fn title_and_facts(ui: &Ui, rect: Rect, title: &str, facts: &str) {
    let theme = Theme::of(ui.ctx());
    let (painter, width) = (ui.painter(), rect.width());
    let at = pos2(rect.left(), rect.center().y - 23.0);
    let font = theme::medium(16.0);
    paint_in_line(painter, at, 24.0, title, font, theme.text, width);
    let at = at + vec2(0.0, 26.0);
    let font = theme::sans(14.0);
    paint_in_line(painter, at, 20.0, facts, font, theme.muted, width);
}

/// Rows with a hairline above the first and below each.
pub fn lined_rows(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let y = ui.cursor().top();
    let line = Theme::of(ui.ctx()).line();
    ui.painter().hline(ui.max_rect().x_range(), y, line);
    ui.add_space(1.0);
    ui.scope(|ui| {
        // Below each is its hairline.
        ui.spacing_mut().item_spacing.y = 1.0;
        add(ui);
    });
}

/// Rows of [`list_row`]s, one right below the other.
pub fn rows(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        add(ui);
    });
}
