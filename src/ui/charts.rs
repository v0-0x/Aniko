//! The few charts there are: numbers in tiles, bars by month, bars by name,
//! and a bar in parts.

use egui::{Align2, Color32, FontId, Rect, Sense, Stroke, StrokeKind, Ui, pos2, vec2};

use super::theme::{self, Theme};
use super::widgets::{fit_text, grid};

/// Between the parts of a bar.
const GAP: f32 = 2.0;

/// A number, what it counts, and more about it.
pub struct Tile {
    pub value: String,
    pub label: &'static str,
    pub detail: String,
}

pub fn tiles(ui: &mut Ui, tiles: &[Tile]) {
    let theme = Theme::of(ui.ctx());
    // As many as there are fill the row, unless it's too narrow for them.
    let share = ui.available_width() / tiles.len().max(1) as f32 - 18.0;
    let height = |_| 118.0;
    grid(
        ui,
        tiles.len(),
        share.max(200.0),
        height,
        |ui, index, rect| {
            let tile = &tiles[index];
            let painter = ui.painter();
            painter.rect_stroke(rect, theme::RADIUS, theme.line(), StrokeKind::Inside);
            let width = rect.width() - 36.0;
            let line = |y, text: &str, font: FontId, color| {
                let galley = fit_text(painter, text, font, color, width, 1);
                painter.galley(rect.min + vec2(18.0, y), galley, color);
            };
            line(16.0, &tile.value, theme::bold(34.0), theme.text);
            line(64.0, tile.label, theme::medium(13.0), theme.muted);
            line(85.0, &tile.detail, theme::sans(12.0), theme.faint);
        },
    );
}

/// A bar of a chart by month.
pub struct Bar {
    /// Below it.
    pub label: String,
    pub height: f64,
    /// Its value and more, while it's pointed at.
    pub value: String,
    pub detail: String,
}

/// Upright bars from one line. The highest says its value; each says its own
/// while it's pointed at.
pub fn bars(ui: &mut Ui, bars: &[Bar]) {
    const READOUT: f32 = 56.0;
    const PLOT: f32 = 150.0;
    const LABELS: f32 = 26.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), READOUT + PLOT + LABELS);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let most = bars.iter().map(|bar| bar.height).fold(0.0, f64::max);
    let highest = bars.iter().position(|bar| most > 0.0 && bar.height == most);
    let step = rect.width() / bars.len().max(1) as f32;
    let pointed = response
        .hover_pos()
        .map(|at| (((at.x - rect.left()) / step) as usize).min(bars.len().saturating_sub(1)));

    let painter = ui.painter();
    let ground = rect.bottom() - LABELS;
    painter.hline(rect.x_range(), ground, Stroke::new(1.0, theme.ink(0.2)));
    for (index, bar) in bars.iter().enumerate() {
        let center = rect.left() + step * (index as f32 + 0.5);
        let share = if most > 0.0 { bar.height / most } else { 0.0 };
        let mut height = share as f32 * PLOT;
        if bar.height > 0.0 {
            height = height.max(2.0);
        }
        let width = (step * 0.5).min(26.0);
        let shape = Rect::from_min_max(
            pos2(center - width / 2.0, ground - height),
            pos2(center + width / 2.0, ground),
        );
        let is_pointed = pointed == Some(index);
        let strength = if pointed.is_none() || is_pointed {
            1.0
        } else {
            0.5
        };
        let corners = egui::CornerRadius {
            nw: 3,
            ne: 3,
            sw: 0,
            se: 0,
        };
        painter.rect_filled(shape, corners, theme.accent.gamma_multiply(strength));
        let color = if is_pointed { theme.text } else { theme.faint };
        let below = pos2(center, ground + 8.0);
        let font = theme::sans(12.0);
        painter.text(below, Align2::CENTER_TOP, &bar.label, font, color);
        if pointed.is_none() && highest == Some(index) {
            let above = shape.center_top() - vec2(0.0, 6.0);
            let font = theme::sans(12.0);
            painter.text(above, Align2::CENTER_BOTTOM, &bar.value, font, theme.text);
        }
    }
    if let Some(bar) = pointed.and_then(|index| bars.get(index)) {
        let index = pointed.unwrap_or(0) as f32;
        readout(ui, rect, rect.left() + step * (index + 0.5), bar);
    }
}

