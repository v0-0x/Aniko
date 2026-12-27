//! Painting pictures, icons and lines of text.

use std::f32::consts::TAU;
use std::sync::Arc;

use egui::epaint::RectShape;
use egui::epaint::text::TextWrapping;
use egui::text::LayoutJob;
use egui::{
    Align2, Color32, CornerRadius, Direction, FontId, Galley, Painter, Pos2, Rect, Response,
    RichText, Sense, Shape, Stroke, TextFormat, TextureHandle, Ui, Vec2, pos2, vec2,
};
use lucide_icons::Icon;

use crate::ui::art;
use crate::ui::images::Images;
use crate::ui::theme::{self, RADIUS, Theme, rgb};

pub fn icon(icon: Icon, size: f32) -> RichText {
    RichText::new(char::from(icon)).font(theme::icons(size))
}

pub fn paint_icon(painter: &Painter, center: Pos2, icon: Icon, size: f32, color: Color32) {
    let font = theme::icons(size);
    painter.text(center, Align2::CENTER_CENTER, char::from(icon), font, color);
}

/// The same with thinner lines.
pub fn paint_fine_icon(painter: &Painter, center: Pos2, icon: Icon, size: f32, color: Color32) {
    let font = theme::fine_icons(size);
    painter.text(center, Align2::CENTER_CENTER, char::from(icon), font, color);
}

/// Text on at most so many lines, cut short with an ellipsis.
pub fn fit_text(
    painter: &Painter,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
    lines: usize,
) -> Arc<Galley> {
    let mut job = LayoutJob::single_section(text.to_owned(), TextFormat::simple(font, color));
    job.wrap = TextWrapping {
        max_width: width.max(0.0),
        max_rows: lines,
        break_anywhere: lines == 1,
        ..TextWrapping::default()
    };
    painter.layout_job(job)
}

