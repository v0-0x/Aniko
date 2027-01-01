//! The few charts there are: numbers in tiles, bars by month, bars by name,
//! and a bar in parts.

use egui::{Align2, Color32, Rect, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

use super::theme::{self, Theme};
use super::widgets::{Hint, fit_text, paint_in_line};

/// A number, what it counts, and more about it.
pub struct Tile {
    pub value: String,
    pub label: &'static str,
    pub detail: String,
}

/// Four beside each other, or two where there isn't room for them.
pub fn tiles(ui: &mut Ui, tiles: &[Tile]) {
    const HEIGHT: f32 = 116.0;
    const SIDE: f32 = 21.0;
    let theme = Theme::of(ui.ctx());
    in_columns(ui, tiles.len(), HEIGHT, |ui, index, rect| {
        let tile = &tiles[index];
        let painter = ui.painter();
        card(ui, rect);
        let width = rect.width() - 2.0 * SIDE;
        let line = |y, height, text: &str, font, color| {
            let at = rect.min + vec2(SIDE, y);
            paint_in_line(painter, at, height, text, font, color, width);
        };
        line(17.0, 40.0, &tile.value, theme::bold(36.0), theme.text);
        line(65.0, 18.0, tile.label, theme::medium(12.0), theme.muted);
        line(83.0, 16.0, &tile.detail, theme::sans(12.0), theme.faint);
    });
}

/// The outline of something on its own.
pub fn card(ui: &Ui, rect: Rect) {
    let line = Theme::of(ui.ctx()).line();
    ui.painter()
        .rect_stroke(rect, 12.0, line, StrokeKind::Inside);
}

/// Lays tiles out four beside each other, or two where the window is narrow.
pub fn in_columns(
    ui: &mut Ui,
    count: usize,
    height: f32,
    mut show: impl FnMut(&mut Ui, usize, Rect),
) {
    const GAP: f32 = 12.0;
    let columns = if is_wide(ui) { 4 } else { 2 };
    let available = ui.available_width();
    let width = (available - GAP * (columns - 1) as f32) / columns as f32;
    let step = vec2(width + GAP, height + GAP);
    let rows = count.div_ceil(columns) as f32;
    let size = vec2(available, (rows * step.y - GAP).max(0.0));
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    for index in 0..count {
        let cell = vec2((index % columns) as f32, (index / columns) as f32);
        let rect = Rect::from_min_size(area.min + cell * step, vec2(width, height));
        show(ui, index, rect);
    }
}

/// Whether there's room for two parts of a page beside each other.
pub fn is_wide(ui: &Ui) -> bool {
    ui.ctx().content_rect().width() >= 1024.0
}

/// A bar of a chart by month.
pub struct Bar {
    /// Below it.
    pub label: String,
    pub height: f64,
    /// Its value above it, if it's the highest.
    pub peak: String,
    /// Its value and more, while it's pointed at.
    pub value: String,
    pub detail: String,
}

/// How a chart by month is drawn.
struct Shape {
    /// Before the bars, for the scale.
    scale: f32,
    /// Above the highest bar, for what's said about it.
    room: f32,
    height: f32,
    /// The widest a bar is, and how much of its month otherwise.
    bar: f32,
    share: f32,
    /// How much of a bar is left while another one is pointed at.
    faded: f32,
    label: egui::FontId,
}

/// Upright bars from one line, with a scale beside them. Each says what it
/// stands for while it's pointed at.
pub fn scaled_bars(ui: &mut Ui, bars: &[Bar]) {
    let most = bars.iter().map(|bar| bar.height).fold(0.0, f64::max);
    let ticks = ticks(most);
    let shape = Shape {
        scale: 44.0,
        room: 56.0,
        height: 192.0,
        bar: 24.0,
        share: 1.0,
        faded: 0.6,
        label: theme::sans(11.0),
    };
    months(ui, bars, &shape, &ticks);
}

/// The same without the scale: the highest says its value.
pub fn bars(ui: &mut Ui, bars: &[Bar]) {
    let shape = Shape {
        scale: 0.0,
        room: 56.0,
        height: 135.0,
        bar: 20.0,
        share: 0.5,
        faded: 0.5,
        label: theme::medium(12.0),
    };
    months(ui, bars, &shape, &[]);
}

fn months(ui: &mut Ui, bars: &[Bar], shape: &Shape, ticks: &[f64]) {
    const LABEL: f32 = 16.5;
    const ABOVE_LABEL: f32 = 8.0;
    let theme = Theme::of(ui.ctx());
    let height = shape.room + shape.height + ABOVE_LABEL + LABEL;
    let size = vec2(ui.available_width(), height);
    let (area, response) = ui.allocate_exact_size(size, Sense::hover());
    let ground = area.top() + shape.room + shape.height;
    let rect = area.with_min_x(area.left() + shape.scale);
    let highest = bars.iter().map(|bar| bar.height).fold(0.0, f64::max);
    let most = ticks.last().copied().unwrap_or(highest).max(1e-9);
    let painter = ui.painter();
    for tick in ticks {
        let y = ground - (tick / most) as f32 * shape.height;
        let strength = if *tick == 0.0 { 0.2 } else { 0.06 };
        let line = Rect::from_min_size(pos2(rect.left(), y - 1.0), vec2(rect.width(), 1.0));
        painter.rect_filled(line, 0.0, theme.ink(strength));
        let at = pos2(rect.left() - 12.0, y);
        let font = theme::mono(11.0);
        painter.text(at, Align2::RIGHT_CENTER, tick, font, theme.faint);
    }
    if ticks.is_empty() {
        let line = Rect::from_min_size(pos2(rect.left(), ground), vec2(rect.width(), 1.0));
        painter.rect_filled(line, 0.0, theme.strong);
    }

    let step = rect.width() / bars.len().max(1) as f32;
    let pointed = response
        .hover_pos()
        .filter(|at| at.x >= rect.left() && at.y <= ground)
        .map(|at| ((at.x - rect.left()) / step) as usize)
        .filter(|index| *index < bars.len());
    let peak = bars.iter().position(|bar| bar.height == highest);
    for (index, bar) in bars.iter().enumerate() {
        let center = rect.left() + step * (index as f32 + 0.5);
        let mut height = (bar.height / most) as f32 * shape.height;
        if bar.height > 0.0 {
            height = height.max(2.0);
        }
        let is_pointed = pointed == Some(index);
        let strength = if pointed.is_none() || is_pointed {
            1.0
        } else {
            shape.faded
        };
        let width = (step * shape.share).min(shape.bar);
        let foot = pos2(center - width / 2.0, ground - height);
        let block = Rect::from_min_size(foot, vec2(width, height));
        painter.rect_filled(block, 0.0, theme.accent.gamma_multiply(strength));
        let is_lit = is_pointed && ticks.is_empty();
        let color = if is_lit { theme.text } else { theme.faint };
        let below = pos2(center, ground + ABOVE_LABEL + LABEL / 2.0);
        let font = shape.label.clone();
        painter.text(below, Align2::CENTER_CENTER, &bar.label, font, color);
        if pointed.is_none() && peak == Some(index) && !bar.peak.is_empty() {
            let above = pos2(center, block.top() - 14.0);
            let font = theme::sans(11.0);
            painter.text(above, Align2::CENTER_CENTER, &bar.peak, font, theme.text);
        }
    }
    if let Some((index, bar)) = pointed.and_then(|index| Some((index, bars.get(index)?))) {
        let left = rect.left() + step * index as f32;
        let top = ground - (bar.height / most) as f32 * shape.height;
        // Those at the ends stay inside the chart.
        let (side, x) = if index < 2 {
            (Align2::LEFT_BOTTOM, left)
        } else if index + 2 >= bars.len() {
            (Align2::RIGHT_BOTTOM, left + step)
        } else {
            (Align2::CENTER_BOTTOM, left + step / 2.0)
        };
        readout(ui, side, pos2(x, top - 8.0), bar);
    }
}

/// The numbers of a scale from 0 to `most` or over: whole, round and few.
fn ticks(most: f64) -> Vec<f64> {
    if most <= 0.0 {
        return vec![0.0, 1.0];
    }
    let least = most / 3.0;
    let power = 10f64.powf(least.log10().floor());
    let steps = [1.0, 2.0, 2.5, 5.0].map(|n| n * power);
    let step = steps.into_iter().find(|step| *step >= least);
    let step = step.unwrap_or(10.0 * power).round().max(1.0);
    let count = (most / step).ceil() as u32;
    (0..=count).map(|n| f64::from(n) * step).collect()
}

/// What a bar stands for, one of its corners or sides at `at`.
fn readout(ui: &Ui, side: Align2, at: egui::Pos2, bar: &Bar) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let value = painter.layout_no_wrap(bar.value.clone(), theme::bold(14.0), theme.text);
    let detail = painter.layout_no_wrap(bar.detail.clone(), theme::sans(12.0), theme.muted);
    let size = vec2(value.size().x.max(detail.size().x) + 26.0, 54.0);
    let rect = side.anchor_size(at, size);
    painter.rect_filled(rect, 0.0, theme.background);
    let stroke = Stroke::new(1.0, theme.strong);
    painter.rect_stroke(rect, 0.0, stroke, StrokeKind::Inside);
    let line = |y: f32, galley: std::sync::Arc<egui::Galley>, color| {
        let at = rect.min + vec2(13.0, y - galley.size().y / 2.0);
        painter.galley(at, galley, color);
    };
    line(19.0, value, theme.text);
    line(37.0, detail, theme.muted);
}

