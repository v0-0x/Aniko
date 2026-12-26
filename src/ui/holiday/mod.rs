//! Themes for a time of the year: a few colors, drawings around the pages,
//! and something in the air.

mod art;
mod backdrop;
mod effect;
mod fireworks;
mod garland;
pub mod icon;
mod notice;

use std::time::Duration;

use egui::{Context, Id, LayerId, Order, Painter, Rect};

pub use notice::tell_once;

use crate::settings::Holiday;

/// How often what's in the air moves: smooth enough, and half the work.
const FRAME: Duration = Duration::from_millis(33);

/// Seconds that go on, but start over before they'd be too large to be exact.
fn time(ui: &Context) -> f32 {
    (ui.input(|i| i.time) % 36_000.0) as f32
}

/// Paints what's behind a page.
pub fn paint_backdrop(painter: &Painter, window: Rect, holiday: Holiday) {
    backdrop::paint(painter, window, holiday);
}

/// Paints what hangs over a page from its top.
pub fn paint_garland(painter: &Painter, window: Rect, holiday: Holiday, moves: bool) {
    let time = moves.then(|| time(painter.ctx()));
    garland::paint(painter, window, holiday, time);
}

/// Paints what's in the air over the pages.
pub fn paint_effect(ui: &Context, holiday: Holiday) {
    if holiday.colors().is_none() {
        return;
    }
    let layer = LayerId::new(Order::Foreground, Id::unique("holiday"));
    let painter = Painter::new(ui.clone(), layer, ui.content_rect());
    effect::paint(&painter, painter.clip_rect(), holiday, time(ui));
    ui.request_repaint_after(FRAME);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_holiday_can_be_painted() {
        let ui = Context::default();
        let window = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        let mut painted = ui.run_ui(egui::RawInput::default(), |ui| {
            for holiday in Holiday::THEMES {
                let painter = ui.painter();
                paint_backdrop(painter, window, holiday);
                paint_garland(painter, window, holiday, true);
                icon::paint_on_logo(painter, window, holiday);
                for time in [0.0, 3.7, 1e5] {
                    effect::paint(painter, window, holiday, time);
                }
            }
        });
        // Its drawings became textures.
        assert!(!painted.textures_delta.set.is_empty());
        painted.textures_delta.clear();
    }
}