/// Paints one line of text and returns where it is.
pub fn paint_line(
    painter: &Painter,
    at: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Rect {
    let galley = fit_text(painter, text, font, color, width, 1);
    let rect = Rect::from_min_size(at, galley.size());
    painter.galley(at, galley, color);
    rect
}

/// Paints a time whose digits are all as wide, so that nothing moves as it
/// runs, and returns how wide it is. `None` only measures it.
pub fn paint_digits(
    painter: &Painter,
    left_center: Option<Pos2>,
    time: &str,
    font: &FontId,
    color: Color32,
) -> f32 {
    let lay = |letter: char| painter.layout_no_wrap(letter.to_string(), font.clone(), color);
    let digit = lay('0').size().x;
    let mut width = 0.0;
    for letter in time.chars() {
        let text = lay(letter);
        let size = text.size();
        let room = if letter.is_ascii_digit() {
            digit
        } else {
            size.x
        };
        if let Some(at) = left_center {
            let at = at + vec2(width + (room - size.x) / 2.0, -size.y / 2.0);
            painter.galley(at, text, color);
        }
        width += room;
    }
    width
}

/// The same in the middle of a line as high as `height`, whose corner is at
/// `at`.
pub fn paint_in_line(
    painter: &Painter,
    at: Pos2,
    height: f32,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Rect {
    let galley = fit_text(painter, text, font, color, width, 1);
    let rect = Rect::from_min_size(at, vec2(galley.size().x, height));
    let at = at + vec2(0.0, line_shift(&galley, height));
    painter.galley(at, galley, color);
    rect
}

/// The same with its middle as high as `at` is.
pub fn paint_middle(
    painter: &Painter,
    at: Pos2,
    text: &str,
    font: FontId,
    color: Color32,
    width: f32,
) -> Rect {
    let galley = fit_text(painter, text, font, color, width, 1);
    let at = at - vec2(0.0, galley.size().y / 2.0);
    let rect = Rect::from_min_size(at, galley.size());
    painter.galley(at, galley, color);
    rect
}

/// The same, ending at `at`.
pub fn paint_ending(painter: &Painter, at: Pos2, text: &str, font: FontId, color: Color32) -> Rect {
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let at = at - vec2(galley.size().x, galley.size().y / 2.0);
    let rect = Rect::from_min_size(at, galley.size());
    painter.galley(at, galley, color);
    rect
}

/// How far text goes down to stand on whole pixels in the middle of a line as
/// high as `height`.
pub fn line_shift(galley: &Galley, height: f32) -> f32 {
    let glyph = galley.rows.first().and_then(|row| row.glyphs.first());
    glyph.map_or(0.0, |glyph| {
        let ascent = glyph.font_ascent.round();
        let descent = (glyph.font_height - glyph.font_ascent).round();
        ((height - ascent - descent) / 2.0).floor() + ascent - glyph.pos.y
    })
}

/// Paints a picture so that it fills `rect`, cut off where its shape differs.
pub fn paint_picture(
    ui: &Ui,
    images: &mut Images,
    url: &str,
    rect: Rect,
    radius: impl Into<CornerRadius>,
    strength: f32,
) {
    if let Some(picture) = images.get(ui.ctx(), url, rect.width()) {
        paint_filling(ui, &picture, rect, radius, strength);
    }
}

/// The same for a picture that's there, and how much of it has arrived.
pub fn paint_filling(
    ui: &Ui,
    (texture, arrived): &(TextureHandle, f32),
    rect: Rect,
    radius: impl Into<CornerRadius>,
    strength: f32,
) {
    let size = texture.resolution_vec2();
    let scale = (rect.width() / size.x).max(rect.height() / size.y);
    let uv = Rect::from_center_size(pos2(0.5, 0.5), rect.size() / (size * scale));
    let tint = Color32::WHITE.gamma_multiply(strength * arrived);
    let shape = RectShape::filled(rect, radius, tint).with_texture(texture.id(), uv);
    ui.painter().add(shape);
}

/// The art behind the top of a page: it fades into the page below it, and
/// under the words at its left.
pub fn backdrop(ui: &Ui, images: &mut Images, url: &str, rect: Rect, strength: f32) {
    let theme = Theme::of(ui.ctx());
    paint_picture(ui, images, url, rect, 0.0, strength);
    let painter = ui.painter();
    let ground = |strength| theme.background.gamma_multiply(strength);
    let fade = |rect, direction, from, to| {
        painter.add(Shape::gradient_rect(
            rect,
            direction,
            [ground(from), ground(to)],
        ));
    };
    let (middle, bottom) = (rect.center().y, rect.bottom() - rect.height() * 0.2);
    // A little past the edge: a sliver of picture would show there.
    let lower = Rect::from_min_max(pos2(rect.left(), middle), rect.max + vec2(0.0, 1.0));
    // The picture itself ends softly too.
    fade(lower.with_min_y(bottom), Direction::TopDown, 0.0, 1.0);
    fade(rect.with_max_y(middle), Direction::TopDown, 0.1, 0.75);
    fade(lower, Direction::TopDown, 0.75, 1.0);
    let center = rect.center().x;
    let sideways = Direction::LeftToRight;
    fade(rect.with_max_x(center), sideways, 0.9, 0.3);
    fade(rect.with_min_x(center), sideways, 0.3, 0.0);
}

/// How much of something is done, 0 to 1.
pub fn progress_line(painter: &Painter, rect: Rect, share: f32) {
    share_line(painter, rect, share, Theme::of(painter.ctx()).accent);
}

/// The same in a color of its own.
pub fn share_line(painter: &Painter, rect: Rect, share: f32, color: Color32) {
    let theme = Theme::of(painter.ctx());
    let radius = rect.height() / 2.0;
    painter.rect_filled(rect, radius, theme.ink(0.08));
    let done = rect.with_max_x(rect.left() + rect.width() * share.clamp(0.0, 1.0));
    painter.rect_filled(done, radius, color);
}

/// A label on a picture, one of its corners at `at`.
pub fn badge(painter: &Painter, corner: Align2, at: Pos2, symbol: Option<Icon>, text: &str) {
    let colors = (Color32::from_black_alpha(191), Color32::WHITE);
    let galley = painter.layout_no_wrap(text.to_owned(), theme::medium(11.0), colors.1);
    paint_badge(painter, corner, at, symbol, galley, colors, 20.5);
}

/// One that stands out more, on a color.
pub fn colored_badge(
    painter: &Painter,
    corner: Align2,
    at: Pos2,
    symbol: Option<Icon>,
    text: &str,
    ground: Color32,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), theme::semibold(12.0), color);
    paint_badge(painter, corner, at, symbol, galley, (ground, color), 20.0);
}

fn paint_badge(
    painter: &Painter,
    corner: Align2,
    at: Pos2,
    symbol: Option<Icon>,
    text: Arc<Galley>,
    (ground, color): (Color32, Color32),
    height: f32,
) {
    const ICON: f32 = 12.0;
    let icon_width = if symbol.is_some() { ICON + 4.0 } else { 0.0 };
    let size = vec2(text.size().x + icon_width + 12.0, height);
    let rect = corner.anchor_size(at, size);
    painter.rect_filled(rect, RADIUS, ground);
    if let Some(symbol) = symbol {
        let center = pos2(rect.left() + 6.0 + ICON / 2.0, rect.center().y);
        if matches!(symbol, Icon::Star) {
            paint_solid(painter, center, symbol, ICON, rgb(0xfc_d3_4d));
        } else {
            paint_icon(painter, center, symbol, ICON, color);
        }
    }
    let left = rect.left() + 6.0 + icon_width;
    let text_at = pos2(left, rect.center().y - text.size().y / 2.0);
    painter.galley(text_at, text, color);
}

