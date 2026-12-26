//! Says that programs Sabiko uses aren't installed, and how to get them.

use egui::RichText;
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{Look, button, empty, icon, icon_button, line, muted};
use crate::jobs::Fetch;
use crate::programs::{self, Program};

/// The names of those the user doesn't want to hear of.
const HIDDEN: &str = "programs-notice-hidden";

/// On Home, when something can't be watched or downloaded without them.
#[derive(Default)]
pub struct ProgramsNotice {
    /// Those that aren't there, unless hidden.
    missing: Fetch<Vec<Program>>,
}

impl ProgramsNotice {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        if !cx.settings.online_stream.enabled {
            return;
        }
        if self.missing.is_idle() {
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
            looks = button(ui, Look::Word, Some(Icon::RefreshCw), "Check again").clicked();
            hides = icon_button(ui, Icon::X, "Don't show this again").clicked();
        });
        for program in missing {
            muted(ui, format!("{}: {}", program.name, program.about));
            how_to_get(ui, program);
        }
        if hides {
            let is_saved = cx.backend.db.set_kv(HIDDEN, &names.join(","));
            cx.backend.report(is_saved);
        }
        if hides || looks {
            self.look(cx);
        }
    }

    fn look(&mut self, cx: &Cx<'_>) {
        self.missing.start(cx.backend.run(|b| {
            let settings = b.settings();
            let ani_cli = b.sharing.lacks_ani_cli(b).then_some(programs::ANI_CLI);
            let ffmpeg = Some(programs::FFMPEG).filter(|p| !p.is_installed(&settings));
            let missing: Vec<_> = ani_cli.into_iter().chain(ffmpeg).collect();
            let names: Vec<_> = missing.iter().map(|p| p.name).collect();
            let hidden: String = b.db.get_kv(HIDDEN).unwrap_or_default();
            Ok(if hidden == names.join(",") {
                Vec::new()
            } else {
                missing
            })
        }));
    }
}

/// In place of what can't be there without it. Says whether to check again.
pub fn needed(ui: &mut egui::Ui, program: &Program, text: &str) -> bool {
    let title = format!("{} isn't installed", program.name);
    empty(ui, Icon::Wrench, &title, text);
    ui.vertical_centered(|ui| {
        ui.allocate_ui(egui::vec2(460.0, 40.0), |ui| how_to_get(ui, program));
        button(ui, Look::Word, Some(Icon::RefreshCw), "Check again").clicked()
    })
    .inner
}

/// The command that installs it here, or the page that says how.
pub fn how_to_get(ui: &mut egui::Ui, program: &Program) {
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
