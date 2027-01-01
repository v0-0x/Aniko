//! While the library is being scanned: how far it is, in the window's corner.

use egui::{Align2, Area, Context, Id, Order, Rect, Sense, Stroke, StrokeKind, Vec2, vec2};

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{paint_in_line, paint_spinner, progress_line};

const WIDTH: f32 = 320.0;
/// How far what's in it is off its edge, and how far it's off the window's.
const EDGE: f32 = 17.0;
const CORNER: f32 = 20.0;

pub fn show(ui: &Context, cx: &Cx<'_>) {
    const TITLE: f32 = 20.0;
    const MESSAGE: f32 = 17.0;
    const ICON: f32 = 16.0;
    const GAP: f32 = 12.0;
    const LINE: f32 = 4.0;
    let Some(scan) = cx.backend.scan_progress() else {
        return;
    };
    let line = if scan.total > 0 { GAP + LINE } else { 0.0 };
    let window = ui.content_rect();
    let size = vec2(
        WIDTH.min(window.width() - 2.0 * CORNER),
        2.0 * EDGE + TITLE + MESSAGE + line,
    );
    let at = window.right_bottom() - Vec2::splat(CORNER);
    let area = Area::new(Id::unique("scanning"))
        .order(Order::Middle)
        .fixed_pos(Align2::RIGHT_BOTTOM.anchor_size(at, size).min);
    area.show(ui, |ui| {
        let theme = Theme::of(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let painter = ui.painter();
        painter.add(ui.visuals().popup_shadow.as_shape(rect, 10.0));
        let edge = Stroke::new(1.0, theme.strong);
        painter.rect(rect, 10.0, theme.panel, edge, StrokeKind::Inside);

        let inner = rect.shrink(EDGE);
        let down = (TITLE + MESSAGE - ICON) / 2.0;
        let icon = Rect::from_min_size(inner.min + vec2(0.0, down), Vec2::splat(ICON));
        paint_spinner(painter, icon, theme.muted);
        let at = inner.min + vec2(ICON + GAP, 0.0);
        let width = inner.right() - at.x;
        let (title, font) = ("Scanning library", theme::medium(14.0));
        paint_in_line(painter, at, TITLE, title, font, theme.text, width);
        let at = at + vec2(0.0, TITLE);
        let font = theme::sans(12.0);
        paint_in_line(
            painter,
            at,
            MESSAGE,
            &scan.message,
            font,
            theme.muted,
            width,
        );
        if scan.total > 0 {
            let line = inner.with_min_y(inner.bottom() - LINE);
            progress_line(painter, line, scan.done as f32 / scan.total as f32);
        }
    });
}
