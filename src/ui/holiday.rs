//! Themes for a time of the year: a few colours, and something in the air.

use std::f32::consts::TAU;
use std::time::Duration;

use egui::{Color32, Context, Id, LayerId, Order, Painter, Pos2, Rect, Shape, pos2, vec2};

use super::theme::{Theme, rgb};
use crate::settings::Holiday;

/// How often what's in the air moves: smooth enough, and half the work.
const FRAME: Duration = Duration::from_millis(33);

/// A window's area for each thing in the air, in points².
const AREA_EACH: f32 = 22_000.0;

impl Holiday {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "None",
            Self::Auto => "By the date",
            Self::NewYear => "New Year",
            Self::Valentine => "Valentine's Day",
            Self::Sakura => "Cherry blossoms",
            Self::Summer => "Summer festival",
            Self::Halloween => "Halloween",
            Self::Christmas => "Christmas",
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

    /// A theme with this holiday's colours.
    pub fn dress(self, theme: Theme) -> Theme {
        let Some((accent, tint)) = self.colors() else {
            return theme;
        };
        let on_accent = if accent.intensity() > 0.55 {
            rgb(0x0a0a0a)
        } else {
            Color32::WHITE
        };
        Theme {
            background: theme.background.lerp_to_gamma(tint, 0.08),
            surface: theme.surface.lerp_to_gamma(tint, 0.08),
            accent,
            on_accent,
            ..theme
        }
    }
}

/// Paints what's in the air over the pages: a function of the time alone.
pub fn paint_effect(ui: &Context, holiday: Holiday) {
    if holiday.colors().is_none() {
        return;
    }
    let layer = LayerId::new(Order::Foreground, Id::unique("holiday"));
    let painter = Painter::new(ui.clone(), layer, ui.content_rect());
    let window = painter.clip_rect();
    let time = ui.input(|i| i.time) as f32;
    let count = (window.area() / AREA_EACH) as u32;
    match holiday {
        Holiday::Off | Holiday::Auto => {}
        Holiday::Christmas => {
            for i in 0..count {
                let thing = Thing::new(i);
                let at = thing.falling(window, time, 28.0);
                let radius = 1.0 + 2.0 * thing.size;
                painter.circle_filled(at, radius, Color32::from_white_alpha(120));
            }
        }
        Holiday::Sakura => {
            for i in 0..count / 2 {
                let thing = Thing::new(i);
                let at = thing.falling(window, time, 34.0);
                let turn = time * (0.4 + thing.speed) + thing.phase;
                let color = rgb(0xf9a8d4).gamma_multiply(0.7);
                painter.add(petal(at, 4.0 + 3.0 * thing.size, turn, color));
            }
        }
        Holiday::Valentine => {
            for i in 0..count / 3 {
                let thing = Thing::new(i);
                let mut at = thing.falling(window, time, 26.0);
                // They rise.
                at.y = window.top() + window.bottom() - at.y;
                let color = rgb(0xf2557a).gamma_multiply(0.5);
                heart(&painter, at, 4.0 + 5.0 * thing.size, color);
            }
        }
        Holiday::Halloween => {
            for i in 0..count / 6 {
                let thing = Thing::new(i);
                let span = window.width() + 80.0;
                let way = (thing.x * span + time * (40.0 + 50.0 * thing.speed)) % span;
                let sway = (time * 1.3 + thing.phase).sin() * 14.0;
                let y = window.top() + thing.y * window.height() + sway;
                let flap = (time * 9.0 + thing.phase).sin();
                let at = pos2(window.left() - 40.0 + way, y);
                bat(&painter, at, 7.0 + 6.0 * thing.size, flap);
            }
        }
        Holiday::Summer => {
            for i in 0..count / 2 {
                let thing = Thing::new(i);
                let sway = |speed: f32| (time * speed * (0.3 + thing.speed) + thing.phase).sin();
                let at = thing.place(window) + vec2(sway(0.5) * 40.0, sway(0.7) * 30.0);
                let glow = 0.5 + 0.5 * (time * 1.2 + thing.phase * 3.0).sin();
                let color = rgb(0xd9f99d);
                painter.circle_filled(at, 6.0, color.gamma_multiply(0.12 * glow));
                painter.circle_filled(at, 1.8, color.gamma_multiply(0.8 * glow));
            }
        }
        Holiday::NewYear => {
            for i in 0..4 {
                firework(&painter, window, time, i);
            }
        }
    }
    ui.request_repaint_after(FRAME);
}

