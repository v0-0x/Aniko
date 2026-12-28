//! What's asked and shown about extensions, over the page.

use std::collections::BTreeMap;
use std::sync::Arc;

use chrono::{Local, TimeZone};
use egui::text::LayoutJob;
use egui::{Context, Key, TextFormat, Ui};
use lucide_icons::Icon;

use super::{ExtensionsPage, permission};
use crate::backend::NoticeKind;
use crate::extensions::{ConfigField, Extension, LogLine};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, dialog, dialog_buttons, dialog_note, dialog_question, dialog_scrolled,
    dropdown_of, icon_field, labeled, scrolled_at, switch, text_field, words,
};

/// How wide what's in most of them is, and in the one with a log.
const WIDTH: f32 = 510.0;
const LOG_WIDTH: f32 = 770.0;

pub enum Dialog {
    Address(String),
    Permissions(Arc<Extension>),
    Settings(Arc<Extension>, BTreeMap<String, String>),
    Log(Vec<LogLine>),
    Remove(Arc<Extension>),
}

impl ExtensionsPage {
    pub fn show_dialog(&mut self, ui: &Context, cx: &Cx<'_>) {
        let Some(mut open) = self.dialog.take() else {
            return;
        };
        let is_left = match &mut open {
            Dialog::Address(address) => self.ask_address(ui, cx, address),
            Dialog::Permissions(extension) => self.ask_permission(ui, cx, extension),
            Dialog::Settings(extension, values) => self.ask_settings(ui, cx, extension, values),
            Dialog::Log(lines) => show_log(ui, lines),
            Dialog::Remove(extension) => self.ask_removal(ui, cx, extension),
        };
        if !is_left {
            self.dialog = Some(open);
        }
    }

    fn ask_address(&mut self, ui: &Context, cx: &Cx<'_>, address: &mut String) -> bool {
        const HINT: &str = "https://raw.githubusercontent.com/…/manifest.json";
        let mut is_done = false;
        let shown = dialog(ui, "install extension", "Install from URL", WIDTH, |ui| {
            dialog_note(ui, "Paste an extension's manifest URL.");
            let field = icon_field(ui, Icon::Link2, address, HINT, f32::INFINITY);
            let is_entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if !field.has_focus() && !is_entered {
                field.request_focus();
            }
            dialog_buttons(ui, |ui| {
                let can = !address.trim().is_empty();
                let install = |ui: &mut Ui| button(ui, Look::Filled, None, "Install").clicked();
                is_done = ui.add_enabled_ui(can, install).inner || (is_entered && can);
            });
        });
        if is_done {
            self.install(cx, address.trim().to_owned());
        }
        is_done || shown.should_close()
    }

    fn ask_permission(&mut self, ui: &Context, cx: &Cx<'_>, extension: &Arc<Extension>) -> bool {
        let manifest = &extension.manifest;
        let is_allowed = extension.is_on && self.allowed.1.contains(&manifest.id);
        let (title, note) = if is_allowed {
            (
                format!("Permissions of {}", manifest.name),
                "What this plugin asked for when you enabled it.",
            )
        } else {
            (
                format!("Allow {}?", manifest.name),
                "Check what this plugin asks for before enabling it.",
            )
        };
        let mut is_done = false;
        let shown = dialog(ui, "plugin permissions", &title, WIDTH, |ui| {
            dialog_note(ui, note);
            let permissions = manifest.permissions();
            permission::show(ui, &permissions);
            if is_allowed {
                return;
            }
            dialog_buttons(ui, |ui| {
                let symbol = Some(Icon::ShieldCheck);
                if button(ui, Look::Filled, symbol, "Grant & enable").clicked() {
                    let (id, name) = (manifest.id.clone(), manifest.name.clone());
                    self.act(cx, move |b| {
                        b.extensions.grant(&id, &permissions)?;
                        b.notify(NoticeKind::Success, format!("{name} enabled"));
                        Ok(())
                    });
                    is_done = true;
                }
                is_done |= button(ui, Look::Quiet, None, "Cancel").clicked();
            });
        });
        is_done || shown.should_close()
    }

