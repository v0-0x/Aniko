//! A newer Sabiko: what's new in it, and installing it.

use egui::{Frame, Margin, RichText, ScrollArea, Ui, vec2};
use lucide_icons::Icon;

use super::cx::{Action, Cx};
use super::theme::{self, Theme};
use super::widgets::{Look, button, icon, icon_button, line, muted, progress_line};
use crate::settings::Settings;
use crate::updates::{self, Stage, Status, Version};
use crate::util::format::{ago, count};

/// What there's to say on Home, if anything is.
pub fn banner(ui: &mut Ui, cx: &mut Cx<'_>) {
    let status = cx.backend.updates.status();
    let Some(latest) = &status.latest else { return };
    let is_news = status.is_available || status.stage != Stage::Idle;
    let is_put_off = || updates::is_put_off(cx.backend, latest);
    if status.is_installing() || (is_news && !is_put_off()) {
        panel(ui, cx, &status, latest, true);
        ui.add_space(14.0);
    }
}

fn panel(ui: &mut Ui, cx: &Cx<'_>, status: &Status, latest: &Version, is_on_home: bool) {
    let theme = Theme::of(ui.ctx());
    let name = latest.name();
    let how = updates::can_install();
    let title = match status.stage {
        Stage::Idle => format!("Sabiko {name} is available"),
        Stage::Ready if status.command.is_empty() => format!("Sabiko {name} is installed"),
        Stage::Ready => format!("Sabiko {name} is ready to install"),
        Stage::Failed => "Sabiko couldn't be updated".to_owned(),
        _ => format!("Updating to Sabiko {name}"),
    };
    let text = match (status.stage, &how) {
        (Stage::Idle, Err(why)) => why.clone(),
        (Stage::Idle, Ok(_)) if status.change_count > 0 => {
            format!(
                "{} since your version",
                count(status.change_count, "change")
            )
        }
        (Stage::Idle, Ok(how)) => (*how).to_owned(),
        _ => status.message.clone(),
    };
    Frame::new()
        .fill(theme.surface)
        .corner_radius(10.0)
        .inner_margin(Margin::symmetric(20, 16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.set_width(ui.available_width() - 260.0);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.label(RichText::new(title).font(theme::medium(15.0)));
                    muted(ui, text);
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    main_button(ui, cx, status, how.is_ok());
                    if is_on_home
                        && !status.is_installing()
                        && button(ui, Look::Word, None, "Later").clicked()
                    {
                        updates::put_off(cx.backend, latest);
                    }
                });
            });
            if status.is_installing() {
                working(ui, status);
            }
            if !status.command.is_empty() {
                command(ui, &status.command);
            }
            match status.stage {
                Stage::Idle => changes(ui, status),
                Stage::Failed if !status.log.is_empty() => {
                    ui.collapsing("What the programs printed", |ui| output(ui, &status.log));
                }
                _ => {}
            }
        });
}

fn main_button(ui: &mut Ui, cx: &Cx<'_>, status: &Status, can_install: bool) {
    let (symbol, label) = match status.stage {
        Stage::Idle => (Icon::Download, "Update"),
        Stage::Failed => (Icon::RotateCcw, "Try again"),
        Stage::Ready => (Icon::RefreshCw, "Restart Sabiko"),
        _ => {
            let color = Theme::of(ui.ctx()).accent;
            ui.add(egui::Spinner::new().size(18.0).color(color));
            return;
        }
    };
    let is_ready = status.stage == Stage::Ready;
    if !(is_ready || can_install) || !button(ui, Look::Filled, Some(symbol), label).clicked() {
        return;
    }
    if is_ready {
        cx.backend.restart();
    } else {
        cx.backend.attempt(updates::install);
    }
}

fn working(ui: &mut Ui, status: &Status) {
    ui.add_space(10.0);
    let size = vec2(ui.available_width(), 4.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    progress_line(ui.painter(), rect, status.progress.unwrap_or_default());
    if let Some(last) = status.log.last() {
        let color = Theme::of(ui.ctx()).faint;
        let last = RichText::new(last).monospace().size(11.5).color(color);
        ui.add(egui::Label::new(last).truncate());
    }
}

/// To run in a terminal, with a button to copy it.
fn command(ui: &mut Ui, command: &str) {
    ui.add_space(8.0);
    line(ui, |ui| {
        if icon_button(ui, Icon::Copy, "Copy").clicked() {
            ui.ctx().copy_text(command.to_owned());
        }
        let command = RichText::new(command).monospace().size(12.5);
        ui.add(egui::Label::new(command).truncate());
    });
}

fn changes(ui: &mut Ui, status: &Status) {
    if status.changes.is_empty() && status.note.is_empty() {
        return;
    }
    ui.add_space(6.0);
    ui.collapsing("What's new in it", |ui| {
        if !status.note.is_empty() {
            muted(ui, &status.note);
        }
        ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
            for change in &status.changes {
                ui.label(change);
            }
        });
        let left = status.change_count.saturating_sub(status.changes.len());
        if left > 0 {
            muted(ui, format!("and {left} more"));
        }
    });
}

fn output(ui: &mut Ui, log: &[String]) {
    ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
        for line in log {
            ui.label(RichText::new(line).monospace().size(11.5));
        }
    });
}

/// What the settings say of this version, and of newer ones.
pub fn about(ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    use super::pages::settings::{looking, setting};
    let status = cx.backend.updates.status();
    let here = Version::here();
    let build = match here.commit.as_str() {
        "" => "Not built as a package.".to_owned(),
        commit => format!("Built from {}.", updates::short(commit)),
    };
    setting(ui, &format!("Sabiko {}", here.name()), &build, |ui| {
        if button(ui, Look::Word, Some(Icon::Sparkles), "What's new").clicked() {
            cx.actions.push(Action::ShowNews);
        }
    });
    let show_beta = |ui: &mut Ui| {
        super::widgets::switch(ui, &mut settings.updates.beta);
    };
    let help = "Each new version first, as soon as it's made. They can have rough edges.";
    setting(ui, "Beta versions", help, show_beta);
    let checked = match status.checked_at {
        0 => "Looked for after Sabiko starts, then every 6 hours.".to_owned(),
        at => format!("Last looked for {}, then every 6 hours.", ago(at)),
    };
    let found = match (&status.latest, status.is_available) {
        _ if status.is_checking => "Looking for updates",
        (Some(_), true) => "There's a newer version",
        (Some(_), false) => "Sabiko is up to date",
        (None, _) if status.error.is_some() => "Updates couldn't be looked for",
        (None, _) => "Updates",
    };
    setting(ui, found, &checked, |ui| {
        let label = "Check for updates";
        let show = |ui: &mut Ui| button(ui, Look::Word, Some(Icon::RefreshCw), label).clicked();
        if ui.add_enabled_ui(!status.is_checking, show).inner {
            cx.backend.run(|b| updates::check(b));
        }
    });
    if !looking::shows(ui, "newer version") {
        return;
    }
    if let Some((what, hint)) = &status.error {
        let theme = Theme::of(ui.ctx());
        ui.horizontal(|ui| {
            ui.label(icon(Icon::TriangleAlert, 15.0).color(theme.accent));
            ui.label(what);
        });
        muted(ui, hint);
    } else if !status.note.is_empty() {
        muted(ui, &status.note);
    }
    if let Some(latest) = &status.latest {
        ui.add_space(10.0);
        if status.is_available || status.stage != Stage::Idle {
            panel(ui, cx, &status, latest, false);
        }
        if !latest.page.is_empty() {
            ui.hyperlink_to("The newest version on GitHub", &latest.page);
        }
    }
}
