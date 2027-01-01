//! What a holiday has behind the pages: still while they scroll, and covered
//! by their artwork.

use egui::{Color32, Context, Painter, Rect, TextureHandle, Vec2, pos2, vec2};
use vello_cpu::kurbo::{Affine, BezPath};
use vello_cpu::peniko::Gradient;

use super::effect::Thing;
use super::icon;
use crate::settings::Holiday;
use crate::ui::art::{
    self, Canvas, Stamp, circle, color, drawing, ellipse, glow, gradient, path, stamp,
};
use crate::ui::theme::{Theme, rgb};

pub fn paint(painter: &Painter, window: Rect, holiday: Holiday) {
    let ui = painter.ctx();
    let picture = |texture: TextureHandle, at: Rect, strength: f32| {
        let all = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        let tint = Color32::WHITE.gamma_multiply(strength);
        painter.image(texture.id(), at, all, tint);
    };
    match holiday {
        Holiday::Off | Holiday::Auto => return,
        Holiday::Halloween => {
            let at = window.right_top() + vec2(-276.0, 112.0);
            picture(moon(ui), Rect::from_min_size(at, MOON), 1.0);
        }
        Holiday::Sakura => {
            let at = window.right_top() + vec2(-BRANCH.x, 96.0);
            picture(branch(ui), Rect::from_min_size(at, BRANCH), 0.55);
        }
        Holiday::Valentine => {
            let at = window.right_top() - vec2(HEARTS.x, 0.0);
            let upper = [
                (80.0, 24.0, 60.0, 0.1, 5.0),
                (150.0, 90.0, 34.0, 0.14, 2.0),
                (20.0, 110.0, 22.0, 0.12, 0.0),
                (190.0, 20.0, 18.0, 0.16, 0.0),
            ];
            let hearts = hearts(ui, "upper hearts", &upper);
            picture(hearts, Rect::from_min_size(at, HEARTS), 1.0);
            let at = window.left_bottom() - vec2(0.0, HEARTS.y);
            let lower = [
                (30.0, 20.0, 70.0, 0.08, 5.0),
                (120.0, 90.0, 28.0, 0.12, 2.0),
                (20.0, 120.0, 20.0, 0.14, 0.0),
            ];
            let hearts = self::hearts(ui, "lower hearts", &lower);
            picture(hearts, Rect::from_min_size(at, HEARTS), 1.0);
        }
        // A night sky with gold in it.
        Holiday::NewYear => stars(painter, window, 70, 0.7, |index| {
            rgb(if index % 5 == 0 { 0xfde68a } else { 0xe0e7ff })
        }),
        Holiday::Summer => stars(painter, window, 40, 0.5, |_| rgb(0xccfbf1)),
        Holiday::Christmas => {
            let at = window.with_min_y(window.bottom() - SNOW.y);
            picture(settled_snow(ui), at, 1.0);
        }
    }
    // The holiday's light, from the top.
    let light = Stamp {
        center: window.center_top() - vec2(0.0, 120.0),
        size: vec2(2200.0, 560.0),
        turn: 0.0,
        tint: Theme::of(ui).accent.gamma_multiply(0.12),
    };
    let mut mesh = egui::Mesh::with_texture(art::light(ui).id());
    stamp(&mut mesh, &light);
    painter.with_clip_rect(window).add(mesh);
}

const MOON: Vec2 = vec2(260.0, 220.0);
const BRANCH: Vec2 = vec2(360.0, 230.0);
const HEARTS: Vec2 = vec2(260.0, 180.0);
const SNOW: Vec2 = vec2(1000.0, 64.0);

/// A pale moon in an orange haze.
fn moon(ui: &Context) -> TextureHandle {
    drawing(ui, "moon", MOON, |canvas| {
        let center = (150.0, 95.0);
        let haze = [color(0xfdba74, 0.16), color(0xfdba74, 0.0)];
        canvas.fill(&circle(150.0, 95.0, 110.0), glow(center, 110.0, &haze));
        let face = [color(0xfffbeb, 0.26), color(0xfde68a, 0.14)];
        let face = glow((141.0, 84.0), 60.0, &face);
        canvas.fill(&circle(150.0, 95.0, 44.0), face);
        for (x, y, radius) in [(136.0, 84.0, 8.0), (163.0, 108.0, 11.0), (158.0, 78.0, 5.0)] {
            canvas.fill(&circle(x, y, radius), color(0x000000, 0.06));
        }
    })
}