/// What a chart shows, as rows of words: the first of each at the left, the
/// others at the right of their column.
pub fn table<const N: usize>(ui: &mut Ui, head: Option<[&str; N]>, rows: &[[String; N]]) {
    const HEAD: f32 = 24.0;
    const ROW: f32 = 32.0;
    let theme = Theme::of(ui.ctx());
    let font = |is_head| {
        if is_head {
            theme::medium(12.0)
        } else {
            theme::sans(14.0)
        }
    };
    let ends = column_ends(ui, head, rows, font);
    let row = |ui: &mut Ui, cells: [&str; N], height: f32, line: f32, is_head: bool| {
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        for (index, cell) in cells.into_iter().enumerate() {
            let color = match (is_head, index) {
                (true, _) => theme.faint,
                (false, 2) => theme.muted,
                (false, _) => theme.text,
            };
            let (x, side) = if index == 0 {
                (rect.left(), Align2::LEFT_CENTER)
            } else {
                (rect.left() + ends[index], Align2::RIGHT_CENTER)
            };
            let at = pos2(x, rect.top() + line);
            ui.painter().text(at, side, cell, font(is_head), color);
        }
        rect
    };
    if let Some(head) = head {
        row(ui, head, HEAD, 8.0, true);
    }
    for (index, cells) in rows.iter().enumerate() {
        let cells = std::array::from_fn(|index| cells[index].as_str());
        // All but the last have a line below them.
        let is_last = index + 1 == rows.len();
        let line = if is_last { 0.0 } else { 1.0 };
        let rect = row(ui, cells, ROW + line, ROW / 2.0, false);
        if !is_last {
            let y = rect.bottom() - 0.5;
            ui.painter().hline(rect.x_range(), y, theme.line());
        }
    }
}

