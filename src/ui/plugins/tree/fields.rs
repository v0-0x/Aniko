//! What a plugin asks the user to type, choose or turn on.

use egui::{Align, ComboBox, Id, Label, Layout, Response, RichText, Sense, Ui, UiBuilder, Vec2};
use serde_json::{Value, json};

use super::{Tree, width};
use crate::extensions::plugins::{Choice, Event, Field, FieldKind, Style, is_true, plain};
use crate::ui::theme;
use crate::ui::widgets::{check_box, choices, switch, text_area, text_field};

/// How long after the last key a text is told to the plugin, in seconds.
const PAUSE: f64 = 0.25;
/// How wide fields are next to other things.
const FIELD_WIDTH: f32 = 180.0;

impl Tree<'_> {
    pub(super) fn field(&mut self, ui: &mut Ui, field: &Field, style: &Style, id: Id) {
        let mut draft = ui
            .data(|d| d.get_temp(id))
            .filter(|draft: &Draft| draft.theirs == field.value)
            .unwrap_or_else(|| Draft::new(field));
        let is_in_row = ui.layout().is_horizontal();
        let width = width(ui, style).unwrap_or(if is_in_row {
            FIELD_WIDTH.min(ui.available_width())
        } else {
            ui.available_width()
        });
        let builder = UiBuilder::new().scope_id(id.with("field"));
        let builder = builder.layout(Layout::top_down(Align::Min));
        let is_free = !field.is_disabled;
        ui.scope_builder(builder, |ui| {
            ui.add_enabled_ui(is_free, |ui| {
                self.draw_field(ui, field, &mut draft, width);
            });
        });
        ui.data_mut(|d| d.insert_temp(id, draft));
    }

    fn draw_field(&self, ui: &mut Ui, field: &Field, draft: &mut Draft, width: f32) {
        ui.spacing_mut().item_spacing.y = 4.0;
        let is_line = matches!(field.kind, FieldKind::Checkbox | FieldKind::Switch);
        if !field.label.is_empty() && !is_line {
            let label = RichText::new(&field.label).font(theme::medium(13.0));
            ui.label(label);
        }
        match &field.kind {
            FieldKind::Line => {
                let line = text_field(ui, &mut draft.text, &field.placeholder, width);
                self.typed(ui, field, draft, &line);
                if line.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    self.tell(&field.enter, json!({ "value": draft.text }));
                }
            }
            FieldKind::Lines => {
                let lines = text_area(ui, &mut draft.text, &field.placeholder, width);
                self.typed(ui, field, draft, &lines);
            }
            FieldKind::Select(options) => {
                let chosen = options.iter().find(|option| is_same(option, &draft.value));
                let name = chosen.map_or(&*field.placeholder, |option| &option.label);
                let mut picked = None;
                ComboBox::from_id_salt("select")
                    .selected_text(name)
                    .width(width.min(320.0))
                    .show_ui(ui, |ui| {
                        for option in options {
                            let is_chosen = is_same(option, &draft.value);
                            if ui.selectable_label(is_chosen, &option.label).clicked() {
                                picked = Some(option.value.clone());
                            }
                        }
                    });
                if let Some(picked) = picked {
                    self.choose(field, draft, picked);
                }
            }
            FieldKind::Radio(options) => {
                let mut chosen = draft.value.clone();
                let options: Vec<_> = options
                    .iter()
                    .map(|option| (option.value.clone(), &*option.label))
                    .collect();
                if choices(ui, &mut chosen, &options) {
                    self.choose(field, draft, chosen);
                }
            }
            FieldKind::Checkbox | FieldKind::Switch => {
                let is_on = is_true(&draft.value);
                let flips = ui.horizontal(|ui| {
                    let mut flips = false;
                    if field.kind == FieldKind::Checkbox {
                        let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                        flips = check_box(ui, rect, is_on, &field.label);
                    } else {
                        flips |= switch(ui, &mut is_on.clone()).changed();
                    }
                    ui.add_space(4.0);
                    let label = Label::new(&field.label).sense(Sense::click());
                    flips | ui.add(label).clicked()
                });
                if flips.inner {
                    self.choose(field, draft, (!is_on).into());
                }
            }
        }
    }

    /// Tells what was typed once there's a pause, or it's left.
    fn typed(&self, ui: &Ui, field: &Field, draft: &mut Draft, response: &Response) {
        let now = ui.input(|i| i.time);
        if response.changed() {
            draft.changed_at = Some(now);
        }
        let Some(changed_at) = draft.changed_at else {
            return;
        };
        if now - changed_at >= PAUSE || response.lost_focus() {
            draft.changed_at = None;
            self.tell_field(field, draft.text.clone().into());
        } else {
            let left = std::time::Duration::from_secs_f64(PAUSE);
            ui.ctx().request_repaint_after(left);
        }
    }

    fn choose(&self, field: &Field, draft: &mut Draft, value: Value) {
        draft.value = value.clone();
        self.tell_field(field, value);
    }

    fn tell_field(&self, field: &Field, value: Value) {
        self.plugin.send(&Event::Field {
            field: field.id.clone(),
            value,
            handler: field.change.clone(),
        });
    }
}

/// What's in a field, which the plugin doesn't know of yet.
#[derive(Clone)]
struct Draft {
    text: String,
    value: Value,
    /// The plugin's value when this was made: another one replaces it.
    theirs: Value,
    /// When something was typed that the plugin wasn't told.
    changed_at: Option<f64>,
}

impl Draft {
    fn new(field: &Field) -> Self {
        Self {
            text: plain(&field.value),
            value: field.value.clone(),
            theirs: field.value.clone(),
            changed_at: None,
        }
    }
}

/// Plugins mix up numbers and texts.
fn is_same(option: &Choice, value: &Value) -> bool {
    plain(&option.value) == plain(value)
}
