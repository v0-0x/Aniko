//! What's shown when Sabiko can't start.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{CentralPanel, Frame, Id, Margin, RichText, ViewportBuilder, ViewportCommand};

use super::theme::{self, Theme};
use super::widgets::{Look, button, scrolled_at};
use crate::desktop::MainThread;
use crate::paths;

/// How wide its words are at most.
const WIDTH: f32 = 448.0;

struct Failure {
    reason: String,
    tries_again: Arc<AtomicBool>,
}

/// Says why, and whether to try again.
pub fn show(main_thread: &mut MainThread, reason: &str) -> eframe::Result<bool> {
    let tries_again = Arc::new(AtomicBool::new(false));
    let failure = Failure {
        reason: reason.to_owned(),
        tries_again: Arc::clone(&tries_again),
    };
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Sabiko")
            .with_app_id("sabiko")
            .with_inner_size([520.0, 260.0]),
        renderer: eframe::Renderer::Glow,
        centered: true,
        ..Default::default()
    };
    let start = move |cc: &eframe::CreationContext<'_>| {
        theme::install_fonts(&cc.egui_ctx);
        Theme::find("").apply(&cc.egui_ctx, false);
        Ok(Box::new(failure) as Box<dyn eframe::App>)
    };
    main_thread.show(options, Box::new(start))?;
    Ok(tries_again.load(Ordering::Relaxed))
}

impl eframe::App for Failure {
    fn ui(&mut self, ui: &mut egui::Ui, _: &mut eframe::Frame) {
        let theme = Theme::of(ui.ctx());
        let frame = Frame::central_panel(ui.style()).inner_margin(Margin::same(24));
        CentralPanel::default().frame(frame).show(ui, |ui| {
            let window = ui.max_rect();
            // As high as it was the last time, to be in the middle.
            let id = ui.scope_id().with("height");
            let before = remembered(ui, id);
            ui.add_space(((window.height() - before) / 2.0).max(0.0));
            let shown = ui.vertical_centered(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.set_max_width(WIDTH.min(window.width()));
                ui.label(RichText::new("Aniko couldn't start").font(theme::bold(18.0)));
                ui.add_space(8.0);
                let place = paths::data_dir().display().to_string();
                let text = format!(
                    "What it keeps is in {place}. If trying again doesn't help, send what's \
                     below."
                );
                ui.label(
                    RichText::new(text)
                        .size(14.0)
                        .line_height(Some(20.0))
                        .color(theme.muted),
                );
                ui.add_space(12.0);
                scrolled_at(130.0).show(ui, |ui| {
                    let reason = RichText::new(&self.reason).font(theme::mono(12.0));
                    ui.label(reason.color(theme.muted));
                });
                ui.add_space(20.0);
                self.buttons(ui);
            });
            remember(ui, id, shown.response.rect.height());
        });
    }
}

impl Failure {
    fn buttons(&self, ui: &mut egui::Ui) {
        let id = ui.scope_id().with("buttons");
        let before = remembered(ui, id);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            ui.add_space(((ui.available_width() - before) / 2.0).max(0.0));
            let start = ui.cursor().left();
            if button(ui, Look::Filled, None, "Try again").clicked() {
                self.tries_again.store(true, Ordering::Relaxed);
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            if button(ui, Look::Word, None, "Copy details").clicked() {
                ui.ctx().copy_text(self.reason.clone());
            }
            if button(ui, Look::Word, None, "Quit").clicked() {
                ui.ctx().send_viewport_cmd(ViewportCommand::Close);
            }
            remember(ui, id, ui.min_rect().right() - start);
        });
    }
}

/// How large something was the last time: it's centered by that.
fn remembered(ui: &egui::Ui, id: Id) -> f32 {
    let size = ui.ctx().data(|data| data.get_temp(id));
    size.unwrap_or_default()
}

fn remember(ui: &egui::Ui, id: Id, size: f32) {
    if (size - remembered(ui, id)).abs() > 0.5 {
        ui.ctx().data_mut(|data| data.insert_temp(id, size));
        ui.ctx().request_repaint();
    }
}
