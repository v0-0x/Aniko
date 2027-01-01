//! Aniko's logo: a sitting cat with an A's outline, on a tile. It's drawn in the
//! theme's ink.

use egui::{Painter, Rect};
use vello_cpu::kurbo::Affine;

use super::art::{self, Canvas, color, path};
use super::theme::Theme;

/// What the app is called on its pages. Outside of them, where it's opened, it
/// goes by another name, as the first Aniko may be there too.
pub const NAME: &str = "Aniko";

const TILE: &str = "\
    M59.86 59.86C59.27 60.45 58.63 60.95 57.87 61.4C57.12 61.85 56.31 62.23 55.33 \
    62.56C54.36 62.88 53.35 63.15 52.01 63.36C50.66 63.58 50.57 63.74 47.24 63.84C43.9 63.95 \
    37.08 64 32 64C26.92 64 20.1 63.95 16.76 63.84C13.43 63.74 13.34 63.58 11.99 63.36C10.65 \
    63.15 9.64 62.88 8.67 62.56C7.69 62.23 6.88 61.85 6.13 61.4C5.37 60.95 4.73 60.45 4.14 \
    59.86C3.55 59.27 3.05 58.63 2.6 57.87C2.15 57.12 1.77 56.31 1.44 55.33C1.12 54.36 0.85 \
    53.35 0.64 52.01C0.42 50.66 0.26 50.57 0.16 47.24C0.05 43.9 0 37.08 0 32C0 26.92 0.05 \
    20.1 0.16 16.76C0.26 13.43 0.42 13.34 0.64 11.99C0.85 10.65 1.12 9.64 1.44 8.67C1.77 \
    7.69 2.15 6.88 2.6 6.13C3.05 5.37 3.55 4.73 4.14 4.14C4.73 3.55 5.37 3.05 6.13 2.6C6.88 \
    2.15 7.69 1.77 8.67 1.44C9.64 1.12 10.65 0.85 11.99 0.64C13.34 0.42 13.43 0.26 16.76 \
    0.16C20.1 0.05 26.92 0 32 0C37.08 0 43.9 0.05 47.24 0.16C50.57 0.26 50.66 0.42 52.01 \
    0.64C53.35 0.85 54.36 1.12 55.33 1.44C56.31 1.77 57.12 2.15 57.87 2.6C58.63 3.05 59.27 \
    3.55 59.86 4.14C60.45 4.73 60.95 5.37 61.4 6.13C61.85 6.88 62.23 7.69 62.56 8.67C62.88 \
    9.64 63.15 10.65 63.36 11.99C63.58 13.34 63.74 13.43 63.84 16.76C63.95 20.1 64 26.92 64 \
    32C64 37.08 63.95 43.9 63.84 47.24C63.74 50.57 63.58 50.66 63.36 52.01C63.15 53.35 62.88 \
    54.36 62.56 55.33C62.23 56.31 61.85 57.12 61.4 57.87C60.95 58.63 60.45 59.27 59.86 \
    59.86Z";

const TAIL: &str = "M45 46.5C54.5 49.5 59.4 44.6 57.4 38.8 55.8 34.2 57.2 31 60.2 29.6";
const CAT: &str = "M23.5 10.5 29.6 18.4H34.4L40.5 10.5 50.5 49H41L32 39.5 23 49H13.5Z";
const NOSE: &str = "M30.9 33.9h2.2l-1.1 1.3Z";
const EYES: &str = "M24.4 31.4q2.4-3 4.8 0M34.8 31.4q2.4-3 4.8 0";
const MOUTH: &str = "M29.2 36.3q1.4 1.9 2.8 0 1.4 1.9 2.8 0";
const WHISKERS: &str = "M15.6 32.6 11.4 31.5M15.2 36 11 36.7M48.4 32.6 51.6 31.5M48.8 36 52 36.7";

/// How large the drawing is, in its own units.
const UNITS: f64 = 64.0;

/// The logo in this square.
pub fn paint_logo(painter: &Painter, to: Rect) {
    let theme = Theme::of(painter.ctx());
    let paint = |name, tint, draw: fn(&mut Canvas)| {
        art::paint(painter, ("logo", name), UNITS, to, tint, |canvas| {
            draw(canvas)
        });
    };
    paint("body", theme.text, draw_body);
    paint("face", theme.background, draw_face);
}

fn draw_body(canvas: &mut Canvas) {
    let white = color(0xff_ff_ff, 1.0);
    let place = Affine::translate((1.2, 1.2)) * Affine::scale(0.9625);
    canvas.at(place, |canvas| canvas.stroke(&path(TILE), 1.7, white));
    canvas.at(Affine::translate((-1.6, 0.0)), |canvas| {
        canvas.stroke(&path(TAIL), 4.4, white);
        canvas.fill(&path(CAT), white);
        canvas.stroke(&path(CAT), 5.0, white);
        canvas.stroke(&path(WHISKERS), 1.5, white);
    });
}

fn draw_face(canvas: &mut Canvas) {
    let white = color(0xff_ff_ff, 1.0);
    canvas.at(Affine::translate((-1.6, 0.0)), |canvas| {
        canvas.fill(&path(NOSE), white);
        canvas.stroke(&path(NOSE), 0.9, white);
        canvas.stroke(&path(EYES), 1.9, white);
        canvas.stroke(&path(MOUTH), 1.6, white);
    });
}