/// What's always the same of one of the things: all from 0 to 1, but for the
/// phase, which is an angle.
struct Thing {
    x: f32,
    y: f32,
    size: f32,
    speed: f32,
    phase: f32,
}

impl Thing {
    fn new(number: u32) -> Self {
        let share = |salt: u32| {
            // Scattered enough for the eye.
            let mixed = (number.wrapping_mul(5) + salt).wrapping_mul(0x9e37_79b9);
            let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x85eb_ca6b);
            (mixed ^ (mixed >> 13)) as u16 as f32 / f32::from(u16::MAX)
        };
        Self {
            x: share(0),
            y: share(1),
            size: share(2),
            speed: share(3),
            phase: share(4) * TAU,
        }
    }

    fn place(&self, window: Rect) -> Pos2 {
        window.lerp_inside(vec2(self.x, self.y))
    }

    /// Falling, and at the top again after the bottom.
    fn falling(&self, window: Rect, time: f32, speed: f32) -> Pos2 {
        let height = window.height() + 20.0;
        let way = (self.y * height + time * speed * (0.6 + self.speed)) % height;
        let sway = (time * 0.6 + self.phase).sin() * 18.0;
        let x = window.left() + self.x * window.width() + sway;
        pos2(x, window.top() - 10.0 + way)
    }
}

fn petal(at: Pos2, size: f32, turn: f32, color: Color32) -> Shape {
    let points = (0..10).map(|i| {
        let angle = i as f32 / 10.0 * TAU;
        let point = vec2(angle.cos() * size, angle.sin() * size * 0.55);
        at + egui::emath::Rot2::from_angle(turn) * point
    });
    Shape::convex_polygon(points.collect(), color, egui::Stroke::NONE)
}

fn heart(painter: &Painter, at: Pos2, size: f32, color: Color32) {
    let half = size / 2.0;
    // One shape, as see-through ones would show where they overlap.
    let points = (0..24).map(|i| {
        let angle = i as f32 / 24.0 * TAU;
        let x = angle.sin().powi(3);
        let y = 0.8125 * angle.cos()
            - 0.3125 * (2.0 * angle).cos()
            - 0.125 * (3.0 * angle).cos()
            - 0.0625 * (4.0 * angle).cos();
        at + vec2(x * size, -y * size) + vec2(0.0, half * 0.2)
    });
    let points: Vec<Pos2> = points.collect();
    // The dent at the top isn't convex: two halves are.
    let (right, left) = (points[..=12].to_vec(), points[12..].iter().copied());
    let left = left.chain([points[0]]).collect();
    for half in [right, left] {
        painter.add(Shape::convex_polygon(half, color, egui::Stroke::NONE));
    }
}

fn bat(painter: &Painter, at: Pos2, size: f32, flap: f32) {
    let color = rgb(0x8b3fd6).gamma_multiply(0.8);
    painter.circle_filled(at, size * 0.3, color);
    for side in [-1.0, 1.0] {
        let tip = at + vec2(side * size * 1.5, -flap * size * 0.7);
        let back = at + vec2(side * size * 0.6, size * 0.35);
        let wing = vec![at, tip, back];
        painter.add(Shape::convex_polygon(wing, color, egui::Stroke::NONE));
    }
}

/// One goes off every few seconds, each time somewhere else.
fn firework(painter: &Painter, window: Rect, time: f32, number: u32) {
    const LASTS: f32 = 2.2;
    const EVERY: f32 = 5.0;
    let time = time + number as f32 * EVERY / 4.0;
    let (round, since) = ((time / EVERY) as u32, time % EVERY);
    if since > LASTS {
        return;
    }
    let thing = Thing::new(round * 4 + number);
    let center = window.lerp_inside(vec2(0.1 + 0.8 * thing.x, 0.1 + 0.4 * thing.y));
    let share = since / LASTS;
    let reach = (50.0 + 60.0 * thing.size) * (1.0 - (1.0 - share).powi(3));
    let colors = [0xf5c542, 0xf2557a, 0x60a5fa, 0x4ade80];
    let color = rgb(colors[(round + number) as usize % colors.len()]);
    for spark in 0..28 {
        let ring = if spark % 2 == 0 { 1.0 } else { 0.6 };
        let angle = spark as f32 / 28.0 * TAU + thing.phase;
        let fall = 30.0 * share * share;
        let at = center + egui::Vec2::angled(angle) * reach * ring + vec2(0.0, fall);
        painter.circle_filled(at, 1.8, color.gamma_multiply(0.8 * (1.0 - share)));
    }
}
