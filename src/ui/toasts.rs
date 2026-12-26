//! Messages that show in the left corner, off the small player, for a moment.

use egui::{Align2, Area, Context, Frame, Id, Margin, Order, Response, Sense, Stroke, Ui, vec2};
use lucide_icons::Icon;

use super::theme::{BAD, Theme};
use super::widgets::icon;
use crate::backend::{Notice, NoticeKind};

/// How many show at once.
const AT_ONCE: usize = 4;

struct Toast {
    notice: Notice,
    until: f64,
}

#[derive(Default)]
pub struct Toasts {
    toasts: Vec<Toast>,
}

impl Toasts {
    pub fn add(&mut self, ui: &Context, notices: Vec<Notice>) {
        let now = ui.input(|i| i.time);
        for notice in notices {
            // Said again, it stays longer instead of being there twice.
            self.toasts.retain(|t| t.notice.text != notice.text);
            let seconds = match notice.kind {
                NoticeKind::Error => 8.0,
                NoticeKind::Success | NoticeKind::Info => 4.0,
            };
            self.toasts.push(Toast {
                notice,
                until: now + seconds,
            });
        }
        let extra = self.toasts.len().saturating_sub(AT_ONCE);
        self.toasts.drain(..extra);
    }

    /// `bottom` is how far they stay off the window's edge.
    pub fn show(&mut self, ui: &Context, bottom: f32) {
        let now = ui.input(|i| i.time);
        self.toasts.retain(|t| t.until > now);
        let Some(next) = self.toasts.iter().map(|t| t.until - now).reduce(f64::min) else {
            return;
        };
        ui.request_repaint_after(std::time::Duration::from_secs_f64(next));

        let area = Area::new(Id::unique("toasts"))
            .order(Order::Foreground)
            .anchor(Align2::LEFT_BOTTOM, vec2(20.0, -bottom));
        let mut clicked = None;
        area.show(ui, |ui| {
            for (index, toast) in self.toasts.iter().enumerate() {
                if show_notice(ui, &toast.notice).clicked() {
                    clicked = Some(index);
                }
            }
        });
        if let Some(index) = clicked {
            self.toasts.remove(index);
        }
    }
}

fn show_notice(ui: &mut Ui, notice: &Notice) -> Response {
    let theme = Theme::of(ui.ctx());
    let (symbol, color) = match notice.kind {
        NoticeKind::Success => (Icon::CircleCheck, theme.good()),
        NoticeKind::Info => (Icon::Info, theme.muted),
        NoticeKind::Error => (Icon::CircleAlert, BAD),
    };
    let frame = Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0, theme.ink(0.2)))
        .corner_radius(10)
        .inner_margin(Margin::symmetric(14, 11));
    let shown = frame.show(ui, |ui| {
        ui.set_width(320.0);
        ui.horizontal(|ui| {
            ui.label(icon(symbol, 16.0).color(color));
            ui.add(egui::Label::new(&notice.text).wrap());
        });
    });
    shown.response.interact(Sense::click())
}
