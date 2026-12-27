//! Says that programs Sabiko uses aren't installed, and how to get them.

use std::sync::Arc;

use egui::{Align, Frame, Layout, Margin, Stroke};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, RADIUS, Theme};
use super::widgets::{
    Below, Button, Look, Note, Size, button, command_line, icon, muted, paragraph, progress_line,
    words,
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
        let title = if is_installing {
            "Installing the programs Aniko uses…".to_owned()
        } else {
            format!("Aniko needs {}", listed(&names))
        };
        let can_install = missing.iter().all(|program| program.can_install());
        let progress: Vec<_> = names
            .iter()
            .filter_map(|name| Some((*name, cx.backend.installer.progress(name)?)))
            .collect();
        let failures: Vec<_> = progress
            .iter()
            .filter(|(_, progress)| progress.has_failed)
            .map(|(name, progress)| format!("{name} ({})", progress.message))
            .collect();
        let text = if is_installing {
            let now = progress.iter().find(|(_, p)| !p.has_failed);
            now.map_or("Starting…".to_owned(), |(_, p)| p.message.clone())
        } else if !failures.is_empty() {
            format!("Not installed: {}", failures.join(", "))
        } else if can_install {
            "Aniko can download them. No administrator rights needed.".to_owned()
        } else {
            let them = if missing.len() == 1 { "it" } else { "them" };
            format!("Get {them} like this, then check again.")
        };
        let (mut hides, mut looks) = (false, false);
        let buttons = |ui: &mut egui::Ui| {
            let hide = Button::icon(Icon::X, "Hide").size(Size::Small);
            hides = hide.show(ui).clicked();
            if is_installing {
                return;
            }
            let small = |label| Button::new(label).size(Size::Small);
            if !can_install {
                let check = small("Check again").with(Icon::RefreshCw);
                looks = check.show(ui).clicked();
                return;
            }
            let label = if failures.is_empty() {
                "Install"
            } else {
                "Try again"
            };
            let install = small(label).look(Look::Filled).with(Icon::Download);
            if install.show(ui).clicked() {
                programs::install(cx.backend, names.iter().copied());
            }
        };
        let mut by_hand = |ui: &mut egui::Ui| {
            for (index, program) in missing.iter().enumerate() {
                if index > 0 {
                    ui.add_space(16.0);
                }
                let about = format!("{}: {}", program.name, program.about);
                paragraph(ui, &about, theme::sans(13.0), theme.muted, 19.5, 2);
                how_to_get(ui, cx, program);
            }
        };
        let below: Option<Below<'_>> = if can_install {
            None
        } else {
            Some(&mut by_hand)
        };
        let note = Note::new(Icon::Wrench, theme.warning(), &title).text(&text);
        note.show_missing(ui, buttons, below);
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

/// Names as in a sentence: "one, two and three".
fn listed(names: &[&str]) -> String {
    match names {
        [first @ .., last] if !first.is_empty() => format!("{} and {last}", first.join(", ")),
        _ => names.concat(),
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
    match program.install_command() {
        Some(command) => command_line(ui, &command),
        None => {
            if button(ui, Look::Word, Some(Icon::ExternalLink), "How to install").clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(program.page));
            }
        }
    }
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
