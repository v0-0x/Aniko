//! What plays in an mpv of its own, in the corner of the window.

use egui::{Area, Context, Frame, Id, Margin, Order, Rect, Sense, Stroke, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{icon_button, paint_line, paint_picture, progress_line};
use crate::util::format::clock;

const WIDTH: f32 = 380.0;

pub fn show(ui: &Context, cx: &mut Cx<'_>) {
    let Some(now) = cx.backend.outside.now() else {
        return;
    };
    let theme = Theme::of(ui);
    let window = ui.content_rect();
    let area = Area::new(Id::unique("now playing"))
        .order(Order::Middle)
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(window.max - vec2(20.0, 20.0));
    let frame = Frame::new()
        .fill(theme.surface)
        .stroke(Stroke::new(1.0, theme.ink(0.2)))
        .corner_radius(10)
        .inner_margin(Margin::same(12));
    area.show(ui, |ui| {
        frame.show(ui, |ui| {
            let request = &now.request;
            let (rect, response) = ui.allocate_exact_size(vec2(WIDTH, 64.0), Sense::click());
            let cover = Rect::from_min_size(rect.min, vec2(45.0, 64.0));
            let image = request.media.as_ref().map_or("", |m| m.cover());
            paint_picture(ui, cx.images, image, cover, 5.0, 1.0);
            let mut at = cover.right_top() + vec2(12.0, 0.0);
            let title = request.media.as_ref().map(|m| cx.title(m));
            let texts = [
                (
                    title.unwrap_or(&request.title),
                    theme::medium(14.0),
                    theme.text,
                ),
                (
                    &*match request.episode {
                        0 => request.title.clone(),
                        episode => format!("Episode {episode}"),
                    },
                    theme::sans(13.0),
                    theme.muted,
                ),
                ("Playing in mpv", theme::sans(12.0), theme.faint),
            ];
            for (text, font, color) in texts {
                paint_line(ui.painter(), at, text, font, color, rect.right() - at.x);
                at.y += 22.0;
            }
            if let Some(media) = &request.media
                && response.on_hover_text("Open its page").clicked()
            {
                cx.open_media(media);
            }
            let share = if now.duration > 0.0 {
                (now.position / now.duration) as f32
            } else {
                0.0
            };
            let (bar, _) = ui.allocate_exact_size(vec2(WIDTH, 3.0), Sense::hover());
            progress_line(ui.painter(), bar, share);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let outside = &cx.backend.outside;
                if icon_button(ui, Icon::Undo2, "10 seconds back").clicked() {
                    outside.seek_by(-10.0);
                }
                let (symbol, label) = if now.paused {
                    (Icon::Play, "Play")
                } else {
                    (Icon::Pause, "Pause")
                };
                if icon_button(ui, symbol, label).clicked() {
                    outside.toggle_pause();
                }
                if icon_button(ui, Icon::Redo2, "85 seconds on, past an opening").clicked() {
                    outside.seek_by(85.0);
                }
                ui.add_space(8.0);
                let at = format!("{} / {}", clock(now.position), clock(now.duration));
                ui.label(
                    egui::RichText::new(at)
                        .font(theme::mono(12.5))
                        .color(theme.muted),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if icon_button(ui, Icon::X, "Close mpv").clicked() {
                        outside.stop();
                    }
                });
            });
        });
    });
}