/// Where a table's columns end. The room is theirs in proportion to the
/// longest of their words, like in a browser.
fn column_ends<const N: usize>(
    ui: &Ui,
    head: Option<[&str; N]>,
    rows: &[[String; N]],
    font: impl Fn(bool) -> egui::FontId,
) -> [f32; N] {
    let wide = |text: &str, is_head| {
        let (text, color) = (text.to_owned(), Color32::PLACEHOLDER);
        let galley = ui.painter().layout_no_wrap(text, font(is_head), color);
        galley.size().x
    };
    let widths: [f32; N] = std::array::from_fn(|column| {
        let head = head.map_or(0.0, |head| wide(head[column], true));
        let cells = rows.iter().map(|row| wide(&row[column], false));
        cells.fold(head, f32::max)
    });
    let room = ui.available_width() / widths.iter().sum::<f32>().max(1.0);
    std::array::from_fn(|column| widths[..=column].iter().sum::<f32>() * room)
}

/// Bars that lie, one for each name, with how many: each `height` high, and
/// `gap` between their rows.
pub fn named_bars(ui: &mut Ui, bars: &[(String, usize)], height: f32, gap: f32) {
    const NAME: f32 = 104.0;
    const BEFORE: f32 = 12.0;
    const LONGEST: f32 = 0.85;
    let theme = Theme::of(ui.ctx());
    let most = bars.iter().map(|(_, n)| *n).max().unwrap_or(1).max(1);
    for (index, (name, count)) in bars.iter().enumerate() {
        if index > 0 {
            ui.add_space(gap);
        }
        let size = vec2(ui.available_width(), 20.0);
        let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
        response.hint(format!("{name}: {count} anime"));
        let painter = ui.painter();
        let font = theme::sans(14.0);
        paint_in_line(painter, rect.min, 20.0, name, font, theme.muted, NAME);
        let room = (rect.width() - NAME - BEFORE) * LONGEST;
        let width = (room * *count as f32 / most as f32).max(2.0);
        let left = rect.left() + NAME + BEFORE;
        let center = pos2(left + width / 2.0, rect.center().y);
        let bar = Rect::from_center_size(center, vec2(width, height));
        painter.rect_filled(bar, 0.0, theme.accent);
        let at = pos2(bar.right() + 8.0, rect.center().y);
        let font = theme::sans(12.0);
        painter.text(at, Align2::LEFT_CENTER, count, font, theme.muted);
    }
}

