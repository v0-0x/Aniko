//! New Year's fireworks: rockets that burst in several ways.

use std::f32::consts::TAU;

use egui::{Color32, Mesh, Painter, Pos2, Rect, Stroke, Vec2, vec2};

use super::effect::Thing;
use crate::ui::art::{self, Stamp, adding, stamp};
use crate::ui::theme::rgb;

const COLORS: [u32; 7] = [
    0xf5c542, 0xfb7185, 0x60a5fa, 0x34d399, 0xc084fc, 0xf97316, 0xf472b6,
];

/// How long a rocket flies before it bursts, in seconds.
const RISE: f32 = 1.3;
/// How long after one another those of a launch site start.
const EVERY: f32 = 8.0;
const SITES: u32 = 4;

/// Sparks that fly from the same place at once.
struct Burst {
    count: u32,
    /// Points a second at first: those of the slowest, and the fastest.
    speed: (f32, f32),
    color: u32,
    /// In seconds.
    lasts: f32,
    drag: f32,
    gravity: f32,
    /// They flash at the end.
    crackles: bool,
}

impl Burst {
    fn new(count: u32, speed: (f32, f32), color: u32, lasts: f32) -> Self {
        Self {
            count,
            speed,
            color,
            lasts,
            drag: 1.5,
            gravity: 80.0,
            crackles: false,
        }
    }
}

fn bursts(rocket: &Thing, number: u32) -> Vec<Burst> {
    let pick = |n: u32| COLORS[(n as usize) % COLORS.len()];
    let color = pick(number * 3);
    match (rocket.size * 5.0) as u32 {
        0 | 1 => vec![
            Burst::new(70, (60.0, 200.0), color, 1.6),
            Burst::new(20, (30.0, 90.0), 0xfff7ed, 0.9),
        ],
        2 => vec![
            Burst::new(48, (170.0, 170.0), color, 1.3),
            Burst::new(24, (95.0, 95.0), pick(number * 3 + 2), 1.1),
        ],
        // A willow, whose sparks droop and linger.
        3 => vec![Burst {
            drag: 2.2,
            gravity: 46.0,
            ..Burst::new(70, (70.0, 170.0), 0xfbbf24, 3.0)
        }],
        _ => vec![Burst {
            crackles: true,
            ..Burst::new(60, (50.0, 180.0), 0xfef3c7, 1.3)
        }],
    }
}

pub fn paint(painter: &Painter, window: Rect, time: f32) {
    let mut lights = Mesh::with_texture(art::light(painter.ctx()).id());
    for site in 0..SITES {
        let time = time + EVERY * (site as f32 / SITES as f32 + 1.0);
        let number = (time / EVERY) as u32 * SITES + site;
        let rocket = Thing::new(number);
        // Not in step with the others.
        let since = time % EVERY - rocket.speed * 1.5;
        if since < 0.0 {
            continue;
        }
        let top = window.lerp_inside(vec2(0.12 + 0.76 * rocket.x, 0.1 + 0.32 * rocket.y));
        if since < RISE {
            rise(&mut lights, window, top, since);
            continue;
        }
        for (index, burst) in bursts(&rocket, number).iter().enumerate() {
            let salt = number.wrapping_mul(1000) + index as u32 * 500;
            sparks(painter, &mut lights, top, burst, since - RISE, salt);
        }
    }
    painter.add(lights);
}

fn light(lights: &mut Mesh, at: Pos2, size: f32, color: Color32, strength: f32) {
    let light = Stamp {
        center: at,
        size: Vec2::splat(size),
        turn: 0.0,
        tint: adding(color, strength),
    };
    stamp(lights, &light);
}

/// A rocket on its way up, with sparks behind it.
fn rise(lights: &mut Mesh, window: Rect, top: Pos2, since: f32) {
    let start = Pos2::new(top.x - 12.0, window.bottom() + 10.0);
    let at = |time: f32| start.lerp(top, (time / RISE).clamp(0.0, 1.0));
    light(lights, at(since), 10.0, rgb(0xfde68a), 0.9);
    for spark in 1_u8..9 {
        let ago = f32::from(spark) * 0.05;
        let drift = vec2((since * 40.0 + f32::from(spark) * 2.0).sin() * 3.0, 0.0);
        let strength = 0.7 * (1.0 - ago / 0.45);
        light(
            lights,
            at(since - ago) + drift,
            4.0,
            rgb(0xfde68a),
            strength,
        );
    }
}

fn sparks(painter: &Painter, lights: &mut Mesh, from: Pos2, burst: &Burst, since: f32, salt: u32) {
    if since > burst.lasts {
        return;
    }
    // Slowed down by the air, while they fall ever faster.
    let slowed = (1.0 - (-burst.drag * since).exp()) / burst.drag;
    let fallen = burst.gravity * (since - slowed) / burst.drag;
    let falls = burst.gravity * slowed;
    for index in 0..burst.count {
        let spark = Thing::new(salt + index);
        let lasts = burst.lasts * (0.7 + 0.3 * spark.speed);
        let share = since / lasts;
        if share > 1.0 {
            continue;
        }
        let is_glitter = burst.crackles && share > 0.55;
        if is_glitter && Thing::new(salt + index + (since * 30.0) as u32 * 7).x < 0.5 {
            continue;
        }
        let angle = index as f32 / burst.count as f32 * TAU + (spark.x - 0.5) * 0.08;
        let speed = egui::lerp(burst.speed.0..=burst.speed.1, spark.size);
        let way = Vec2::angled(angle) * speed;
        let at = from + way * slowed + vec2(0.0, fallen);
        let now = way * (-burst.drag * since).exp() + vec2(0.0, falls);
        let color = rgb(burst.color);
        let fade = 1.0 - share;
        let streak = Stroke::new(1.6, adding(color, fade * 0.85));
        painter.line_segment([at - now * 0.05, at], streak);
        light(lights, at, 7.0 * (0.6 + 0.6 * fade), color, fade * 0.85);
    }
}
