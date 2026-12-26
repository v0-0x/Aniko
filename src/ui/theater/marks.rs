//! What was just done, shown on the video for a moment.

use egui::{Align2, Color32, Context, Rect, Ui, vec2};
use lucide_icons::Icon;

use crate::ui::theme;
use crate::ui::widgets::paint_icon;

/// How long a sign and words stay, in seconds.
const SIGN: f64 = 0.55;
const WORDS: f64 = 1.8;
/// Words fade out during the last of it.
const FADE: f64 = 0.25;

#[derive(Default)]
pub struct Marks {
    sign: Option<(Icon, f64)>,
    words: Option<(String, f64)>,
}

fn now(ui: &Context) -> f64 {
    ui.input(|i| i.time)
}

impl Marks {
    /// A sign in the video's middle.
    pub fn sign(&mut self, ui: &Context, symbol: Icon) {
        self.sign = Some((symbol, now(ui)));
    }

    /// A few words at its top.
    pub fn say(&mut self, ui: &Context, words: impl Into<String>) {
        self.words = Some((words.into(), now(ui)));
    }

    pub fn show(&mut self, ui: &Ui, screen: Rect) {
        let now = now(ui.ctx());
        self.sign.take_if(|(_, since)| now - *since > SIGN);
        self.words.take_if(|(_, since)| now - *since > WORDS);
        let painter = ui.painter();
        if let Some((symbol, since)) = &self.sign {
            let share = ((now - since) / SIGN) as f32;
            let strength = 1.0 - share * share;
            let ground = Color32::from_black_alpha(130).gamma_multiply(strength);
            let center = screen.center();
            painter.circle_filled(center, 30.0 + 12.0 * share, ground);
            let color = Color32::WHITE.gamma_multiply(strength);
            paint_icon(painter, center, *symbol, 26.0 + 8.0 * share, color);
            ui.ctx().request_repaint();
        }
        if let Some((words, since)) = &self.words {
            let left = WORDS - (now - since);
            let strength = (left / FADE).min(1.0) as f32;
            let color = Color32::WHITE.gamma_multiply(strength);
            let text = painter.layout_no_wrap(words.clone(), theme::medium(14.0), color);
            let at = screen.center_top() + vec2(0.0, 72.0);
            let place = Align2::CENTER_TOP.anchor_size(at, text.size());
            let ground = Color32::from_black_alpha(170).gamma_multiply(strength);
            painter.rect_filled(place.expand2(vec2(14.0, 8.0)), theme::RADIUS, ground);
            painter.galley(place.min, text, color);
            let next = if left > FADE { left - FADE } else { 0.0 };
            let next = std::time::Duration::from_secs_f64(next);
            ui.ctx().request_repaint_after(next);
        }
    }
}
