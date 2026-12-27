//! Says that programs Sabiko uses aren't installed, and how to get them.

use std::sync::Arc;

use egui::{Align, Frame, Layout, Margin, RichText, Stroke};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, RADIUS, Theme};
use super::widgets::{
    Button, Look, Size, button, icon, icon_button, line, muted, progress_line, words,
};
use crate::backend::Backend;
use crate::jobs::Fetch;
use crate::programs::{self, Program, Progress};

/// On Home, when something can't be watched or downloaded without them.
#[derive(Default)]
pub struct ProgramsNotice {
    /// Those that aren't there, unless hidden.
    missing: Fetch<Vec<Program>>,
    /// Whether some are being installed: then they're looked for again after.
    is_installing: bool,
}

impl ProgramsNotice {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        if !cx.settings.online_stream.enabled {
            return;
        }
        let is_installing = cx.backend.installer.is_working();
        let was_installing = std::mem::replace(&mut self.is_installing, is_installing);
        if self.missing.is_idle() || (was_installing && !is_installing) {
            self.look(cx);
        }
        self.missing.poll();
        let Some(missing) = self.missing.get() else {
            return;
        };
        // A computer whose own there is to use may be on again.
        let has_hosts = cx.backend.sharing.ani_cli_from(cx.backend).is_some();
        let is_needed = |p: &&Program| !(has_hosts && p.name == programs::ANI_CLI.name);
        let missing: Vec<_> = missing.iter().filter(is_needed).collect();
        if missing.is_empty() {
            return;
        }
        let theme = Theme::of(ui.ctx());
        let names: Vec<_> = missing.iter().map(|p| p.name).collect();
        let (mut hides, mut looks) = (false, false);
        ui.add_space(16.0);
        line(ui, |ui| {
            ui.label(icon(Icon::Wrench, 16.0).color(theme.accent));
            let verb = if names.len() == 1 { "isn't" } else { "aren't" };
            let text = format!("{} {verb} installed", names.join(" and "));
            ui.label(RichText::new(text).font(theme::medium(15.0)));
            ui.add_space(8.0);
            let can_install = missing.iter().all(|program| program.can_install());
            if missing.len() > 1 && can_install && !is_installing {
                let label = "Install missing programs";
                if button(ui, Look::Filled, Some(Icon::Download), label).clicked() {
                    programs::install(cx.backend, missing.iter().map(|p| p.name));
                }
            }
            looks = button(ui, Look::Word, Some(Icon::RefreshCw), "Check again").clicked();
            hides = icon_button(ui, Icon::X, "Don't show this again").clicked();
        });
        for program in &missing {
            muted(ui, format!("{}: {}", program.name, program.about));
            how_to_get(ui, cx, program);
        }
        if hides {
            let is_saved = programs::hide(&cx.backend.db, missing);
            cx.backend.report(is_saved);
        }
        if hides || looks {
            self.look(cx);
        }
    }

    fn look(&mut self, cx: &Cx<'_>) {
        let look = |b: &Arc<Backend>| Ok(programs::missing(b));
        self.missing.start(cx.backend.run(look));
    }
}

/// In place of what can't be there without it. Says whether to check again,
/// also once it's there.
pub fn needed(ui: &mut egui::Ui, cx: &Cx<'_>, program: &Program) -> bool {
    let theme = Theme::of(ui.ctx());
    let mut checks = false;
    let line = Stroke::new(1.0, theme.warning().gamma_multiply(0.45));
    let frame = Frame::new().stroke(line).corner_radius(RADIUS);
    frame
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.label(icon(Icon::Terminal, 20.0).color(theme.warning()));
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 4.0;
                    let title = format!("{} isn't installed", program.name);
                    words(ui, title, theme::medium(14.0), theme.warning_link(), 20.0);
                    let text = "Install it, or pick another provider.";
                    words(ui, text, theme::sans(14.0), theme.muted, 20.0);
                    how_to_get(ui, cx, program);
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let again = Button::new("Check again").with(Icon::RefreshCw);
                    checks = again.size(Size::Small).show(ui).clicked();
                });
            });
        });
    checks || program.is_installed(cx.settings)
}

/// Installs it here, or has the command for that, or the page that says how.
pub fn how_to_get(ui: &mut egui::Ui, cx: &Cx<'_>, program: &Program) {
    let progress = cx.backend.installer.progress(program.name);
    if let Some(progress) = progress.as_ref().filter(|p| !p.has_failed) {
        return installing(ui, progress);
    }
    if program.can_install() {
        let label = if let Some(failed) = &progress {
            muted(ui, &failed.message);
            "Try again"
        } else {
            "Install"
        };
        if button(ui, Look::Word, Some(Icon::Download), label).clicked() {
            programs::install(cx.backend, [program.name]);
        }
        return;
    }
    ui.horizontal(|ui| match program.install_command() {
        Some(command) => {
            if icon_button(ui, Icon::Copy, "Copy the command").clicked() {
                ui.copy_text(command.clone());
            }
            ui.label(RichText::new(command).font(theme::mono(12.0)));
        }
        None => {
            if button(ui, Look::Word, Some(Icon::ExternalLink), "How to install").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(program.page));
            }
        }
    });
}

fn installing(ui: &mut egui::Ui, progress: &Progress) {
    ui.vertical(|ui| {
        ui.set_width(260.0);
        muted(ui, &progress.message);
        let size = egui::vec2(ui.available_width(), 4.0);
        let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
        progress_line(ui.painter(), rect, progress.done.unwrap_or_default());
    });
}
