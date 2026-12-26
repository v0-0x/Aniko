//! What's in the air over the pages: snow, petals, hearts, bats and
//! fireflies. Where each thing is follows from the time alone.

use std::f32::consts::{PI, TAU};

use egui::{Color32, Context, Mesh, Painter, Pos2, Rect, TextureHandle, Vec2, pos2, vec2};
use vello_cpu::kurbo::Affine;

use super::backdrop::blossom;
use super::{fireworks, icon};
use crate::settings::Holiday;
use crate::ui::art::{
    self, Canvas, Stamp, adding, circle, color, drawing, ellipse, gradient, path, stamp,
};
use crate::ui::theme::rgb;

pub fn paint(painter: &Painter, window: Rect, holiday: Holiday, time: f32) {
    // A large screen gets more of them, but not without end.
    let share = (window.area() / (1920.0 * 1080.0)).min(1.2);
    let count = |most: f32| ((most * share) as u32).max(4);
    match holiday {
        Holiday::Off | Holiday::Auto => {}
        Holiday::Christmas => snow(painter, window, time, count(150.0)),
        Holiday::Sakura => petals(painter, window, time, count(64.0)),
        Holiday::Valentine => hearts(painter, window, time, count(28.0)),
        Holiday::Halloween => bats(painter, window, time),
        Holiday::Summer => fireflies(painter, window, time, count(42.0)),
        Holiday::NewYear => fireworks::paint(painter, window, time),
    }
}

/// What's always the same of one of the things: all from 0 to 1, but for the
/// phase, which is an angle.
#[derive(Clone, Copy)]
pub struct Thing {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub speed: f32,
    pub phase: f32,
}

