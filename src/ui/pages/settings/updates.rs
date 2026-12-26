//! This version of Aniko, and newer ones.

use egui::{CursorIcon, Ui};
use lucide_icons::Icon;

use super::looking;
use super::rows::{Row, code, paragraph, setting, status};
use super::sidebar::system;
use crate::settings::Settings;
use crate::ui::brand;
use crate::ui::cx::{Action, Cx};
use crate::ui::theme::{self, Theme};
use crate::ui::updates::{Offer, name_of};
use crate::ui::widgets::{Button, Hint, Look, Size, switch};
use crate::updates::{self, Stage, Status, Version, short};
use crate::util::format::ago;

#[derive(Default)]
pub struct UpdatesSection {
    offer: Offer,
}

impl UpdatesSection {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
        let found = cx.backend.updates.status();
        looking::group(ui, brand::NAME, "", |ui| {
            let help = format!("{} · Desktop", system());
            setting(ui, "Version", &help, |ui| version(ui, &Version::here()));
            setting(ui, "What's new", "", |ui| {
                let button = Button::new("Show").look(Look::Quiet).size(Size::Small);
                if button.show(ui).clicked() {
                    cx.actions.push(Action::ShowNews);
                }
            });
        });
        if !looking::is_partial(ui) {
            ui.add_space(32.0);
            if !self.offer.show(ui, cx, &found, false) {
                ui.add_space(-32.0);
            }
        }
        let about = "New versions are offered here and on Home.";
        looking::group(ui, "Updates", about, |ui| {
            let help = if settings.updates.beta {
                "You get each new version first. Betas can have rough edges."
            } else {
                "Get each new version first, before the stable release."
            };
            let row = Row::new("Beta updates").help(help);
            row.beside(ui, |ui| {
                switch(ui, &mut settings.updates.beta);
            });
            newest(ui, cx, &found);
        });
    }
}

/// A version's number, and the commit it was built from.
fn version(ui: &mut Ui, version: &Version) {
    if !version.commit.is_empty() && !version.number.is_empty() {
        code(ui, short(&version.commit)).hint(&version.commit);
    }
    let color = Theme::of(ui.ctx()).text;
    ui.label(
        egui::RichText::new(name_of(version))
            .size(14.0)
            .color(color),
    );
}

/// How the look for newer ones went, and looking again.
fn newest(ui: &mut Ui, cx: &Cx<'_>, found: &Status) {
    let (word, help, color) = state_of(found, Theme::of(ui.ctx()));
    let row = Row::new("Status").help(&help);
    row.beside(ui, |ui| {
        ui.set_min_height(24.0);
        status(ui, &word, color);
    });
    if let Some(latest) = &found.latest {
        setting(ui, "Newest version", "", |ui| {
            let shown = ui.scope(|ui| version(ui, latest)).response;
            if latest.page.is_empty() {
                return;
            }
            let link = shown.interact(egui::Sense::click());
            if link.hovered() {
                let line = egui::Stroke::new(1.0, Theme::of(ui.ctx()).muted);
                let y = link.rect.bottom();
                ui.painter().hline(link.rect.x_range(), y, line);
            }
            if link.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                ui.ctx().open_url(egui::OpenUrl::new_tab(&latest.page));
            }
        });
    }
    let help = match found.checked_at {
        _ if found.is_checking => "Checking now…".to_owned(),
        0 => "Never".to_owned(),
        at => format!("{}. Checked every 6 hours.", ago(at)),
    };
    let row = Row::new("Last check").help(&help);
    row.words("check for updates").beside(ui, |ui| {
        let button = Button::new("Check for updates").size(Size::Small);
        let button = button.with(Icon::RefreshCw).loading(found.is_checking);
        if button.show(ui).clicked() {
            cx.backend.run(|b| updates::check(b));
        }
    });
    if let Some((what, hint)) = &found.error
        && looking::shows(ui, &["error", what])
    {
        let theme = Theme::of(ui.ctx());
        ui.add_space(14.0);
        paragraph(ui, what, theme::sans(14.0), theme.bad(), 20.0);
        if !hint.is_empty() {
            ui.add_space(4.0);
            paragraph(ui, hint, theme::sans(14.0), theme.muted, 20.0);
        }
        ui.add_space(14.0);
    }
}

/// How it is with newer versions in a word, and what there is to say of it.
fn state_of(found: &Status, theme: Theme) -> (String, String, egui::Color32) {
    let latest = found.latest.as_ref().map(name_of).unwrap_or_default();
    let state = |word: &str, help: &str, color| (word.to_owned(), help.to_owned(), color);
    let accent = theme.accent_word();
    if found.is_checking {
        return state("Checking…", "", theme.muted);
    }
    match found.stage {
        Stage::Downloading | Stage::Installing => {
            return state(&format!("Updating to {latest}"), &found.message, accent);
        }
        Stage::Ready => {
            let word = format!("{latest} installed");
            return state(&word, &found.message, theme.good());
        }
        Stage::Idle | Stage::Failed => {}
    }
    let (word, help, color) = if found.is_available {
        let help = updates::can_install().err().unwrap_or_default();
        (format!("{latest} available"), help, accent)
    } else if found.latest.is_some() {
        ("Up to date".to_owned(), found.note.clone(), theme.good())
    } else if found.error.is_some() {
        return state("Couldn't check", "", theme.warning());
    } else {
        let help = "Checked after Aniko starts, then every 6 hours.";
        return state("Not checked yet", help, theme.muted);
    };
    // Why it didn't work the last time comes first.
    let help = if found.stage == Stage::Failed {
        format!("{} {help}", found.message)
    } else {
        help
    };
    (word, help.trim().to_owned(), color)
}
