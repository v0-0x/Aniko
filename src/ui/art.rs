//! Drawings made of paths, painted once into textures.

use std::fmt::Debug;
use std::hash::Hash;

use egui::{
    Color32, ColorImage, Context, Id, Mesh, Painter, Pos2, TextureHandle, TextureOptions, Vec2,
};
use vello_cpu::color::{AlphaColor, Srgb};
use vello_cpu::kurbo::{Affine, BezPath, Ellipse, Rect, Shape, Stroke};
use vello_cpu::peniko::Gradient;
use vello_cpu::{PaintType, Pixmap, RenderContext, Resources};

type Color = AlphaColor<Srgb>;

/// A color like `0xe5484d`, as see-through as asked for.
pub fn color(hex: u32, strength: f32) -> Color {
    let [_, r, g, b] = hex.to_be_bytes();
    Color::from_rgba8(r, g, b, 255).with_alpha(strength)
}

/// From one color to another, between two points.
pub fn gradient(from: (f64, f64), to: (f64, f64), colors: &[Color]) -> Gradient {
    Gradient::new_linear(from, to).with_stops(colors)
}

/// From one color in the middle to another around it.
pub fn glow(center: (f64, f64), radius: f32, colors: &[Color]) -> Gradient {
    Gradient::new_radial(center, radius).with_stops(colors)
}

/// What an SVG's path says; nothing if that's wrong.
pub fn path(svg: &str) -> BezPath {
    BezPath::from_svg(svg).unwrap_or_default()
}

pub fn ellipse(x: f64, y: f64, width: f64, height: f64) -> BezPath {
    Ellipse::new((x, y), (width, height), 0.0).to_path(0.05)
}

pub fn circle(x: f64, y: f64, radius: f64) -> BezPath {
    ellipse(x, y, radius, radius)
}

/// A box from its left top corner.
pub fn round_box(x: f64, y: f64, width: f64, height: f64, radius: f64) -> BezPath {
    let rect = Rect::new(x, y, x + width, y + height);
    rect.to_rounded_rect(radius).to_path(0.05)
}

/// What a drawing is painted on, in the drawing's own units.
pub struct Canvas {
    context: RenderContext,
    place: Affine,
}

impl Canvas {
    pub fn fill(&mut self, shape: &BezPath, paint: impl Into<PaintType>) {
        self.context.set_paint(paint);
        self.context.fill_path(shape);
    }

    pub fn stroke(&mut self, shape: &BezPath, width: f64, paint: impl Into<PaintType>) {
        self.context.set_stroke(Stroke::new(width));
        self.context.set_paint(paint);
        self.context.stroke_path(shape);
    }

    /// Paints something elsewhere: moved, turned or larger.
    pub fn at(&mut self, place: Affine, draw: impl FnOnce(&mut Self)) {
        let before = self.place;
        self.place = before * place;
        self.context.set_transform(self.place);
        draw(self);
        self.place = before;
        self.context.set_transform(before);
    }

    /// Paints something out of focus.
    pub fn blurred(&mut self, radius: f32, draw: impl FnOnce(&mut Self)) {
        use vello_cpu::filter_effects::{Filter, FilterFunction};
        let blur = Filter::from_function(FilterFunction::Blur { radius });
        self.context.push_filter_layer(blur);
        draw(self);
        self.context.pop_layer();
    }
}

fn render(size: Vec2, scale: f32, draw: impl FnOnce(&mut Canvas)) -> ColorImage {
    let pixels = |points: f32| (points * scale).ceil().clamp(1.0, 4096.0) as u16;
    let (width, height) = (pixels(size.x), pixels(size.y));
    let place = Affine::scale(f64::from(scale));
    let mut context = RenderContext::new(width, height);
    context.set_transform(place);
    let mut canvas = Canvas { context, place };
    draw(&mut canvas);
    let mut pixmap = Pixmap::new(width, height);
    canvas.context.flush();
    canvas.context.render(&mut pixmap, &mut Resources::new());
    let size = [usize::from(width), usize::from(height)];
    ColorImage::from_rgba_premultiplied(size, pixmap.data_as_u8_slice())
}