impl Thing {
    pub fn new(number: u32) -> Self {
        let share = |salt: u32| {
            // Scattered enough for the eye.
            let mixed = number.wrapping_mul(5).wrapping_add(salt);
            let mixed = mixed.wrapping_mul(0x9e37_79b9);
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

    pub fn place(&self, area: Rect) -> Pos2 {
        area.lerp_inside(vec2(self.x, self.y))
    }

    /// Falling so many points a second, and somewhere else at the top once
    /// it's past the bottom.
    fn falling(&self, window: Rect, time: f32, speed: f32) -> Pos2 {
        let height = window.height() + 40.0;
        let way = self.y * height + time * speed;
        let round = (way / height) as u32;
        let x = (self.x + round as f32 * 0.618).fract();
        pos2(
            window.left() + x * window.width(),
            window.top() - 20.0 + way % height,
        )
    }
}

/// How far the wind has blown by now: back and forth, unevenly.
fn blown(time: f32) -> f32 {
    let gust = |strength: f32, speed: f32, phase: f32| {
        -strength / speed * ((time * speed + phase).cos() - phase.cos())
    };
    gust(0.6, 0.13, 0.0) + gust(0.3, 0.37, 1.3) + gust(0.4, 0.071, 4.0)
}

/// Back in at the other side once it's out of the window.
fn around(window: Rect, x: f32) -> f32 {
    let width = window.width() + 90.0;
    window.left() - 45.0 + (x - window.left() + 45.0).rem_euclid(width)
}

fn white(strength: f32) -> Color32 {
    Color32::WHITE.gamma_multiply(strength)
}

/// Far flakes are small, slow and faint. Of the near ones some are crystals
/// that turn.
fn snow(painter: &Painter, window: Rect, time: f32, count: u32) {
    let ui = painter.ctx();
    let mut soft = Mesh::with_texture(art::light(ui).id());
    let mut crystals = Mesh::with_texture(crystal(ui).id());
    let wind = blown(time);
    for index in 0..count {
        let flake = Thing::new(index);
        let depth = match index % 20 {
            0..10 => 0.0,
            10..17 => 1.0,
            _ => 2.0,
        };
        let is_crystal = index % 20 == 19;
        let mut at = flake.falling(window, time, 14.0 + depth * 15.0 + 12.0 * flake.speed);
        at.x += wind * (10.0 + 16.0 * depth);
        let sway = (time * 0.7 + flake.phase).sin();
        at.x = around(window, at.x) + sway * 6.0 * (depth + 1.0);
        let size = if is_crystal {
            12.0 + 8.0 * flake.size
        } else {
            3.0 + 3.5 * depth + 2.5 * flake.size
        };
        let snow = Stamp {
            center: at,
            size: Vec2::splat(size),
            turn: if is_crystal {
                flake.phase + time * (flake.speed - 0.5) * 1.6
            } else {
                0.0
            },
            tint: white(0.4 + 0.22 * depth + 0.1 * flake.speed),
        };
        let mesh = if is_crystal { &mut crystals } else { &mut soft };
        stamp(mesh, &snow);
    }
    painter.add(soft);
    painter.add(crystals);
}

/// A flake with six arms, each with two pairs of branches.
fn crystal(ui: &Context) -> TextureHandle {
    drawing(ui, "crystal", Vec2::splat(32.0), |canvas| {
        let arm = path("M0 0V-13M0-6.7L-3.8-10.5M0-6.7L3.8-10.5M0-10.2L-2.7-13M0-10.2L2.7-13");
        for turn in 0..6 {
            let place = Affine::translate((16.0, 16.0))
                * Affine::rotate(f64::from(turn) * std::f64::consts::TAU / 6.0);
            canvas.at(place, |canvas| {
                canvas.stroke(&arm, 1.4, color(0xffffff, 1.0))
            });
        }
    })
}

/// Two-toned petals that tumble in the wind, and now and then a blossom.
fn petals(painter: &Painter, window: Rect, time: f32, count: u32) {
    let ui = painter.ctx();
    let tones = [
        (0xfff1f5, 0xf9a8d4),
        (0xffe4ec, 0xf472b6),
        (0xfdf2f8, 0xfbcfe8),
    ];
    let petals = tones.map(|(light, deep)| petal(ui, light, deep));
    let whole = drawing(ui, "blossom", Vec2::splat(48.0), |canvas| {
        canvas.at(Affine::translate((24.0, 24.0)), |canvas| {
            blossom(canvas, 22.0)
        });
    });
    let mut meshes: Vec<Mesh> = petals
        .iter()
        .chain([&whole])
        .map(|texture| Mesh::with_texture(texture.id()))
        .collect();
    let wind = blown(time);
    for index in 0..count {
        let petal = Thing::new(index);
        let is_whole = index % 14 == 13;
        let mut at = petal.falling(window, time, 22.0 + 30.0 * petal.size);
        at.x = around(
            window,
            at.x + time * (8.0 + 18.0 * petal.speed) + wind * 30.0,
        );
        let flip = petal.phase + time * (1.4 + 2.0 * petal.speed);
        let size = if is_whole {
            20.0 + 8.0 * petal.size
        } else {
            14.0 + 16.0 * petal.size
        };
        let tumble = vec2(
            flip.cos().abs().max(0.12),
            0.75 + 0.25 * (flip * 0.7).sin().abs(),
        );
        let turn = petal.phase + time * (petal.speed - 0.5) * 3.2;
        let falling = Stamp {
            center: at,
            size: tumble * size,
            turn,
            tint: white(0.6 + 0.35 * petal.size),
        };
        let tone = if is_whole {
            tones.len()
        } else {
            index as usize % tones.len()
        };
        stamp(&mut meshes[tone], &falling);
    }
    painter.extend(meshes.into_iter().map(egui::Shape::from));
}

/// With a notch at its tip.
fn petal(ui: &Context, light: u32, deep: u32) -> TextureHandle {
    drawing(ui, ("petal", deep), Vec2::splat(32.0), |canvas| {
        canvas.at(Affine::translate((16.0, 16.0)), |canvas| {
            let petal =
                path("M0 14.4C-13.7 5-8.6-12.2-2.3-13.2L0-9.5L2.3-13.2C8.6-12.2 13.7 5 0 14.4Z");
            let colors = [color(light, 1.0), color(deep, 1.0)];
            canvas.fill(&petal, gradient((0.0, -14.4), (0.0, 14.4), &colors));
            let vein = path("M0 11.5Q.9 0 0-7.9");
            canvas.stroke(&vein, 0.7, color(0xffffff, 0.35));
        });
    })
}

/// Glossy hearts that rise and fade near the top, with sparkles among them.
fn hearts(painter: &Painter, window: Rect, time: f32, count: u32) {
    let ui = painter.ctx();
    let tones = [
        (0xffb3c7, 0xf2557a),
        (0xfda4af, 0xe11d48),
        (0xfbcfe8, 0xec4899),
    ];
    let hearts = tones.map(|(top, bottom)| glossy_heart(ui, top, bottom));
    let mut meshes = hearts
        .each_ref()
        .map(|heart| Mesh::with_texture(heart.id()));
    let mut sparkles = Mesh::with_texture(sparkle(ui).id());
    for index in 0..count {
        let heart = Thing::new(index);
        let mut at = heart.falling(window, time, 14.0 + 30.0 * heart.size);
        at.y = window.top() + window.bottom() - at.y;
        at.x += (time * 0.9 + heart.phase).sin() * (10.0 + 20.0 * heart.speed);
        let height = (at.y - window.top()) / (window.height() * 0.3);
        let beat = 1.0 + (time * 2.2 + heart.phase).sin() * 0.04;
        let rising = Stamp {
            center: at,
            size: Vec2::splat((19.0 + 35.0 * heart.size) * beat),
            turn: (time * 0.8 + heart.phase).sin() * 0.22,
            tint: white((0.35 + 0.45 * heart.size) * height.clamp(0.0, 1.0)),
        };
        stamp(&mut meshes[index as usize % tones.len()], &rising);

        // Each has a sparkle by it now and then.
        const EVERY: f32 = 5.0;
        let turn = time / EVERY + heart.speed;
        let life = turn.fract() * EVERY / 0.8;
        if life < 1.0 {
            let near = Thing::new(index.wrapping_add(turn as u32 * 97));
            let sparkle = Stamp {
                center: at + vec2(near.x - 0.5, near.y - 0.5) * 60.0,
                size: Vec2::splat(6.0 + 6.0 * near.size),
                turn: life,
                tint: white((life * PI).sin() * 0.9),
            };
            stamp(&mut sparkles, &sparkle);
        }
    }
    painter.extend(meshes.into_iter().chain([sparkles]).map(egui::Shape::from));
}

fn glossy_heart(ui: &Context, top: u32, bottom: u32) -> TextureHandle {
    drawing(ui, ("heart", bottom), Vec2::splat(48.0), |canvas| {
        // Room around it for its glow.
        let place = Affine::translate((6.0, 6.0)) * Affine::scale(36.0 / 32.0);
        let glow = |canvas: &mut Canvas| {
            canvas.at(place, |canvas| {
                canvas.fill(&icon::heart(), color(bottom, 0.6))
            });
        };
        canvas.blurred(3.0, glow);
        canvas.at(place, |canvas| {
            let colors = [color(top, 1.0), color(bottom, 1.0)];
            canvas.fill(&icon::heart(), gradient((0.0, 4.0), (0.0, 28.0), &colors));
            let shine = Affine::rotate_about(-0.6, (9.0, 10.0));
            canvas.at(shine, |canvas| {
                canvas.fill(&ellipse(9.0, 10.0, 3.4, 1.9), color(0xffffff, 0.45));
            });
        });
    })
}

fn sparkle(ui: &Context) -> TextureHandle {
    drawing(ui, "sparkle", Vec2::splat(16.0), |canvas| {
        let star = path("M8 1.5Q8 8 14.5 8Q8 8 8 14.5Q8 8 1.5 8Q8 8 8 1.5Z");
        canvas.fill(&star, color(0xffffff, 1.0));
        canvas.stroke(&star, 0.6, color(0xfbcfe8, 0.6));
    })
}

/// A few at a time, some farther away: they flap across, and swoop.
fn bats(painter: &Painter, window: Rect, time: f32) {
    const COUNT: u32 = 7;
    /// How many positions there are of its wings, from down to up.
    const POSES: usize = 9;
    let poses: Vec<TextureHandle> = (0..POSES)
        .map(|pose| {
            bat(
                painter.ctx(),
                pose,
                pose as f32 / (POSES - 1) as f32 * 2.0 - 1.0,
            )
        })
        .collect();
    for index in 0..COUNT {
        let bat = Thing::new(index);
        let speed = 60.0 + 120.0 * bat.size;
        // A while out of sight between two flights.
        let span = window.width() + 160.0 + speed * 7.0;
        let way = bat.x * span + time * speed;
        let flight = Thing::new(index + COUNT * (way / span) as u32);
        let mut x = way % span - 80.0;
        if x > window.width() + 80.0 {
            continue;
        }
        let goes_left = flight.speed < 0.5;
        if goes_left {
            x = window.width() - x;
        }
        let bob = (time * 1.7 + bat.phase).sin() * (8.0 + 18.0 * bat.speed);
        let swoop = (time * 0.45 + bat.phase).sin().max(0.0).powi(3) * (30.0 + 60.0 * bat.y);
        let y = window.height() * (0.05 + 0.55 * flight.y) + bob + swoop;
        let flap = (time * (6.0 + 3.0 * bat.speed) * PI + bat.phase).sin();
        let pose = ((flap + 1.0) / 2.0 * (POSES - 1) as f32).round() as usize;
        let mut mesh = Mesh::with_texture(poses[pose].id());
        let flying = Stamp {
            center: window.min + vec2(x, y),
            size: Vec2::splat((9.0 + 20.0 * bat.size) * 2.0),
            turn: (time * 0.9 + bat.phase).sin() * 0.12,
            tint: white(0.55 + 0.4 * bat.size),
        };
        stamp(&mut mesh, &flying);
        painter.add(mesh);
    }
}

/// `lift` is how far its wings' tips are up, from -1 to 1.
fn bat(ui: &Context, pose: usize, lift: f32) -> TextureHandle {
    // Half its span, which reaches to the drawing's edge.
    const S: f64 = 32.0;
    drawing(ui, ("bat", pose), Vec2::splat(64.0), |canvas| {
        let lift = f64::from(lift);
        for side in [-1.0, 1.0] {
            let tip = (side * S * (0.95 - lift.abs() * 0.12), -lift * S * 0.55);
            let mut wing = vello_cpu::kurbo::BezPath::new();
            wing.move_to((side * S * 0.1, -S * 0.12));
            wing.curve_to(
                (side * S * 0.35, -S * 0.2 + tip.1 * 0.6),
                (side * S * 0.7, tip.1 - S * 0.18),
                tip,
            );
            // Three scallops back to the body.
            let mut last = tip;
            for scallop in [1.0, 2.0, 3.0] {
                let share = scallop / 3.0;
                let x = side * S * (0.95 - share * 0.85) * (1.0 - lift.abs() * 0.1);
                let next = (x, tip.1 * (1.0 - share) + S * 0.12 * share);
                let dent = S * (0.05 + 0.1 * (1.0 - lift.abs()));
                let middle = ((last.0 + next.0) / 2.0, (last.1 + next.1) / 2.0 - dent);
                wing.quad_to(middle, next);
                last = next;
            }
            wing.close_path();
            canvas.at(Affine::translate((S, S)), |canvas| {
                canvas.fill(&wing, color(0x7d6a9c, 1.0));
            });
        }
        canvas.at(Affine::translate((S, S)), |canvas| {
            let fur = color(0x5e4f78, 1.0);
            canvas.fill(&ellipse(0.0, S * 0.02, S * 0.14, S * 0.26), fur);
            let head = path("M-3.2-5.8L-2.6-11.5L-.6-7.7H.6L2.6-11.5L3.2-5.8Z");
            canvas.fill(&head, fur);
            // Its eyes catch the light.
            for x in [-1.4, 1.4] {
                canvas.fill(&circle(x, -5.8, 0.7), color(0xfdba74, 0.9));
            }
        });
    })
}

/// Low on the page, each lit up now and then.
fn fireflies(painter: &Painter, window: Rect, time: f32, count: u32) {
    let mut lights = Mesh::with_texture(art::light(painter.ctx()).id());
    let area = window.with_min_y(window.top() + window.height() * 0.3);
    for index in 0..count {
        let fly = Thing::new(index);
        let way = |speed: f32, turn: f32| (time * speed * (0.5 + fly.speed) + turn).sin();
        let at = fly.place(area)
            + vec2(way(0.23, fly.phase), way(0.31, fly.phase * 2.0)) * vec2(50.0, 28.0)
            + vec2(way(0.71, fly.phase * 3.0), way(0.53, fly.phase)) * vec2(16.0, 12.0);
        let period = 2.2 + 2.8 * fly.speed;
        let turn = (time / period + fly.phase).fract();
        let lit = if turn < 0.3 {
            (turn / 0.3 * PI).sin().powi(2)
        } else {
            0.0
        };
        for (tint, strength, size) in [
            (0xbef264, 0.05 + 0.33 * lit, 70.0 * (0.6 + 0.4 * lit)),
            (0xfef9c3, 0.25 + 0.75 * lit, 10.0),
        ] {
            let light = Stamp {
                center: at,
                size: Vec2::splat(size * (0.7 + 0.6 * fly.size)),
                turn: 0.0,
                tint: adding(rgb(tint), strength),
            };
            stamp(&mut lights, &light);
        }
    }
    painter.add(lights);
}
