//! What a plugin asks the user to type, choose or turn on.

use egui::{
    Align, Color32, CursorIcon, Id, Layout, Margin, Rect, Response, Sense, Stroke, StrokeKind,
    TextEdit, Ui, UiBuilder, Vec2, WidgetInfo, vec2,
};
use serde_json::{Value, json};

use super::{Tree, width};
use crate::extensions::plugins::{Event, Field, FieldKind, Style, is_true, plain};
use crate::ui::theme::{self, Theme, rgb};
use crate::ui::widgets::{
    check_box, dropdown_of, low_row, switch, text_field, with_text_menu, words,
};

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
                self.draw_field(ui, field, &mut draft, (width, is_in_row));
            });
        });
        ui.data_mut(|d| d.insert_temp(id, draft));
    }

    fn draw_field(
        &self,
        ui: &mut Ui,
        field: &Field,
        draft: &mut Draft,
        (width, is_in_row): (f32, bool),
    ) {
        ui.spacing_mut().item_spacing.y = 6.0;
        let is_line = matches!(field.kind, FieldKind::Checkbox | FieldKind::Switch);
        if !field.label.is_empty() && !is_line {
            show_label(ui, &field.label);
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
                let lines = text_box(ui, &mut draft.text, &field.placeholder, width);
                self.typed(ui, field, draft, &lines);
            }
            FieldKind::Select(options) => {
                let named = options.iter().map(|o| (plain(&o.value), &*o.label));
                let mut named: Vec<_> = named.collect();
                let mut chosen = plain(&draft.value);
                if chosen.is_empty() && !field.placeholder.is_empty() {
                    named.insert(0, (String::new(), &field.placeholder));
                }
                if dropdown_of(ui, "select", width, &mut chosen, &named)
                    && let Some(picked) = options.iter().find(|o| plain(&o.value) == chosen)
                {
                    self.choose(field, draft, picked.value.clone());
                }
            }
            FieldKind::Radio(options) => {
                for option in options {
                    let is_on = plain(&option.value) == plain(&draft.value);
                    if radio(ui, is_on, &option.label) && !is_on {
                        self.choose(field, draft, option.value.clone());
                    }
                }
            }
            FieldKind::Checkbox => {
                let is_on = is_true(&draft.value);
                let flips = low_row(ui, 20.0, |ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    let is_clicked = check_box(ui, rect, is_on, &field.label);
                    is_clicked | show_label(ui, &field.label).clicked()
                });
                if flips {
                    self.choose(field, draft, (!is_on).into());
                }
            }
            FieldKind::Switch => {
                let is_on = is_true(&draft.value);
                let flips = low_row(ui, 20.0, |ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    if field.is_before {
                        let is_flipped = switch(ui, &mut is_on.clone()).changed();
                        return is_flipped | show_label(ui, &field.label).clicked();
                    }
                    let is_clicked = show_label(ui, &field.label).clicked();
                    let flip = |ui: &mut Ui| switch(ui, &mut is_on.clone()).changed();
                    let is_flipped = if is_in_row {
                        flip(ui)
                    } else {
                        ui.with_layout(Layout::right_to_left(Align::Center), flip)
                            .inner
                    };
                    is_clicked | is_flipped
                });
                if flips {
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

fn show_label(ui: &mut Ui, text: &str) -> Response {
    let color = Theme::of(ui.ctx()).text.gamma_multiply(0.9);
    let label = words(ui, text, theme::medium(14.0), color, 20.0);
    let label = label.interact(Sense::click());
    label.on_hover_cursor(CursorIcon::PointingHand)
}

/// Lines to write in, with a box around them.
fn text_box(ui: &mut Ui, text: &mut String, hint: &str, width: f32) -> Response {
    let theme = Theme::of(ui.ctx());
    let field = TextEdit::multiline(text)
        .hint_text(hint)
        .desired_rows(3)
        .min_size(vec2(0.0, 80.0))
        .desired_width(width)
        .frame(egui::Frame::NONE.inner_margin(Margin::symmetric(13, 10)));
    let response = with_text_menu(ui, field);
    let color = if response.has_focus() {
        theme.text
    } else if response.hovered() {
        theme.strong
    } else {
        theme.thin
    };
    let line = Stroke::new(1.0, color);
    ui.painter()
        .rect_stroke(response.rect, theme::RADIUS, line, StrokeKind::Inside);
    response
}

/// One of some of which one is chosen. Says whether it was clicked.
fn radio(ui: &mut Ui, is_on: bool, label: &str) -> bool {
    const SIZE: f32 = 13.0;
    let theme = Theme::of(ui.ctx());
    let shown = low_row(ui, 20.0, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(SIZE), Sense::hover());
        let word = words(ui, label, theme::sans(14.0), theme.text, 20.0);
        let whole: Rect = rect.union(word.rect);
        let response = ui.interact(whole, word.id.with("radio"), Sense::click());
        response.widget_info(|| {
            WidgetInfo::selected(egui::Role::RadioButton, ui.is_enabled(), is_on, label)
        });
        let (ground, line) = if theme.is_light {
            (Color32::WHITE, rgb(0x76_76_76))
        } else {
            (rgb(0x3b_3b_3b), rgb(0x85_85_85))
        };
        let line = if is_on { theme.accent } else { line };
        let painter = ui.painter();
        let center = rect.center();
        painter.circle_filled(center, SIZE / 2.0, ground);
        painter.circle_stroke(center, SIZE / 2.0 - 0.5, Stroke::new(1.0, line));
        if is_on {
            painter.circle_filled(center, 4.0, theme.accent);
        }
        response
    });
    shown.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
