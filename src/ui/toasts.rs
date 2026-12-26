//! Messages that show at the right, below the bar, for a moment.

use std::sync::Arc;

use egui::epaint::RectShape;
use egui::{
    Align2, Area, Context, CursorIcon, Id, Order, Rect, Role, Sense, Shape, Stroke, StrokeKind, Ui,
    WidgetInfo, vec2,
};
use lucide_icons::Icon;

use super::theme::{self, Theme};
use super::widgets::{fit_text, paint_icon};
use crate::backend::{Backend, Notice, NoticeKind};

/// How many show at once.
const AT_ONCE: usize = 3;
const WIDTH: f32 = 356.0;
const RADIUS: f32 = 10.0;
/// The space between them, and how much of one behind shows.
const GAP: f32 = 14.0;

struct Toast {
    notice: Notice,
    until: f64,
}

#[derive(Default)]
pub struct Toasts {
    toasts: Vec<Toast>,
}

impl Toasts {
    /// Muted, only what went wrong shows.
    pub fn add(&mut self, ui: &Context, notices: Vec<Notice>, is_muted: bool) {
        let now = ui.input(|i| i.time);
        for notice in notices {
            // Said again, it stays longer instead of being there twice.
            self.toasts.retain(|t| t.notice.text != notice.text);
            let seconds = match notice.kind {
                _ if notice.offer.is_some() => 12.0,
                NoticeKind::Error => 8.0,
                NoticeKind::Success | NoticeKind::Info => 4.0,
            };
            self.toasts.push(Toast {
                notice,
                until: now + seconds,
            });
        }
        self.toasts.retain(|Toast { notice, .. }| {
            !is_muted || notice.kind == NoticeKind::Error || notice.is_always_shown
        });
    }

    /// `top` is how far they stay off the window's. The newest is in front of
    /// the others, which come out below it while it's pointed at.
    pub fn show(&mut self, ui: &Context, backend: &Arc<Backend>, top: f32) {
        let now = ui.input(|i| i.time);
        self.toasts.retain(|t| t.until > now);
        let Some(next) = self.toasts.iter().map(|t| t.until - now).reduce(f64::min) else {
            return;
        };
        ui.request_repaint_after(std::time::Duration::from_secs_f64(next));

        let id = Id::unique("toasts");
        let area = Area::new(id)
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_TOP, vec2(-24.0, top));
        let is_open = ui.data(|data| data.get_temp(id)).unwrap_or(false);
        let mut answered = None;
        let shown = area.show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = GAP;
            let newest_first = self.toasts.iter().enumerate().rev().take(AT_ONCE);
            let behind = ui.painter().add(Shape::Noop);
            for (index, toast) in newest_first {
                let (rect, answer) = show_notice(ui, &toast.notice);
                if let Some(is_accepted) = answer {
                    answered = Some((index, is_accepted));
                }
                if !is_open {
                    let others = (self.toasts.len() - 1).min(AT_ONCE - 1);
                    ui.painter().set(behind, those_behind(ui, rect, others));
                    break;
                }
            }
        });
        let is_open = shown.response.contains_pointer();
        ui.data_mut(|data| data.insert_temp(id, is_open));
        if let Some((index, is_accepted)) = answered {
            let toast = self.toasts.remove(index);
            if let Some(offer) = toast.notice.offer.filter(|_| is_accepted) {
                (offer.accept)(backend);
            }
        }
    }
}

/// The edges of those that wait behind the one in front.
fn those_behind(ui: &Ui, front: Rect, count: usize) -> Shape {
    let theme = Theme::of(ui.ctx());
    let line = Stroke::new(1.0, theme.strong);
    let edges = (1..=count).rev().map(|nth| {
        let nth = nth as f32;
        let less = front.width() * 0.025 * nth;
        let rect = front.shrink2(vec2(less, 0.0));
        let rect = rect.translate(vec2(0.0, GAP * nth));
        let edge = RectShape::new(rect, RADIUS, theme.surface, line, StrokeKind::Inside);
        Shape::from(edge)
    });
    Shape::Vec(edges.collect())
}

/// Where it is, and once it was answered, whether what it offers was taken.
fn show_notice(ui: &mut Ui, notice: &Notice) -> (Rect, Option<bool>) {
    const EDGE: f32 = 16.0;
    let theme = Theme::of(ui.ctx());
    let (symbol, color) = match notice.kind {
        NoticeKind::Success => (Icon::CircleCheck, theme.word(0x00_8a_2e, 0x59_f3_a6)),
        NoticeKind::Info => (Icon::Info, theme.word(0x09_73_dc, 0x58_96_f3)),
        NoticeKind::Error => (Icon::CircleAlert, theme.word(0xe6_00_00, 0xff_9e_a1)),
    };
    let offer = notice.offer.as_ref().map(|offer| {
        let font = theme::medium(12.0);
        let painter = ui.painter();
        painter.layout_no_wrap(offer.label.to_owned(), font, theme.surface)
    });
    let offer_width = offer.as_ref().map_or(0.0, |offer| offer.size().x + 16.0);
    let left = EDGE + 23.0;
    let gap = if offer.is_some() { 12.0 } else { 0.0 };
    let width = WIDTH - left - offer_width - gap - EDGE;
    let font = theme::medium(13.0);
    let text = fit_text(ui.painter(), &notice.text, font, color, width, 8);

    let size = vec2(WIDTH, text.size().y.max(20.0) + 2.0 * EDGE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.add(ui.visuals().popup_shadow.as_shape(rect, RADIUS));
    let line = Stroke::new(1.0, theme.strong);
    painter.rect(rect, RADIUS, theme.surface, line, StrokeKind::Inside);
    let at = rect.left_center() + vec2(EDGE + 6.0, 0.0);
    paint_icon(painter, at, symbol, 17.0, color);
    let at = rect.left_center() + vec2(left, -text.size().y / 2.0);
    painter.galley(at, text, color);

    let mut answer = None;
    if let Some(offer) = offer {
        let size = vec2(offer_width, 24.0);
        let at = rect.right_center() - vec2(EDGE, 0.0);
        let button = Align2::RIGHT_CENTER.anchor_size(at, size);
        let taken = ui.interact(button, response.id.with("take"), Sense::click());
        let name = offer.text().to_owned();
        taken.widget_info(|| WidgetInfo::labeled(Role::Button, true, &name));
        let painter = ui.painter();
        painter.rect_filled(button, 4.0, theme.text);
        painter.galley(button.center() - offer.size() / 2.0, offer, theme.surface);
        let taken = taken.on_hover_cursor(CursorIcon::PointingHand);
        answer = taken.clicked().then_some(true);
    }
    // At its corner, a little over the edge.
    let center = rect.min + vec2(3.0, 3.0);
    let space = Rect::from_center_size(center, vec2(20.0, 20.0));
    let close = ui.interact(space, response.id.with("close"), Sense::click());
    close.widget_info(|| WidgetInfo::labeled(Role::Button, true, "Close"));
    let ground = if close.hovered() {
        theme.bright
    } else {
        theme.surface
    };
    let painter = ui.painter();
    painter.circle(center, 9.5, ground, line);
    paint_icon(painter, center, Icon::X, 12.0, theme.text);
    if close.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        answer = Some(false);
    }
    (rect, answer)
}