/// A drawing in a texture, as sharp as the screen is.
#[derive(Clone)]
struct Drawn {
    scale: f32,
    texture: TextureHandle,
}

/// The drawing of this name, `size` points large; painted the first time.
pub fn drawing(
    ui: &Context,
    name: impl Hash + Debug,
    size: Vec2,
    draw: impl FnOnce(&mut Canvas),
) -> TextureHandle {
    let id = Id::unique(("drawing", name));
    let scale = ui.pixels_per_point();
    if let Some(drawn) = ui.data(|d| d.get_temp::<Drawn>(id))
        && drawn.scale == scale
    {
        return drawn.texture;
    }
    let image = render(size, scale, draw);
    let texture = ui.load_texture("drawing", image, TextureOptions::LINEAR);
    let drawn = Drawn {
        scale,
        texture: texture.clone(),
    };
    ui.data_mut(|d| d.insert_temp(id, drawn));
    texture
}

/// Paints a drawing that's `size` large in its own units into a square: it's
/// white, and gets this color.
pub fn paint(
    painter: &Painter,
    name: impl Hash + Debug,
    units: f64,
    to: egui::Rect,
    tint: Color32,
    draw: impl FnOnce(&mut Canvas),
) {
    let width = to.width();
    let name = (name, width.to_bits());
    let texture = drawing(painter.ctx(), name, to.size(), |canvas| {
        canvas.at(Affine::scale(f64::from(width) / units), draw);
    });
    let all = egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0));
    painter.image(texture.id(), to, all, tint);
}

/// Where one of many copies of a drawing goes.
pub struct Stamp {
    pub center: Pos2,
    pub size: Vec2,
    /// In radians, clockwise.
    pub turn: f32,
    pub tint: Color32,
}

/// Adds a copy of the mesh's texture to it.
pub fn stamp(mesh: &mut Mesh, stamp: &Stamp) {
    let first = mesh.vertices.len() as u32;
    let turn = egui::emath::Rot2::from_angle(stamp.turn);
    for (x, y) in [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)] {
        let corner = egui::vec2(x - 0.5, y - 0.5) * stamp.size;
        mesh.vertices.push(egui::epaint::Vertex {
            pos: stamp.center + turn * corner,
            uv: egui::pos2(x, y),
            color: stamp.tint,
        });
    }
    mesh.add_triangle(first, first + 1, first + 2);
    mesh.add_triangle(first, first + 2, first + 3);
}

/// A soft white light, brightest in the middle; made another color by a tint.
pub fn light(ui: &Context) -> TextureHandle {
    drawing(ui, "light", Vec2::splat(64.0), |canvas| {
        let colors = [color(0xffffff, 1.0), color(0xffffff, 0.0)];
        canvas.fill(&circle(32.0, 32.0, 32.0), glow((32.0, 32.0), 32.0, &colors));
    })
}

/// A tint that adds light to what's below, instead of covering it.
pub fn adding(color: Color32, strength: f32) -> Color32 {
    let [r, g, b, _] = color.gamma_multiply(strength).to_array();
    Color32::from_rgba_premultiplied(r, g, b, 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paints_where_it_should() {
        let image = render(Vec2::splat(10.0), 2.0, |canvas| {
            let place = Affine::translate((5.0, 0.0));
            canvas.at(place, |canvas| {
                canvas.fill(&path("M0 0H5V5H0Z"), color(0xff0000, 1.0));
            });
        });
        assert_eq!(image.resolution(), [20, 20]);
        assert_eq!(image[(15, 5)], Color32::from_rgb(255, 0, 0));
        assert_eq!(image[(5, 5)], Color32::TRANSPARENT);
        assert_eq!(image[(15, 15)], Color32::TRANSPARENT);
    }
}
