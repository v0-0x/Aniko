//! What hangs from the bar over the pages: lights at Christmas, lanterns in
//! summer, and a cobweb for Halloween.

use std::f32::consts::{PI, TAU};

use egui::epaint::{EllipseShape, QuadraticBezierShape};
use egui::{Color32, Context, Mesh, Painter, Pos2, Rect, Stroke, TextureHandle, Vec2, pos2, vec2};
use vello_cpu::kurbo::{Affine, BezPath};

use crate::settings::Holiday;
use crate::ui::art::{
    self, Canvas, Stamp, circle, color, drawing, ellipse, glow, gradient, path, round_box, stamp,
};
use crate::ui::theme::rgb;

/// `time` is `None` while it's to be still.
pub fn paint(painter: &Painter, window: Rect, holiday: Holiday, time: Option<f32>) {
    match holiday {
        Holiday::Christmas => lights(painter, window, time),
        Holiday::Summer => lanterns(painter, window, time),
        Holiday::Halloween => {
            let at = Rect::from_min_size(window.min, COBWEB);
            let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(cobweb(painter.ctx()).id(), at, all, Color32::WHITE);
        }
        _ => {}
    }
}

/// A wire along the window's top, that dips between its hooks. Gives where
/// each dip starts, and how wide they are.
fn wire(painter: &Painter, window: Rect, span: f32, sag: f32, line: Stroke) -> (Vec<Pos2>, f32) {
    let count = (window.width() / span).round().max(2.0);
    let step = window.width() / count;
    let hooks: Vec<Pos2> = (0..count as usize)
        .map(|n| window.min + vec2(n as f32 * step, 2.0))
        .collect();
    for hook in &hooks {
        let points = [
            *hook,
            *hook + vec2(step / 2.0, 2.0 * sag),
            *hook + vec2(step, 0.0),
        ];
        let dip =
            QuadraticBezierShape::from_points_stroke(points, false, Color32::TRANSPARENT, line);
        painter.add(dip);
    }
    (hooks, step)
}

fn lights(painter: &Painter, window: Rect, time: Option<f32>) {
    const SAG: f32 = 10.0;
    const BULBS: [u32; 5] = [0xef4444, 0x22c55e, 0xfacc15, 0x60a5fa, 0xf97316];
    let (hooks, step) = wire(painter, window, 116.0, SAG, Stroke::new(1.6, rgb(0x1f2a1f)));
    let bulbs = hooks.iter().flat_map(|hook| {
        // A quarter along the dip, at its bottom, and at three quarters.
        [(0.25, 0.75), (0.5, 1.0), (0.75, 0.75)]
            .map(|(along, down)| *hook + vec2(step * along, SAG * down))
    });
    let bulbs: Vec<Pos2> = bulbs.collect();
    let light = |index: usize| {
        let phase = index as f32 * 0.37 / 2.4 * TAU;
        time.map_or(1.0, |time| 0.5 + 0.5 * (time / 2.4 * TAU - phase).cos())
    };
    let mut glows = Mesh::with_texture(art::light(painter.ctx()).id());
    for (index, at) in bulbs.iter().enumerate() {
        let color = rgb(BULBS[index % BULBS.len()]);
        let glow = Stamp {
            center: *at + vec2(0.0, 7.0),
            size: Vec2::splat(22.0),
            turn: 0.0,
            tint: color.gamma_multiply(0.55 * (0.25 + 0.75 * light(index))),
        };
        stamp(&mut glows, &glow);
    }
    painter.add(glows);
    for (index, at) in bulbs.iter().enumerate() {
        let color = rgb(BULBS[index % BULBS.len()]);
        let shine = 0.65 + 0.35 * light(index);
        let color = Color32::BLACK.lerp_to_gamma(color, shine);
        let socket = Rect::from_center_size(*at + vec2(0.0, 0.7), vec2(3.6, 3.4));
        painter.rect_filled(socket, 0.8, rgb(0x3f3f46));
        let bulb = EllipseShape::filled(*at + vec2(0.0, 6.8), vec2(2.9, 4.4), color);
        painter.add(bulb);
        let white = Color32::from_white_alpha(140);
        let glint = EllipseShape::filled(*at + vec2(-1.0, 5.2), vec2(0.7, 1.5), white);
        painter.add(glint);
    }
}

