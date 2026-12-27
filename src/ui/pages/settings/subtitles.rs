//! How subtitles look that don't say so themselves.

use egui::epaint::{Mesh, Vertex, WHITE_UV};
use egui::text::{LayoutJob, TextFormat};
use egui::{Align2, Color32, Rect, Sense, Shape, Ui, pos2, vec2};

use super::looking;
use super::rows::setting;
use crate::settings::{SubtitleBackground, SubtitlePosition, SubtitleSize, SubtitleStyle};
use crate::ui::theme::{self, Theme, rgb};
use crate::ui::widgets::dropdown_of;

pub fn show(ui: &mut Ui, style: &mut SubtitleStyle) {
    let about = "In the in-app player, on this device. Adjust timing with z and x while playing.";
    looking::group(ui, "How subtitles look", about, |ui| {
        if !looking::is_partial(ui) && looking::shows(ui, &[]) {
            ui.add_space(16.0);
            sample(ui, *style);
            ui.add_space(16.0);
        }
        setting(ui, "Size", "", |ui| {
            let sizes = [
                (SubtitleSize::Small, "Small"),
                (SubtitleSize::Medium, "Medium"),
                (SubtitleSize::Large, "Large"),
                (SubtitleSize::ExtraLarge, "Extra large"),
            ];
            dropdown_of(ui, "size", 160.0, &mut style.size, &sizes);
        });
        setting(ui, "Background", "", |ui| {
            let grounds = [
                (SubtitleBackground::None, "None (outlined text)"),
                (SubtitleBackground::Box, "See-through box"),
                (SubtitleBackground::Solid, "Solid box"),
            ];
            dropdown_of(ui, "ground", 192.0, &mut style.background, &grounds);
        });
        let help = "Raise them to clear a TV's edge or a video's own captions.";
        setting(ui, "Position", help, |ui| {
            let positions = [
                (SubtitlePosition::Bottom, "Bottom"),
                (SubtitlePosition::Raised, "Higher up"),
            ];
            dropdown_of(ui, "position", 160.0, &mut style.position, &positions);
        });
    });
}

/// A line of subtitles as they'd look, on something like a video.
fn sample(ui: &mut Ui, style: SubtitleStyle) {
    let size = vec2(ui.available_width(), 112.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    paint_scene(ui, rect);
    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    let font = theme::bold(17.0 * style.size.scale() as f32);
    // Wider than the same letters in a heading.
    let format = TextFormat {
        extra_letter_spacing: 0.018 * font.size,
        ..TextFormat::simple(font, Color32::WHITE)
    };
    let text = "This is how subtitles look.".to_owned();
    let line = painter.layout_job(LayoutJob::single_section(text, format));
    let lift = match style.position {
        SubtitlePosition::Bottom => 12.0,
        SubtitlePosition::Raised => 40.0,
    };
    let size = vec2(line.size().x + 12.0, line.size().y * 1.24);
    let at = pos2(rect.center().x, rect.bottom() - lift);
    let place = Align2::CENTER_BOTTOM.anchor_size(at, size);
    let words = place.center() - line.size() / 2.0;
    match style.background {
        SubtitleBackground::Solid => {
            painter.rect_filled(place, 4.0, Color32::from_black_alpha(235));
        }
        SubtitleBackground::Box => {
            painter.rect_filled(place, 4.0, Color32::from_black_alpha(140));
        }
        SubtitleBackground::None => {
            for by in [
                vec2(-1.5, 0.0),
                vec2(1.5, 0.0),
                vec2(0.0, -1.5),
                vec2(0.0, 1.5),
            ] {
                let at = words + by;
                painter.galley_with_override_text_color(at, line.clone(), Color32::BLACK);
            }
        }
    }
    painter.galley(words, line, Color32::WHITE);
}

/// Three colors from the top left to the bottom right.
fn paint_scene(ui: &Ui, rect: Rect) {
    const COLORS: [Color32; 3] = [rgb(0x02_4a70), rgb(0x31_4158), rgb(0x97_3c00)];
    const STEPS: u32 = 32;
    let color_at = |share: f32| {
        if share < 0.5 {
            COLORS[0].lerp_to_gamma(COLORS[1], share * 2.0)
        } else {
            COLORS[1].lerp_to_gamma(COLORS[2], share * 2.0 - 1.0)
        }
    };
    // A browser has the middle color on the line between the other corners.
    let mut mesh = Mesh::default();
    for step in 0..=STEPS {
        let share = step as f32 / STEPS as f32;
        let x = egui::lerp(rect.x_range(), share);
        for (y, down) in [(rect.top(), 0.0), (rect.bottom(), 1.0)] {
            mesh.vertices.push(Vertex {
                pos: pos2(x, y),
                uv: WHITE_UV,
                color: color_at((share + down) / 2.0),
            });
        }
        if step > 0 {
            let first = step * 2 - 2;
            mesh.add_triangle(first, first + 1, first + 2);
            mesh.add_triangle(first + 1, first + 2, first + 3);
        }
    }
    let painter = ui.painter();
    painter.add(Shape::mesh(mesh));
    round_off(ui, rect, 8.0);
}

/// Has the page's ground over what's outside of round corners.
fn round_off(ui: &Ui, rect: Rect, radius: f32) {
    let ground = Theme::of(ui.ctx()).background;
    let line = egui::Stroke::new(radius * 0.42, ground);
    let around = rect.expand(0.5);
    ui.painter()
        .rect_stroke(around, radius, line, egui::StrokeKind::Outside);
}