    fn ask_settings(
        &mut self,
        ui: &Context,
        cx: &Cx<'_>,
        extension: &Arc<Extension>,
        values: &mut BTreeMap<String, String>,
    ) -> bool {
        const FIELDS: f32 = 16.0;
        let title = format!("Configure {}", extension.manifest.name);
        let mut is_done = false;
        let shown = dialog(ui, "extension settings", &title, WIDTH, |ui| {
            dialog_scrolled(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                let config = extension.manifest.user_config.iter();
                for (index, field) in config.flat_map(|c| &c.fields).enumerate() {
                    if index > 0 {
                        ui.add_space(FIELDS);
                    }
                    let value = values.entry(field.name.clone()).or_default();
                    config_field(ui, field, value);
                }
            });
            dialog_buttons(ui, |ui| {
                is_done = button(ui, Look::Filled, None, "Save").clicked();
            });
        });
        if is_done {
            let id = extension.manifest.id.clone();
            let values = values.clone();
            self.act(cx, move |b| {
                b.extensions.configure(&id, values)?;
                b.notify(NoticeKind::Success, "Saved".to_owned());
                Ok(())
            });
        }
        is_done || shown.should_close()
    }

    fn ask_removal(&mut self, ui: &Context, cx: &Cx<'_>, extension: &Arc<Extension>) -> bool {
        const WIDTH: f32 = 370.0;
        let title = format!("Uninstall {}?", extension.manifest.name);
        let mut is_done = false;
        let shown = dialog(ui, "remove extension", &title, WIDTH, |ui| {
            dialog_question(ui, "Its settings and what it kept go too.");
            dialog_buttons(ui, |ui| {
                if button(ui, Look::Danger, None, "Uninstall").clicked() {
                    let id = extension.manifest.id.clone();
                    self.act(cx, move |b| {
                        b.extensions.uninstall(&id)?;
                        b.notify(NoticeKind::Success, "Uninstalled".to_owned());
                        Ok(())
                    });
                    is_done = true;
                }
                is_done |= button(ui, Look::Word, None, "Cancel").clicked();
            });
        });
        is_done || shown.should_close()
    }
}

fn config_field(ui: &mut Ui, field: &ConfigField, value: &mut String) {
    let names = [&field.label, &field.name];
    let label = names.into_iter().find(|name| !name.is_empty());
    let label = label.map_or("", String::as_str);
    labeled(ui, label, &field.description, |ui| {
        match field.kind.as_str() {
            "switch" => {
                let mut is_on = value == "true";
                if switch(ui, &mut is_on).changed() {
                    *value = is_on.to_string();
                }
            }
            "select" => {
                let options = field.options.iter();
                let options: Vec<_> = options.map(|o| (o.value.clone(), &o.label)).collect();
                let width = ui.available_width();
                dropdown_of(ui, &field.name, width, value, &options);
            }
            _ => {
                text_field(ui, value, &field.default, f32::INFINITY);
            }
        }
    });
}

fn show_log(ui: &Context, lines: &[LogLine]) -> bool {
    const EDGE: f32 = 12.0;
    const ROW: f32 = 19.5;
    let shown = dialog(ui, "extension log", "Extension logs", LOG_WIDTH, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let theme = Theme::of(ui.ctx());
        if lines.is_empty() {
            ui.add_space(32.0);
            ui.vertical_centered(|ui| {
                words(ui, "No output yet.", theme::sans(14.0), theme.faint, 20.0);
            });
            ui.add_space(32.0);
            return;
        }
        let sides = ui.max_rect().x_range();
        ui.painter().hline(sides, ui.cursor().top(), theme.line());
        let height = ui.content_rect().height() * 0.6;
        let area = scrolled_at(height).stick_to_bottom(true);
        area.show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.add_space(EDGE);
            for line in lines {
                log_line(ui, line, ROW);
            }
            ui.add_space(EDGE);
        });
        ui.painter().hline(sides, ui.cursor().top(), theme.line());
    });
    shown.should_close()
}

fn log_line(ui: &mut Ui, line: &LogLine, height: f32) {
    let theme = Theme::of(ui.ctx());
    let color = match line.level.as_str() {
        "error" => theme.bad(),
        "warn" => theme.warning(),
        _ => theme.text.gamma_multiply(0.8),
    };
    let format = |color| TextFormat {
        line_height: Some(height),
        ..TextFormat::simple(theme::mono(12.0), color)
    };
    let at = Local.timestamp_opt(line.at, 0).single();
    let at = at.map_or(String::new(), |at| at.format("%H:%M:%S ").to_string());
    let mut job = LayoutJob::default();
    job.append(&at, 0.0, format(theme.faint));
    job.append(&line.text, 0.0, format(color));
    ui.add(egui::Label::new(job).wrap().selectable(true));
}