fn lanterns(painter: &Painter, window: Rect, time: Option<f32>) {
    const SAG: f32 = 7.0;
    const SCALE: f32 = 0.78;
    let line = Stroke::new(1.4, rgb(0x3f3f46));
    let (hooks, step) = wire(painter, window, 150.0, SAG, line);
    let ui = painter.ctx();
    let mut red = Mesh::with_texture(lantern(ui, true).id());
    let mut white = Mesh::with_texture(lantern(ui, false).id());
    for (index, hook) in hooks.iter().enumerate() {
        let sway = |time: f32| (time / 3.6 * PI + index as f32 * 0.6).sin() * 4_f32.to_radians();
        let turn = time.map_or(0.0, sway);
        let hook = *hook + vec2(step / 2.0, SAG);
        // It turns around where it hangs.
        let down = egui::emath::Rot2::from_angle(turn) * vec2(0.0, LANTERN.y / 2.0);
        let lantern = Stamp {
            center: hook + down * SCALE,
            size: LANTERN * SCALE,
            turn,
            tint: Color32::WHITE,
        };
        let mesh = if index % 3 == 2 { &mut white } else { &mut red };
        stamp(mesh, &lantern);
    }
    painter.add(red);
    painter.add(white);
}

const LANTERN: Vec2 = vec2(56.0, 52.0);

/// Hanging from the middle of its top.
fn lantern(ui: &Context, is_red: bool) -> TextureHandle {
    let name = if is_red {
        "red lantern"
    } else {
        "white lantern"
    };
    let [paper, bright, rib, tassel] = if is_red {
        [0xb91c1c, 0xef4444, 0x7f1d1d, 0xfca5a5]
    } else {
        [0xe7e5e4, 0xfffbeb, 0xa8a29e, 0xfde68a]
    };
    drawing(ui, name, LANTERN, |canvas| {
        let place = Affine::translate((f64::from(LANTERN.x) / 2.0, 0.0));
        canvas.at(place, |canvas| {
            let halo = [color(0xfdba74, 0.45), color(0xfdba74, 0.0)];
            canvas.fill(&circle(0.0, 24.0, 26.0), glow((0.0, 24.0), 26.0, &halo));
            canvas.stroke(&path("M0 0v6"), 1.2, color(0x52525b, 1.0));
            let sides = [paper, bright, paper].map(|hex| color(hex, 1.0));
            let sides = gradient((-11.0, 0.0), (11.0, 0.0), &sides);
            canvas.fill(&round_box(-11.0, 8.0, 22.0, 30.0, 11.0), sides);
            for y in [15, 22, 29] {
                let curve = path(&format!("M-10.5 {y}q10.5 1.5 21 0"));
                canvas.stroke(&curve, 0.8, color(rib, 0.7));
            }
            for y in [5.0, 37.0] {
                canvas.fill(&round_box(-6.0, y, 12.0, 4.0, 1.0), color(0x27272a, 1.0));
            }
            canvas.stroke(&path("M0 41v7M-2 48h4"), 1.0, color(tassel, 1.0));
        });
    })
}

const COBWEB: Vec2 = vec2(170.0, 170.0);

/// In a corner, with its spider on a thread in the pages' margin.
fn cobweb(ui: &Context) -> TextureHandle {
    drawing(ui, "cobweb", COBWEB, |canvas| {
        canvas.stroke(&threads(120.0), 0.9, color(0xe9d5ff, 0.2));
        canvas.stroke(&path("M12 12V136"), 0.8, color(0xe9d5ff, 0.24));
        canvas.at(Affine::translate((12.0, 144.0)), spider);
    })
}

fn spider(canvas: &mut Canvas) {
    let body = color(0xa78bfa, 0.6);
    let legs = path("M-3-1-8-5M-3 1-9 1M-3 3-8 7M3-1 8-5M3 1 9 1M3 3 8 7");
    canvas.stroke(&legs, 1.0, body);
    canvas.fill(&ellipse(0.0, 0.0, 3.5, 4.5), body);
    canvas.fill(&circle(0.0, -5.5, 2.4), body);
}

/// Threads out from a corner, and rings between them that sag.
fn threads(size: f64) -> BezPath {
    const ANGLES: [f64; 7] = [0.0, 14.0, 29.0, 45.0, 61.0, 76.0, 90.0];
    let at = |angle: f64, reach: f64| {
        let (sin, cos) = angle.to_radians().sin_cos();
        (cos * reach, sin * reach)
    };
    let mut threads = BezPath::new();
    for angle in ANGLES {
        threads.move_to((0.0, 0.0));
        threads.line_to(at(angle, size));
    }
    for reach in [0.22, 0.4, 0.58, 0.76, 0.94].map(|share| share * size) {
        for pair in ANGLES.windows(2) {
            let middle = (pair[0] + pair[1]) / 2.0;
            threads.move_to(at(pair[0], reach));
            threads.quad_to(at(middle, reach * 0.86), at(pair[1], reach));
        }
    }
    threads
}
