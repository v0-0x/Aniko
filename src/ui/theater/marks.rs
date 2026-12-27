//! What was just done, shown on the video for a moment.

use std::time::Duration;

use egui::{Align2, Color32, Context, Rect, Stroke, StrokeKind, Ui, pos2, vec2};

use super::buttons::Sign;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{ease, fit_text};

/// How long a sign and words stay, in seconds.
const SIGN: f64 = 0.5;
const WORDS: f64 = 1.8;
/// Words fade out during the last of it.
const FADE: f64 = 0.25;
/// When a sign is all there, as a share of its time.
const THERE: f32 = 0.3;

#[derive(Default)]
pub struct Marks {
    sign: Option<(Sign, f64)>,
    words: Option<(String, f64)>,
}

fn now(ui: &Context) -> f64 {
    ui.input(|i| i.time)
}

impl Marks {
    /// A sign in the video's middle, or in the third it jumped to.
    pub fn sign(&mut self, ui: &Context, sign: Sign) {
        self.sign = Some((sign, now(ui)));
    }

    /// A few words at its top.
    pub fn say(&mut self, ui: &Context, words: impl Into<String>) {
        self.words = Some((words.into(), now(ui)));
    }

    pub fn show(&mut self, ui: &Ui, screen: Rect, is_small: bool) {
        let now = now(ui.ctx());
        self.sign.take_if(|(_, since)| now - *since > SIGN);
        self.words.take_if(|(_, since)| now - *since > WORDS);
        if let Some((sign, since)) = self.sign {
            paint_sign(ui, screen, is_small, sign, ((now - since) / SIGN) as f32);
            ui.ctx().request_repaint();
        }
        if let Some((words, since)) = &self.words {
            let left = WORDS - (now - since);
            paint_words(ui, screen, words, (left / FADE).min(1.0) as f32);
            let next = if left > FADE { left - FADE } else { 0.0 };
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(next));
        }
    }
}

/// It grows as it comes, and goes on growing as it goes. `share` is how much of
/// its time is over.
fn paint_sign(ui: &Ui, screen: Rect, is_small: bool, sign: Sign, share: f32) {
    let (strength, scale) = if ui.style().animation_time == 0.0 {
        (1.0, 1.0)
    } else if share < THERE {
        let come = ease(share / THERE);
        (come, egui::lerp(0.82..=1.0, come))
    } else {
        let gone = ease((share - THERE) / (1.0 - THERE));
        (1.0 - gone, 1.0 + 0.1 * gone)
    };
    let third = screen.width() / 3.0;
    let center = match sign {
        Sign::TenBack => screen.center() - vec2(third, 0.0),
        Sign::TenOn => screen.center() + vec2(third, 0.0),
        _ => screen.center(),
    };
    let (ground, size) = match sign {
        _ if is_small => (44.0, 20.0),
        Sign::TenBack | Sign::TenOn => (64.0, 32.0),
        _ => (64.0, 28.0),
    };
    let painter = ui.painter();
    let color = Color32::from_black_alpha(140).gamma_multiply(strength);
    painter.circle_filled(center, ground / 2.0 * scale, color);
    let color = Color32::WHITE.gamma_multiply(strength);
    sign.paint(painter, center, size * scale, color);
}

/// In a box at the top's middle.
fn paint_words(ui: &Ui, screen: Rect, words: &str, strength: f32) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let color = theme.text.gamma_multiply(strength);
    let width = (screen.width() - 48.0).max(0.0);
    let text = fit_text(painter, words, theme::medium(12.0), color, width, 1);
    let at = pos2(screen.center().x, screen.top() + 24.0);
    let size = text.size() + vec2(24.0, 16.0);
    let place = Align2::CENTER_TOP.anchor_size(at, size);
    let line = Stroke::new(1.0, theme.strong.gamma_multiply(strength));
    let ground = theme.surface.gamma_multiply(strength);
    painter.rect(place, 10.0, ground, line, StrokeKind::Inside);
    painter.galley(place.min + vec2(12.0, 8.0), text, color);
}
