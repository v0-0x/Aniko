//! A newer Sabiko: what's new in it, and installing it.

use egui::{RichText, Ui, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{
    Below, Button, Look, Note, Size, command_line, paragraph, progress_line, scrolled_at,
};
use crate::updates::{self, Stage, Status, Version};
use crate::util::format::count;

/// A version's name, and that it's a beta.
pub fn name_of(version: &Version) -> String {
    let name = version.name();
    if version.is_beta && !name.is_empty() {
        format!("{name} (beta)")
    } else {
        name.to_owned()
    }
}

/// What there's to say on Home, if anything is.
pub fn banner(ui: &mut Ui, cx: &mut Cx<'_>) {
    let status = cx.backend.updates.status();
    let Some(latest) = &status.latest else { return };
    let is_news = status.is_available || status.stage != Stage::Idle;
    let is_put_off = || updates::is_put_off(cx.backend, latest);
    if status.is_installing() || (is_news && !is_put_off()) {
        ui.add_space(24.0);
        panel(ui, cx, &status, latest, true);
    }
}

/// The same in the settings, where it's never put off, below what's there.
pub fn offer(ui: &mut Ui, cx: &Cx<'_>, status: &Status) {
    let is_news = status.is_available || status.stage != Stage::Idle;
    if let Some(latest) = status.latest.as_ref().filter(|_| is_news) {
        ui.add_space(32.0);
        panel(ui, cx, status, latest, false);
    }
}

fn panel(ui: &mut Ui, cx: &Cx<'_>, status: &Status, latest: &Version, is_on_home: bool) {
    let theme = Theme::of(ui.ctx());
    let name = name_of(latest);
    let how = updates::can_install();
    let has_command = !status.command.is_empty();
    let (symbol, color, title) = match status.stage {
        Stage::Idle => (
            Some(Icon::CircleArrowUp),
            theme.text,
            format!("Aniko {name} is available"),
        ),
        Stage::Ready if has_command => (
            Some(Icon::Download),
            theme.text,
            format!("Aniko {name} is ready to install"),
        ),
        Stage::Ready => (
            Some(Icon::Check),
            theme.good(),
            format!("Aniko {name} is installed"),
        ),
        Stage::Failed => (
            Some(Icon::TriangleAlert),
            theme.bad(),
            "Aniko couldn't be updated".to_owned(),
        ),
        _ => (None, theme.text, format!("Updating to Aniko {name}")),
    };
    let text = if status.stage == Stage::Idle {
        let change_count = (status.change_count > 0).then(|| {
            let changes = count(status.change_count, "change");
            format!("{changes} since your version")
        });
        let lines = [change_count, how.as_ref().err().cloned()];
        lines.into_iter().flatten().collect::<Vec<_>>().join("\n")
    } else {
        status.message.clone()
    };

    let id = ui.scope_id().with("shows-changes");
    let mut is_open: bool = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    let has_news = !status.changes.is_empty() || !status.note.is_empty();
    let mut news = |ui: &mut Ui| changes(ui, status);
    let mut work = |ui: &mut Ui| working(ui, status);
    let mut by_hand = |ui: &mut Ui| by_hand(ui, cx, status);
    let below: Option<Below<'_>> = match status.stage {
        Stage::Idle if is_open && has_news => Some(&mut news),
        Stage::Idle => None,
        Stage::Ready | Stage::Failed if has_command => Some(&mut by_hand),
        Stage::Failed if !status.log.is_empty() => Some(&mut by_hand),
        Stage::Ready | Stage::Failed => None,
        _ => Some(&mut work),
    };
    let buttons = |ui: &mut Ui| {
        if status.is_installing() {
            return;
        }
        let small = |label| Button::new(label).size(Size::Small);
        if is_on_home && small("Later").look(Look::Quiet).show(ui).clicked() {
            updates::put_off(cx.backend, latest);
        }
        match status.stage {
            Stage::Ready if !has_command => restart_button(ui, cx),
            Stage::Idle | Stage::Failed if how.is_ok() => {
                let (symbol, label) = match status.stage {
                    Stage::Idle => (Icon::Download, "Update"),
                    _ => (Icon::RotateCcw, "Retry"),
                };
                let install = small(label).look(Look::Filled).with(symbol);
                if install.show(ui).clicked() {
                    cx.backend.attempt(updates::install);
                }
            }
            _ => {}
        }
        if status.stage == Stage::Idle && has_news {
            let arrow = if is_open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            };
            if small("What's new").then(arrow).show(ui).clicked() {
                is_open = !is_open;
                ui.data_mut(|d| d.insert_temp(id, is_open));
            }
        }
    };
    let note = Note::new(symbol, color, &title).text(&text);
    note.show(ui, buttons, below);
}

fn restart_button(ui: &mut Ui, cx: &Cx<'_>) {
    let restart = Button::new("Restart Aniko").look(Look::Filled);
    let restart = restart.size(Size::Small).with(Icon::RefreshCw);
    if restart.show(ui).clicked() {
        cx.backend.restart();
    }
}

fn working(ui: &mut Ui, status: &Status) {
    let size = vec2(ui.available_width(), 4.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    progress_line(ui.painter(), rect, status.progress.unwrap_or_default());
    if let Some(last) = status.log.last() {
        ui.add_space(8.0);
        let color = Theme::of(ui.ctx()).faint;
        paragraph(ui, last, theme::mono(12.0), color, 18.0, 1);
    }
}

/// What the user has to do, and what the programs that couldn't printed.
fn by_hand(ui: &mut Ui, cx: &Cx<'_>, status: &Status) {
    ui.spacing_mut().item_spacing.y = 12.0;
    if !status.command.is_empty() {
        command_line(ui, &status.command);
    }
    if status.stage == Stage::Ready {
        restart_button(ui, cx);
    } else if !status.log.is_empty() {
        let theme = Theme::of(ui.ctx());
        let title = RichText::new("Output").size(12.0).color(theme.faint);
        ui.collapsing(title, |ui| {
            scrolled_at(224.0).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                for line in &status.log {
                    let line = RichText::new(line).font(theme::mono(12.0));
                    ui.label(line.color(theme.ink(0.8)));
                }
            });
        });
    }
}

fn changes(ui: &mut Ui, status: &Status) {
    const LINE: f32 = 20.0;
    let theme = Theme::of(ui.ctx());
    let font = theme::sans(14.0);
    if !status.note.is_empty() {
        let note = &status.note;
        paragraph(ui, note, font.clone(), theme.muted, LINE, usize::MAX);
        ui.add_space(8.0);
    }
    for (index, change) in status.changes.iter().enumerate() {
        if index > 0 {
            ui.add_space(6.0);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            paragraph(ui, "•", font.clone(), theme.faint, LINE, 1);
            paragraph(ui, change, font.clone(), theme.text, LINE, usize::MAX);
        });
    }
    let left = status.change_count.saturating_sub(status.changes.len());
    if left > 0 {
        ui.add_space(8.0);
        let more = format!("and {}", count(left, "more change"));
        paragraph(ui, &more, theme::sans(12.0), theme.faint, 16.0, 1);
    }
}
