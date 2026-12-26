//! Each holiday's little drawing: on the logo, and in the Themes menu.

use std::f64::consts::TAU;

use egui::{Color32, Context, Painter, Pos2, Rect, TextureHandle, Vec2, vec2};
use vello_cpu::kurbo::{Affine, BezPath};

use crate::settings::Holiday;
use crate::ui::art::{self, Canvas, Stamp, circle, color, ellipse, path, round_box, stamp};

/// The drawings are this large, in their own units.
const UNITS: f32 = 32.0;

fn drawing(ui: &Context, holiday: Holiday, size: f32) -> TextureHandle {
    let name = (holiday.name(), size as u32);
    art::drawing(ui, name, Vec2::splat(size), |canvas| {
        let scale = Affine::scale(f64::from(size / UNITS));
        canvas.at(scale, |canvas| draw(canvas, holiday));
    })
}

/// Paints it `size` points large, turned by some radians.
pub fn paint(painter: &Painter, center: Pos2, size: f32, turn: f32, holiday: Holiday) {
    if matches!(holiday, Holiday::Off | Holiday::Auto) {
        return;
    }
    let mut mesh = egui::Mesh::with_texture(drawing(painter.ctx(), holiday, size).id());
    let icon = Stamp {
        center,
        size: Vec2::splat(size),
        turn,
        tint: Color32::WHITE,
    };
    stamp(&mut mesh, &icon);
    painter.add(mesh);
}

/// Where it goes on the logo: a hat on top, a pumpkin at its foot.
pub fn paint_on_logo(painter: &Painter, logo: Rect, holiday: Holiday) {
    let (right, top) = (logo.right_top(), logo.top());
    let above = |x: f32, y: f32, size: f32| {
        let corner = Pos2::new(right.x + x, top - y);
        (corner + vec2(-size / 2.0, size / 2.0), size, 0.0)
    };
    let (center, size, turn) = match holiday {
        Holiday::Off | Holiday::Auto => return,
        Holiday::Christmas => {
            let (center, size, _) = above(7.0, 9.0, 19.0);
            (center, size, 18_f32.to_radians())
        }
        Holiday::Halloween => {
            let corner = logo.right_bottom() + vec2(6.0, 5.0);
            (corner - Vec2::splat(7.5), 15.0, 0.0)
        }
        Holiday::Valentine => above(5.0, 5.0, 13.0),
        Holiday::Sakura => above(5.0, 5.0, 14.0),
        Holiday::NewYear => above(6.0, 6.0, 15.0),
        Holiday::Summer => above(4.0, 7.0, 13.0),
    };
    paint(painter, center, size, turn, holiday);
}

/// The outline of a heart in the drawings' units.
pub fn heart() -> BezPath {
    path("M16 28C14 26 3 19 3 11a6.5 6.5 0 0 1 13-1 6.5 6.5 0 0 1 13 1c0 8-11 15-13 17Z")
}

fn draw(canvas: &mut Canvas, holiday: Holiday) {
    match holiday {
        Holiday::Off | Holiday::Auto => {}
        // A Santa hat.
        Holiday::Christmas => {
            let hat = path("M5 21C8 12 14 5 23 5c2 4 3 10 4 16Z");
            canvas.fill(&hat, color(0xe5484d, 1.0));
            let white = color(0xf4f4f5, 1.0);
            canvas.fill(&round_box(3.0, 19.0, 26.0, 7.0, 3.5), white);
            canvas.fill(&circle(23.5, 5.0, 3.5), white);
        }
        // A pumpkin.
        Holiday::Halloween => {
            canvas.stroke(&path("M15 9c0-3 1-5 4-6"), 2.5, color(0x65a30d, 1.0));
            for x in [10.0, 22.0] {
                canvas.fill(&ellipse(x, 19.0, 7.0, 9.0), color(0xea580c, 1.0));
            }
            canvas.fill(&ellipse(16.0, 19.0, 7.5, 10.0), color(0xf97316, 1.0));
            let face = path(
                "M10 16l3 3h-4ZM22 16l-3 3h4ZM10.5 23q5.5 4 11 0q-2 1.5-3 .5l-1 1.5-1.5-1.5-1.5 1.5-1-1.5q-1 1-3-.5Z",
            );
            canvas.fill(&face, color(0x431407, 1.0));
        }
        Holiday::Valentine => canvas.fill(&heart(), color(0xf2557a, 1.0)),
        // A cherry blossom.
        Holiday::Sakura => {
            for petal in 0..5 {
                let turn = f64::from(petal) * TAU / 5.0;
                canvas.at(Affine::rotate_about(turn, (16.0, 16.0)), |canvas| {
                    canvas.fill(&ellipse(16.0, 8.5, 5.0, 7.5), color(0xf9a8d4, 1.0));
                });
            }
            canvas.fill(&circle(16.0, 16.0, 3.2), color(0xfde047, 1.0));
        }
        // Sparkles.
        Holiday::NewYear => {
            let large = path("M13 3l2.4 7.6L23 13l-7.6 2.4L13 23l-2.4-7.6L3 13l7.6-2.4Z");
            canvas.fill(&large, color(0xf5c542, 1.0));
            let small = path("M24 18l1.3 3.7L29 23l-3.7 1.3L24 28l-1.3-3.7L19 23l3.7-1.3Z");
            canvas.fill(&small, color(0xfde68a, 1.0));
        }
        // A paper lantern.
        Holiday::Summer => {
            canvas.stroke(&path("M16 1v4"), 1.5, color(0xa1a1aa, 1.0));
            canvas.fill(&round_box(7.0, 7.0, 18.0, 18.0, 9.0), color(0xef4444, 1.0));
            for y in [4.0, 25.0] {
                canvas.fill(&round_box(11.0, y, 10.0, 3.0, 1.0), color(0x3f3f46, 1.0));
            }
            canvas.stroke(&path("M8 12h16M7 16h18M8 20h16"), 1.2, color(0xb91c1c, 1.0));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_paths_can_be_read() {
        assert!(heart().elements().len() > 4);
    }
}