/// What a bar stands for, over the chart.
fn readout(ui: &Ui, chart: Rect, center: f32, bar: &Bar) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let value = painter.layout_no_wrap(bar.value.clone(), theme::bold(14.0), theme.text);
    let detail = painter.layout_no_wrap(bar.detail.clone(), theme::sans(12.0), theme.muted);
    let size = vec2(value.size().x.max(detail.size().x) + 24.0, 48.0);
    let left =
        (center - size.x / 2.0).clamp(chart.left(), (chart.right() - size.x).max(chart.left()));
    let rect = Rect::from_min_size(pos2(left, chart.top()), size);
    painter.rect_filled(rect, theme::RADIUS, theme.surface);
    let stroke = Stroke::new(1.0, theme.ink(0.2));
    painter.rect_stroke(rect, theme::RADIUS, stroke, StrokeKind::Inside);
    painter.galley(rect.min + vec2(12.0, 6.0), value, theme.text);
    painter.galley(rect.min + vec2(12.0, 26.0), detail, theme.muted);
}

/// Bars that lie, one for each name, with how many.
pub fn named_bars(ui: &mut Ui, bars: &[(String, usize)]) {
    const NAME: f32 = 120.0;
    let theme = Theme::of(ui.ctx());
    let most = bars.iter().map(|(_, n)| *n).max().unwrap_or(1).max(1);
    for (name, count) in bars {
        let size = vec2(ui.available_width(), 22.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter();
        let font = theme::sans(13.5);
        let name = fit_text(painter, name, font, theme.muted, NAME - 12.0, 1);
        let at = pos2(rect.left(), rect.center().y - name.size().y / 2.0);
        painter.galley(at, name, theme.muted);
        let room = (rect.width() - NAME - 50.0).max(0.0);
        let width = (room * *count as f32 / most as f32).max(2.0);
        let left = rect.left() + NAME;
        let bar =
            Rect::from_center_size(pos2(left + width / 2.0, rect.center().y), vec2(width, 8.0));
        painter.rect_filled(bar, 2.0, theme.accent);
        let at = pos2(bar.right() + 8.0, rect.center().y);
        let font = theme::sans(12.0);
        painter.text(
            at,
            Align2::LEFT_CENTER,
            count.to_string(),
            font,
            theme.muted,
        );
    }
}

pub struct Part {
    pub name: &'static str,
    pub count: usize,
    pub color: Color32,
}

/// One bar cut into what it's made of, and what each part is below it.
pub fn parts_bar(ui: &mut Ui, parts: &[Part]) {
    let theme = Theme::of(ui.ctx());
    let total: usize = parts.iter().map(|part| part.count).sum();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    let room = rect.width() - GAP * parts.len().saturating_sub(1) as f32;
    let mut left = rect.left();
    for part in parts {
        let width = room * part.count as f32 / total.max(1) as f32;
        let piece = Rect::from_min_size(pos2(left, rect.top()), vec2(width, rect.height()));
        ui.painter().rect_filled(piece, 2.0, part.color);
        left += width + GAP;
    }
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing.x = 22.0;
        for part in parts {
            let text = format!("{} {}", part.name, part.count);
            let painter = ui.painter();
            let text = painter.layout_no_wrap(text, theme::sans(13.0), theme.muted);
            let size = vec2(text.size().x + 16.0, 20.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            let dot = Rect::from_center_size(
                rect.left_center() + vec2(5.0, 0.0),
                egui::Vec2::splat(10.0),
            );
            ui.painter().rect_filled(dot, 2.0, part.color);
            let at = pos2(rect.left() + 16.0, rect.center().y - text.size().y / 2.0);
            ui.painter().galley(at, text, theme.muted);
        }
    });
}
