//! Where things go: grids, rows that move sideways, lists.

use std::sync::Arc;

use egui::scroll_area::ScrollBarVisibility;
use egui::{
    Color32, CursorIcon, Direction, FocusDirection, Frame, Galley, Pos2, Rect, Response, Role,
    Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::paint::{ease, paint_icon, paint_in_line, paint_waiting};
use super::steps::{REACH, stepped_to};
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
/// those that can be seen, or soon. `height` tells how high one is for its width.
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
    let seen = ui.clip_rect().expand2(vec2(0.0, REACH));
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

/// Where the arrows that move a row are.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Arrows {
    /// At its ends, while it's pointed at.
    AtEnds,
    /// On the pictures there, whenever there are more: they're as wide as a
    /// screen for their height.
    OnPictures,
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
/// there while it's pointed at. So does a wheel that goes sideways.
pub fn row(
    ui: &mut Ui,
    name: &str,
    count: usize,
    size: Vec2,
    show: impl FnMut(&mut Ui, usize, Rect),
) {
    row_of(ui, name, count, size, (16.0, Arrows::AtEnds), show);
}

/// The same for episodes to go on with, a little further apart.
pub fn episode_row(
    ui: &mut Ui,
    name: &str,
    count: usize,
    size: Vec2,
    show: impl FnMut(&mut Ui, usize, Rect),
) {
    row_of(ui, name, count, size, (20.0, Arrows::OnPictures), show);
}

fn row_of(
    ui: &mut Ui,
    name: &str,
    count: usize,
    size: Vec2,
    (gap, arrows): (f32, Arrows),
    mut show: impl FnMut(&mut Ui, usize, Rect),
) {
    /// Room around it for what's larger than it was.
    const OVER: f32 = 8.0;
    let over = match arrows {
        Arrows::AtEnds => vec2(0.0, OVER),
        Arrows::OnPictures => vec2(OVER, OVER),
    };
    let available = ui.available_width();
    let (area, _) = ui.allocate_exact_size(vec2(available, size.y), Sense::hover());
    if !ui.is_rect_visible(area.expand2(vec2(0.0, REACH))) {
        return;
    }
    let id = ui.scope_id().with(("row", name));
    let step = size.x + gap;
    let furthest = (count as f32 * step - gap - available).max(0.0);
    let kept: f32 = ui.data(|d| d.get_temp(id)).unwrap_or(0.0);
    let turned = if ui.rect_contains_pointer(area) {
        sideways(ui)
    } else {
        0.0
    };
    let offset = (kept + turned).clamp(0.0, furthest);
    // What a hand moves follows it at once.
    let time = if turned == 0.0 {
        ui.style().animation_time * 2.0
    } else {
        0.0
    };
    let shown = ui
        .ctx()
        .animate_value_with_time(id.with("shown"), offset, time);

    let mut row = ui.new_child(UiBuilder::new().id_salt(name).max_rect(area));
    row.set_clip_rect(area.expand2(over).intersect(ui.clip_rect()));
    let arrival = Arrival::of(ui, name);
    let first = ((shown - OVER) / step).max(0.0) as usize;
    let last = (((shown + available + OVER) / step).ceil() as usize).min(count);
    // Also the ones next to those: a key can go on to them.
    for index in first.saturating_sub(1)..(last + 1).min(count) {
        let x = area.left() + index as f32 * step - shown;
        let rect = Rect::from_min_size(pos2(x, area.top()), size);
        arrival.show(&mut row, index, rect, |ui, rect| show(ui, index, rect));
    }

    let reached = reached_by_key(ui, area.expand2(vec2(step, 0.0)));

    let is_near =
        arrows == Arrows::OnPictures || ui.rect_contains_pointer(area.expand2(vec2(24.0, OVER)));
    let near = ui.ctx().animate_bool(id.with("near"), is_near);
    let mut arrow = |has_more: bool, x: f32, symbol, label: &str| {
        let has_more = ui.ctx().animate_bool(id.with(label), has_more);
        let strength = near * has_more;
        if strength == 0.0 {
            return false;
        }
        let before = ui.opacity();
        ui.multiply_opacity(strength);
        let is_clicked = match arrows {
            Arrows::AtEnds => {
                let center = pos2(x, area.top() + size.y * 0.38);
                row_arrow(ui, center, symbol, label)
            }
            Arrows::OnPictures => {
                let center = pos2(x, area.top() + size.x * 9.0 / 32.0);
                picture_arrow(ui, center, symbol, label)
            }
        };
        ui.set_opacity(before);
        is_clicked
    };
    let (inset, page) = match arrows {
        Arrows::AtEnds => (6.0, available * 0.85),
        Arrows::OnPictures => (24.0, step.max((available / step).floor() * step)),
    };
    let mut target = offset;
    let whole = |offset: f32| whole_step(offset, step, furthest);
    if let Some(at) = reached {
        let start = ((at.x - area.left() + shown) / step).floor() * step;
        if start < offset {
            target = whole(start);
        } else if start + size.x > offset + available {
            target = (start + size.x - available).clamp(0.0, furthest);
        }
    }
    let (has_before, has_after) = (offset > 2.0, offset < furthest - 2.0);
    if arrow(has_before, area.left() + inset, Icon::ChevronLeft, "Back") {
        target = whole(offset - page);
    }
    if arrow(has_after, area.right() - inset, Icon::ChevronRight, "More") {
        target = whole(offset + page);
    }
    ui.data_mut(|d| d.insert_temp(id, target));
}

/// How far a wheel or a touchpad goes sideways, taken from what's around. One
/// that rather goes up or down is the page's.
fn sideways(ui: &Ui) -> f32 {
    ui.input_mut(|i| {
        let by = i.smooth_scroll_delta;
        if by.x.abs() <= by.y.abs() {
            return 0.0;
        }
        i.smooth_scroll_delta.x = 0.0;
        -by.x
    })
}

/// The middle of what the keyboard has just gone to, if that's in `area`.
fn reached_by_key(ui: &Ui, area: Rect) -> Option<Pos2> {
    if let Some(reached) = stepped_to(ui) {
        return Some(reached.center()).filter(|at| area.contains(*at));
    }
    let id = ui.memory(|m| {
        let is_by_key = m.focused_via()? != FocusDirection::None;
        m.focused().filter(|_| is_by_key)
    })?;
    let reached = ui.ctx().read_response(id)?;
    let at = reached.rect.center();
    let is_here = reached.layer_id == ui.layer_id() && area.contains(at);
    (is_here && reached.gained_focus()).then_some(at)
}

/// Where a row stops: at the start of one of its things, or at its end.
fn whole_step(offset: f32, step: f32, furthest: f32) -> f32 {
    ((offset / step).round() * step).clamp(0.0, furthest)
}

fn row_arrow(ui: &mut Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    round_button(ui, center, [36.0, 20.0], symbol, label, |hover| {
        let ground = theme.raised.lerp_to_gamma(theme.bright, hover);
        (ground, theme.text)
    })
}

fn picture_arrow(ui: &mut Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let line = Stroke::new(1.0, theme.over_art(0.1));
    let is_clicked = round_button(ui, center, [40.0, 20.0], symbol, label, |hover| {
        let ground = theme.under_art(0.6 + 0.2 * hover);
        (ground, theme.over_art(0.85 + 0.15 * hover))
    });
    ui.painter().circle_stroke(center, 19.5, line);
    is_clicked
}

/// A round button over artwork.
pub fn round_arrow(ui: &mut Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    round_button(ui, center, [32.0, 16.0], symbol, label, |hover| {
        let ground = theme.glass().lerp_to_gamma(theme.under_art(0.7), hover);
        (ground, theme.text)
    })
}

/// `sizes` are its own and its icon's, `colors` those of its ground and its
/// icon.
fn round_button(
    ui: &mut Ui,
    center: Pos2,
    [size, icon]: [f32; 2],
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
    paint_icon(painter, center, symbol, icon, color);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// How far a row of words was moved sideways: whether there are more of them
/// at its ends, and how far it still has to go.
#[derive(Clone, Copy, Default, PartialEq)]
struct Moved {
    has_before: bool,
    has_after: bool,
    by: f32,
}

/// Words in one line, however many there are. It fades out where there are
/// more, with an arrow to them.
pub fn word_row(ui: &mut Ui, name: &str, height: f32, gap: f32, add: impl FnOnce(&mut Ui)) {
    const ARROW: f32 = 36.0;
    const FADE: f32 = 48.0;
    let size = vec2(ui.available_width(), height);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let id = ui.scope_id().with(("words", name));
    let before: Moved = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let mut moved = before;
    let mut space = area;
    if before.has_before {
        space.min.x += ARROW;
    }
    if before.has_after {
        space.max.x -= ARROW;
    }
    let shown = inside(ui, name, space, |ui| {
        let row = egui::ScrollArea::horizontal()
            .id_salt(name)
            .scroll_bar_visibility(ScrollBarVisibility::AlwaysHidden);
        row.show(ui, |ui| {
            ui.scroll_with_delta(vec2(-std::mem::take(&mut moved.by), 0.0));
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            ui.allocate_ui_with_layout(vec2(0.0, height), layout, |ui| {
                ui.spacing_mut().item_spacing.x = gap;
                add(ui);
            });
        })
    });
    let offset = shown.state.clamped_offset().x;
    moved.has_before = offset > 2.0;
    moved.has_after = offset + shown.inner_rect.width() < shown.content_size.x - 2.0;

    let ground = Theme::of(ui.ctx()).background;
    let clear = Color32::TRANSPARENT;
    let fade = |rect, colors| {
        let shape = Shape::gradient_rect(rect, Direction::LeftToRight, colors);
        ui.painter().add(shape);
    };
    let page = (space.width() * 0.7).max(200.0);
    if before.has_before {
        fade(space.with_max_x(space.left() + FADE), [ground, clear]);
    }
    if before.has_after {
        fade(space.with_min_x(space.right() - FADE), [clear, ground]);
    }
    let middle = area.center().y;
    if before.has_before {
        let center = pos2(area.left() + 16.0, middle);
        if word_arrow(ui, center, Icon::ChevronLeft, "Back") {
            moved.by = -page;
        }
    }
    if before.has_after {
        let center = pos2(area.right() - 16.0, middle);
        if word_arrow(ui, center, Icon::ChevronRight, "More") {
            moved.by = page;
        }
    }
    if moved != before {
        ui.data_mut(|d| d.insert_temp(id, moved));
        ui.request_repaint();
    }
}

fn word_arrow(ui: &mut Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    round_button(ui, center, [32.0, 16.0], symbol, label, |hover| {
        let color = theme.muted.lerp_to_gamma(theme.text, hover);
        (theme.ink(0.06 * hover), color)
    })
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

/// Room for something this high with a thin line around it.
pub fn card(ui: &mut Ui, height: f32) -> Rect {
    const RADIUS: u8 = 12;
    let size = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let line = Theme::of(ui.ctx()).line();
    ui.painter()
        .rect_stroke(rect, RADIUS, line, StrokeKind::Inside);
    rect
}

/// Rows in a card with a hairline between them, each this high: those that can
/// be seen are shown, each where it is.
pub fn card_rows(ui: &mut Ui, height: f32, count: usize, mut show: impl FnMut(&mut Ui, usize)) {
    if count == 0 {
        return;
    }
    let step = height + 1.0;
    let inner = card(ui, step * count as f32 + 1.0).shrink(1.0);
    let line = Theme::of(ui.ctx()).line();
    let seen = ui.clip_rect();
    let row_at = |y: f32| ((y - inner.top()) / step).max(0.0) as usize;
    for index in row_at(seen.top())..(row_at(seen.bottom()) + 1).min(count) {
        let top = inner.top() + index as f32 * step;
        let row = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), height));
        inside(ui, ("row", index), row, |ui| show(ui, index));
        if index + 1 < count {
            ui.painter().hline(row.x_range(), row.bottom() + 0.5, line);
        }
    }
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

/// Things in a row that's no higher than they are, or `height`.
pub fn low_row<R>(ui: &mut Ui, height: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    ui.scope(|ui| {
        ui.spacing_mut().interact_size.y = height;
        ui.horizontal(add).inner
    })
    .inner
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_stops_at_its_things_and_at_its_end() {
        assert_eq!(whole_step(200.0, 176.0, 500.0), 176.0);
        assert_eq!(whole_step(-90.0, 176.0, 500.0), 0.0);
        // Also where that's less than half a thing further.
        assert_eq!(whole_step(420.0, 420.0, 120.0), 120.0);
        assert_eq!(whole_step(600.0, 176.0, 580.0), 528.0);
        assert_eq!(whole_step(700.0, 176.0, 580.0), 580.0);
    }

    /// Shows a row of three things of 400 in a window 1120 wide, and gives
    /// where the last of them is.
    fn last_of(ui: &egui::Context, events: Vec<egui::Event>) -> Rect {
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, vec2(1120.0, 400.0))),
            events,
            ..egui::RawInput::default()
        };
        let mut last = Rect::NOTHING;
        let mut shown = ui.run_ui(input, |ui| {
            ui.style_mut().animation_time = 0.0;
            episode_row(ui, "row", 3, vec2(400.0, 200.0), |ui, index, rect| {
                ui.interact(rect, ui.scope_id().with(index), Sense::click());
                last = rect;
            });
        });
        shown.textures_delta.clear();
        last
    }

    fn key(key: egui::Key) -> Vec<egui::Event> {
        let event = |pressed| egui::Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        vec![event(true), event(false)]
    }

    #[test]
    fn a_row_follows_the_keyboard_to_its_end() {
        let ui = egui::Context::default();
        theme::Theme::default().apply(&ui, false);
        theme::install_fonts(&ui);
        let before = last_of(&ui, Vec::new());
        for _ in 0..3 {
            last_of(&ui, key(egui::Key::Tab));
        }
        for _ in 0..5 {
            last_of(&ui, Vec::new());
        }
        let after = last_of(&ui, Vec::new());
        assert!(before.right() > 1120.0);
        assert!(after.right() <= 1120.0, "{after:?}");
    }
}
