//! What's shown when Sabiko can't start.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{CentralPanel, Frame, Margin, RichText, ScrollArea, ViewportBuilder, ViewportCommand};

use crate::paths;

use super::theme::{self, Theme};
use super::widgets::{Look, button, muted};
use crate::desktop::MainThread;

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
        let frame = Frame::central_panel(ui.style()).inner_margin(Margin::same(26));
        CentralPanel::default().frame(frame).show(ui, |ui| {
            ui.label(RichText::new("Sabiko couldn't start").font(theme::bold(20.0)));
            ui.add_space(4.0);
            ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                muted(ui, &self.reason);
                let place = paths::data_dir().display().to_string();
                muted(ui, format!("What it keeps is in {place}."));
            });
            ui.add_space(14.0);
            ui.horizontal(|ui| {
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
            });
        });
    }
}
