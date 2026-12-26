//! Messages that show in the left corner, off the small player, for a moment.

use std::sync::Arc;

use egui::{
    Align, Align2, Area, Context, Frame, Id, Layout, Margin, Order, Sense, Stroke, Ui, UiBuilder,
    vec2,
};
use lucide_icons::Icon;

use super::theme::{BAD, Theme};
use super::widgets::{Look, button, icon};
use crate::backend::{Backend, Notice, NoticeKind};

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
        let extra = self.toasts.len().saturating_sub(AT_ONCE);
        self.toasts.drain(..extra);
    }

    /// `bottom` is how far they stay off the window's edge.
    pub fn show(&mut self, ui: &Context, backend: &Arc<Backend>, bottom: f32) {
        let now = ui.input(|i| i.time);
        self.toasts.retain(|t| t.until > now);
        let Some(next) = self.toasts.iter().map(|t| t.until - now).reduce(f64::min) else {
            return;
        };
        ui.request_repaint_after(std::time::Duration::from_secs_f64(next));

        let area = Area::new(Id::unique("toasts"))
            .order(Order::Foreground)
            .anchor(Align2::LEFT_BOTTOM, vec2(20.0, -bottom));
        let mut answered = None;
        area.show(ui, |ui| {
            for (index, toast) in self.toasts.iter().enumerate() {
                if let Some(is_accepted) = show_notice(ui, &toast.notice) {
                    answered = Some((index, is_accepted));
                }
            }
        });
        if let Some((index, is_accepted)) = answered {
            let toast = self.toasts.remove(index);
            if let Some(offer) = toast.notice.offer.filter(|_| is_accepted) {
                (offer.accept)(backend);
            }
        }
    }
}

/// Once it's clicked, whether that was on what it offers.
fn show_notice(ui: &mut Ui, notice: &Notice) -> Option<bool> {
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
    // Under the button, or it would take the button's clicks.
    let clickable = UiBuilder::new().sense(Sense::click());
    let shown = ui.scope_builder(clickable, |ui| {
        let shown = frame.show(ui, |ui| {
            ui.set_width(340.0);
            ui.horizontal(|ui| {
                ui.label(icon(symbol, 16.0).color(color));
                let mut is_accepted = false;
                if let Some(offer) = &notice.offer {
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        is_accepted = button(ui, Look::Word, None, offer.label).clicked();
                        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                            ui.add(egui::Label::new(&notice.text).wrap());
                        });
                    });
                } else {
                    ui.add(egui::Label::new(&notice.text).wrap());
                }
                is_accepted
            })
            .inner
        });
        shown.inner
    });
    let is_clicked = shown.response.clicked();
    (is_clicked || shown.inner).then_some(shown.inner)
}