/// Some icons filled in: what plays, stops or was rated. The others as they
/// always are.
pub fn paint_solid(painter: &Painter, center: Pos2, symbol: Icon, size: f32, color: Color32) {
    let shape = match symbol {
        Icon::Play => {
            "M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"
        }
        Icon::Pause => {
            "M15 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1h-3a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1zM6 3h3a1 1 0 0 1 1 1v16a1 1 0 0 1-1 1H6a1 1 0 0 1-1-1V4a1 1 0 0 1 1-1z"
        }
        Icon::Square => "M5 3h14a2 2 0 0 1 2 2v14a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V5a2 2 0 0 1 2-2z",
        Icon::FastForward => {
            "M12 6a2 2 0 0 1 3.414-1.414l6 6a2 2 0 0 1 0 2.828l-6 6A2 2 0 0 1 12 18zM2 6a2 2 0 0 1 3.414-1.414l6 6a2 2 0 0 1 0 2.828l-6 6A2 2 0 0 1 2 18z"
        }
        Icon::Star => {
            "M11.525 2.295a.53.53 0 0 1 .95 0l2.31 4.679a2.123 2.123 0 0 0 1.595 1.16l5.166.756a.53.53 0 0 1 .294.904l-3.736 3.638a2.123 2.123 0 0 0-.611 1.878l.882 5.14a.53.53 0 0 1-.771.56l-4.618-2.428a2.122 2.122 0 0 0-1.973 0L6.396 21.01a.53.53 0 0 1-.77-.56l.881-5.139a2.122 2.122 0 0 0-.611-1.879L2.16 9.795a.53.53 0 0 1 .294-.906l5.165-.755a2.122 2.122 0 0 0 1.597-1.16z"
        }
        Icon::Heart => {
            "M2 9.5a5.5 5.5 0 0 1 9.591-3.676.56.56 0 0 0 .818 0A5.49 5.49 0 0 1 22 9.5c0 2.29-1.5 4-3 5.5l-5.492 5.313a2 2 0 0 1-3 .019L5 15c-1.5-1.5-3-3.2-3-5.5"
        }
        _ => return paint_icon(painter, center, symbol, size, color),
    };
    let to = Rect::from_center_size(center, Vec2::splat(size));
    art::paint(
        painter,
        ("solid", char::from(symbol)),
        24.0,
        to,
        color,
        |canvas| {
            let (shape, white) = (art::path(shape), art::color(0xff_ff_ff, 1.0));
            canvas.fill(&shape, white);
            canvas.stroke(&shape, 2.0, white);
        },
    );
}

/// How far a movement is that starts fast and arrives slowly.
pub fn ease(share: f32) -> f32 {
    1.0 - (1.0 - share.clamp(0.0, 1.0)).powi(4)
}

/// Where something will be once it's there: it pales and comes back.
pub fn paint_waiting(ui: &Ui, rect: Rect, radius: impl Into<CornerRadius>) {
    const TIME: f64 = 1.6;
    if !ui.is_rect_visible(rect) {
        return;
    }
    let mut strength = 1.0;
    if ui.style().animation_time > 0.0 {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(33));
        let share = ui.input(|i| i.time % TIME / TIME) as f32;
        strength -= 0.225 * (1.0 - (TAU * share).cos());
    }
    let color = Theme::of(ui.ctx()).surface.gamma_multiply(strength);
    ui.painter().rect_filled(rect, radius, color);
}

/// Something is under way: most of a ring, turning.
pub fn spinner(ui: &mut Ui, size: f32) -> Response {
    let color = Theme::of(ui.ctx()).accent;
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint_spinner(ui.painter(), rect, color);
    response
}

pub fn paint_spinner(painter: &Painter, rect: Rect, color: Color32) {
    const POINTS: usize = 32;
    if !painter.clip_rect().intersects(rect) {
        return;
    }
    painter.ctx().request_repaint();
    let turned = painter.ctx().input(|i| i.time.fract()) as f32;
    let (radius, width) = (rect.width() * 9.0 / 24.0, rect.width() / 12.0);
    let points = (0..=POINTS).map(|point| {
        let angle = TAU * (turned + 0.8 * point as f32 / POINTS as f32);
        rect.center() + Vec2::angled(angle) * radius
    });
    painter.line(points.collect(), Stroke::new(width, color));
}
