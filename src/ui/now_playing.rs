//! What plays in an mpv of its own, at the bottom of the window.

use egui::{
    Align2, Area, Color32, Context, CursorIcon, Id, Order, Pos2, Rect, Role, Sense, Stroke,
    StrokeKind, Ui, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{
    Hint, fit_text, focus_line, paint_digits, paint_icon, paint_solid, progress_line,
};
use crate::util::format::clock;

const WIDTH: f32 = 560.0;
const HEIGHT: f32 = 88.5;
/// How far what's in it is off its edge.
const EDGE: f32 = 13.0;
/// A button's size, and the space to the next.
const BUTTON: f32 = 36.0;
const GAP: f32 = 4.0;

pub fn show(ui: &Context, cx: &mut Cx<'_>) {
    let Some(now) = cx.backend.outside.now() else {
        return;
    };
    let window = ui.content_rect();
    let size = vec2(WIDTH.min(window.width() * 0.92), HEIGHT);
    let at = window.center_bottom() - vec2(0.0, 20.0);
    let place = Align2::CENTER_BOTTOM.anchor_size(at, size);
    let area = Area::new(Id::unique("now playing"))
        .order(Order::Middle)
        .fixed_pos(place.min);
    area.show(ui, |ui| {
        let theme = Theme::of(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(size, Sense::click());
        let painter = ui.painter();
        painter.add(ui.visuals().popup_shadow.as_shape(rect, 10.0));
        let line = Stroke::new(1.0, theme.strong);
        painter.rect(rect, 10.0, theme.panel, line, StrokeKind::Inside);
        let inner = rect.shrink(EDGE);

        let outside = &cx.backend.outside;
        let first = inner.right() - 3.5 * BUTTON - 3.0 * GAP;
        let row = pos2(first, inner.top() + BUTTON / 2.0);
        let center = |index: f32| row + vec2(index * (BUTTON + GAP), 0.0);
        let play = if now.paused { Icon::Play } else { Icon::Pause };
        if round_button(ui, center(0.0), Icon::RotateCcw, "Back 10s") {
            outside.seek_by(-10.0);
        }
        if round_button(ui, center(1.0), play, "Play/Pause") {
            outside.toggle_pause();
        }
        if round_button(ui, center(2.0), Icon::RotateCw, "Skip 85s") {
            outside.seek_by(85.0);
        }
        if round_button(ui, center(3.0), Icon::Square, "Stop") {
            outside.stop();
        }

        let request = &now.request;
        let title = match (&request.media, request.episode) {
            (None, _) => request.title.clone(),
            (Some(media), 0) => cx.title(media).to_owned(),
            (Some(media), episode) => format!("{} — Episode {episode}", cx.title(media)),
        };
        let words = inner.with_max_x(first - BUTTON / 2.0 - 12.0);
        let line = |ui: &Ui, y: f32, text: &str, font, color| {
            let text = fit_text(ui.painter(), text, font, color, words.width(), 1);
            let at = pos2(words.left(), y - text.size().y / 2.0);
            let rect = Rect::from_min_size(at, text.size());
            ui.painter().galley(at, text, color);
            rect
        };
        let caption = theme::medium(12.0);
        line(
            ui,
            words.top() + 8.0,
            "Playing in mpv",
            caption,
            theme.muted,
        );
        let font = theme::medium(14.0);
        let place = line(ui, words.top() + 26.0, &title, font, theme.text);
        if let Some(media) = &request.media {
            let link = ui.interact(place, ui.scope_id().with("title"), Sense::click());
            link.widget_info(|| WidgetInfo::labeled(Role::Link, true, &title));
            if link.hovered() || link.has_focus() {
                let under = Stroke::new(1.0, theme.text);
                ui.painter().hline(place.x_range(), place.bottom(), under);
            }
            if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                cx.open_media(media);
            }
        }

        // Where it is, along the bottom.
        let y = inner.bottom() - 8.25;
        let font = theme::sans(11.0);
        let text = |at, time| paint_digits(ui.painter(), at, time, &font, theme.muted);
        let (position, duration) = (clock(now.position), clock(now.duration));
        let from = inner.left() + text(Some(pos2(inner.left(), y)), &position) + 12.0;
        let end = inner.right() - text(None, &duration);
        text(Some(pos2(end, y)), &duration);
        let bar = Rect::from_min_max(pos2(from, y - 2.0), pos2(end - 12.0, y + 2.0));
        let share = if now.duration > 0.0 {
            (now.position / now.duration) as f32
        } else {
            0.0
        };
        progress_line(ui.painter(), bar, share);
    });
}

/// What it does is on the accent for playing, and on nothing for the others.
fn round_button(ui: &Ui, center: Pos2, symbol: Icon, label: &str) -> bool {
    let theme = Theme::of(ui.ctx());
    let rect = Rect::from_center_size(center, vec2(BUTTON, BUTTON));
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let is_main = matches!(symbol, Icon::Play | Icon::Pause);
    let (ground, color): (Color32, Color32) = if is_main {
        let ground = theme.accent.gamma_multiply(1.0 - 0.15 * hover);
        (ground, theme.on_accent)
    } else {
        let color = theme.muted.lerp_to_gamma(theme.text, hover);
        (theme.ink(0.1 * hover), color)
    };
    let painter = ui.painter();
    painter.circle_filled(center, BUTTON / 2.0, ground);
    focus_line(painter, &response);
    match symbol {
        // It looks in the middle a little beside it.
        Icon::Play => paint_solid(painter, center + vec2(1.0, 0.0), symbol, 16.0, color),
        Icon::Pause => paint_solid(painter, center, symbol, 16.0, color),
        Icon::Square => paint_solid(painter, center, symbol, 14.0, color),
        _ => paint_icon(painter, center, symbol, 16.0, color),
    }
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    response.hint(label).clicked()
}