/// A cherry branch that reaches in from the right.
fn branch(ui: &Context) -> TextureHandle {
    const BLOSSOMS: [(f64, f64, f64, f64); 10] = [
        (300.0, 32.0, 13.0, 10.0),
        (262.0, 50.0, 10.0, 40.0),
        (232.0, 96.0, 12.0, -20.0),
        (214.0, 180.0, 10.0, 25.0),
        (190.0, 70.0, 14.0, 0.0),
        (140.0, 42.0, 10.0, 30.0),
        (106.0, 46.0, 8.0, -10.0),
        (120.0, 104.0, 12.0, 15.0),
        (104.0, 168.0, 9.0, 50.0),
        (74.0, 128.0, 11.0, -30.0),
    ];
    drawing(ui, "branch", BRANCH, |canvas| {
        let wood = color(0x5b3a37, 1.0);
        let boughs = path(
            "M362 18C300 30 250 60 196 66S110 96 70 130M250 52C238 84 240 112 226 140M196 66C180 46 160 40 140 42M120 104C112 126 116 150 104 170",
        );
        canvas.stroke(&boughs, 4.0, wood);
        let twigs = path("M226 140c-6 16-4 30-12 42M140 42c-14-2-26 6-36 4");
        canvas.stroke(&twigs, 2.4, wood);
        for (x, y, radius, turn) in BLOSSOMS {
            let place = Affine::translate((x, y)) * Affine::rotate(f64::to_radians(turn));
            canvas.at(place, |canvas| blossom(canvas, radius));
        }
        for (x, y) in [(330.0, 22.0), (244.0, 120.0), (160.0, 86.0), (90.0, 150.0)] {
            canvas.fill(&ellipse(x, y, 3.5, 5.0), color(0xf472b6, 1.0));
        }
    })
}

/// A cherry petal that points up from where its blossom's middle is.
fn petal(r: f64) -> BezPath {
    let mut petal = BezPath::new();
    petal.move_to((0.0, 0.0));
    petal.curve_to((-r * 0.55, -r * 0.3), (-r * 0.45, -r), (-r * 0.1, -r));
    petal.line_to((0.0, -r * 0.82));
    petal.line_to((r * 0.1, -r));
    petal.curve_to((r * 0.45, -r), (r * 0.55, -r * 0.3), (0.0, 0.0));
    petal
}

pub fn blossom(canvas: &mut Canvas, radius: f64) {
    let colors = [color(0xf472b6, 1.0), color(0xfdf2f8, 1.0)];
    let paint: Gradient = gradient((0.0, 0.0), (0.0, -radius), &colors);
    for turn in 0..5 {
        let turn = Affine::rotate(f64::from(turn) * std::f64::consts::TAU / 5.0);
        canvas.at(turn, |canvas| canvas.fill(&petal(radius), paint.clone()));
    }
    canvas.fill(&circle(0.0, 0.0, radius * 0.16), color(0xfde047, 1.0));
}

/// Soft hearts, each with its place, size, strength and how blurred it is.
fn hearts(ui: &Context, name: &str, hearts: &[(f64, f64, f64, f32, f32)]) -> TextureHandle {
    drawing(ui, name, HEARTS, |canvas| {
        for (x, y, size, strength, blur) in hearts {
            let place = Affine::translate((*x, *y)) * Affine::scale(size / 32.0);
            let draw = |canvas: &mut Canvas| {
                canvas.at(place, |canvas| {
                    canvas.fill(&icon::heart(), color(0xf472b6, *strength));
                });
            };
            if *blur > 0.0 {
                canvas.blurred(*blur, draw);
            } else {
                draw(canvas);
            }
        }
    })
}

/// A few stars, always in the same places.
fn stars(
    painter: &Painter,
    window: Rect,
    count: u32,
    strength: f32,
    color: impl Fn(u32) -> Color32,
) {
    let sky = window.with_max_y(window.top() + window.height() * 0.38);
    for index in 0..count {
        let star = Thing::new(index);
        let strength = (0.25 + 0.55 * star.speed) * strength;
        let color = color(index).gamma_multiply(strength);
        painter.circle_filled(star.place(sky), 0.5 + 1.3 * star.size, color);
    }
}

/// Snow along the bottom, as wide as the window.
fn settled_snow(ui: &Context) -> TextureHandle {
    drawing(ui, "snow", SNOW, |canvas| {
        let hills = [
            (
                "M0 40C80 30 140 46 230 38S380 26 470 36 640 48 730 38 880 28 1000 36V64H0Z",
                0.07,
            ),
            (
                "M0 50C100 42 170 56 270 50S420 40 520 48 700 58 800 50 920 44 1000 48V64H0Z",
                0.08,
            ),
        ];
        for (hill, strength) in hills {
            canvas.fill(&path(hill), color(0xf8fafc, strength));
        }
    })
}