pub struct Part {
    pub name: &'static str,
    pub count: usize,
    pub color: Color32,
}

/// One bar cut into what it's made of, and what each part is below it. The
/// others fade while one is pointed at.
pub fn parts_bar(ui: &mut Ui, parts: &[Part]) {
    const GAP: f32 = 2.0;
    const LEAST: f32 = 3.0;
    let id = ui.scope_id().with("pointed part");
    let pointed: Option<usize> = ui.data(|d| d.get_temp(id)).flatten();
    let mut now = None;
    let strength = |index| {
        if pointed.is_none_or(|p| p == index) {
            1.0
        } else {
            0.5
        }
    };

    let total: usize = parts.iter().map(|part| part.count).sum();
    let size = vec2(ui.available_width(), 24.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let room = rect.width() - GAP * (parts.len() as f32 - 1.0);
    let is_small = |part: &Part| room * (part.count as f32) < LEAST * total as f32;
    // What's left by those that are wider than they'd be.
    let small = parts.iter().filter(|part| is_small(part)).count();
    let large = parts.iter().filter(|part| !is_small(part));
    let large: usize = large.map(|part| part.count).sum();
    let room = room - LEAST * small as f32;
    let mut left = rect.left();
    for (index, part) in parts.iter().enumerate() {
        let width = if is_small(part) {
            LEAST
        } else {
            room * part.count as f32 / large as f32
        };
        let piece = Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height()));
        let color = part.color.gamma_multiply(strength(index));
        ui.painter().rect_filled(piece, 0.0, color);
        if response.hover_pos().is_some_and(|at| piece.contains(at)) {
            now = Some(index);
        }
        left += width + GAP;
    }
    ui.add_space(20.0);
    legend(ui, parts, strength);
    if now != pointed {
        ui.data_mut(|d| d.insert_temp(id, now));
        ui.request_repaint();
    }
}

/// What each part is and how many, three beside each other.
fn legend(ui: &mut Ui, parts: &[Part], strength: impl Fn(usize) -> f32) {
    const COLUMNS: usize = 3;
    const ROW: f32 = 20.0;
    const GAP: Vec2 = vec2(24.0, 8.0);
    let theme = Theme::of(ui.ctx());
    let rows = parts.len().div_ceil(COLUMNS) as f32;
    let size = vec2(ui.available_width(), rows * (ROW + GAP.y) - GAP.y);
    let (area, _) = ui.allocate_exact_size(size, Sense::hover());
    let width = (area.width() - GAP.x * (COLUMNS - 1) as f32) / COLUMNS as f32;
    for (index, part) in parts.iter().enumerate() {
        let cell = vec2((index % COLUMNS) as f32, (index / COLUMNS) as f32);
        let at = area.min + cell * vec2(width + GAP.x, ROW + GAP.y);
        let rect = Rect::from_min_size(at, vec2(width, ROW));
        let strength = strength(index);
        let painter = ui.painter();
        let dot = Rect::from_min_size(at + vec2(0.0, 5.0), Vec2::splat(10.0));
        painter.rect_filled(dot, 2.0, part.color.gamma_multiply(strength));
        let color = theme.text.gamma_multiply(strength);
        let count = part.count.to_string();
        let font = theme::medium(14.0);
        let count = painter.text(
            rect.right_center(),
            Align2::RIGHT_CENTER,
            count,
            font,
            color,
        );
        let color = theme.muted.gamma_multiply(strength);
        let room = count.left() - rect.left() - 26.0;
        let name = fit_text(painter, part.name, theme::sans(14.0), color, room, 1);
        let at = rect.left_center() + vec2(18.0, -name.size().y / 2.0);
        painter.galley(at, name, color);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scales_are_round() {
        assert_eq!(ticks(0.0), [0.0, 1.0]);
        assert_eq!(ticks(2.0), [0.0, 1.0, 2.0]);
        assert_eq!(ticks(12.0), [0.0, 5.0, 10.0, 15.0]);
        assert_eq!(ticks(140.0), [0.0, 50.0, 100.0, 150.0]);
    }
}
