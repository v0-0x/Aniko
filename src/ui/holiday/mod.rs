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

use egui::{Color32, Context, Id, LayerId, Order, Painter, Rect};

pub use notice::tell_once;

use super::theme::{Theme, rgb};
use crate::anilist::SearchParams;
use crate::settings::Holiday;

/// How often what's in the air moves: smooth enough, and half the work.
const FRAME: Duration = Duration::from_millis(33);

impl Holiday {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Auto => "By the date",
            Self::NewYear => "New Year",
            Self::Valentine => "Valentine's Day",
            Self::Sakura => "Cherry blossoms",
            Self::Summer => "Summer festival",
            Self::Halloween => "Halloween",
            Self::Christmas => "Christmas",
        }
    }

    /// When it's on by itself.
    pub fn when(self) -> &'static str {
        match self {
            Self::Off | Self::Auto => "",
            Self::NewYear => "January 1–7",
            Self::Valentine => "in February",
            Self::Sakura => "in April",
            Self::Summer => "in August",
            Self::Halloween => "in October",
            Self::Christmas => "in December",
        }
    }

    /// What's in the air.
    pub fn effect_name(self) -> &'static str {
        match self {
            Self::Off | Self::Auto => "Snow, bats, hearts",
            Self::NewYear => "Fireworks",
            Self::Valentine => "Floating hearts",
            Self::Sakura => "Falling petals",
            Self::Summer => "Fireflies",
            Self::Halloween => "Bats",
            Self::Christmas => "Falling snow",
        }
    }

    /// The accent, and what everything else leans to a little.
    fn colors(self) -> Option<(Color32, Color32)> {
        let (accent, tint) = match self {
            Self::Off | Self::Auto => return None,
            Self::NewYear => (0xf5c542, 0x1e3a8a),
            Self::Valentine => (0xf2557a, 0x9f1239),
            Self::Sakura => (0xf9a8d4, 0xbe185d),
            Self::Summer => (0x2dd4bf, 0x155e75),
            Self::Halloween => (0xf97316, 0x6b21a8),
            Self::Christmas => (0xef4444, 0x166534),
        };
        Some((rgb(accent), rgb(tint)))
    }

    /// A theme with this holiday's colors.
    pub fn dress(self, theme: Theme) -> Theme {
        let Some((accent, tint)) = self.colors() else {
            return theme;
        };
        Theme {
            background: theme.background.lerp_to_gamma(tint, 0.08),
            surface: theme.surface.lerp_to_gamma(tint, 0.08),
            accent,
            on_accent: Theme::on(accent),
            ..theme
        }
    }

    /// Anime that go with it, as a search finds them, and what they're called.
    pub fn picks(self) -> Option<(&'static str, SearchParams)> {
        let (title, genre, tag) = match self {
            Self::Valentine => ("For Valentine's Day", Some("Romance"), None),
            Self::Halloween => ("Halloween picks", Some("Horror"), None),
            Self::Christmas => ("Christmas anime", None, Some("Christmas")),
            _ => return None,
        };
        let params = SearchParams {
            genres: genre.into_iter().map(str::to_owned).collect(),
            tags: tag.into_iter().map(str::to_owned).collect(),
            sort: vec!["POPULARITY_DESC".to_owned()],
            ..SearchParams::default()
        };
        Some((title, params))
    }
}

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
