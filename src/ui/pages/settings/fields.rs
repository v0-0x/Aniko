//! What's typed or slid in the settings. A text counts only once it's all
//! typed: with a part of a password, a program would be asked in vain.

use std::ops::RangeInclusive;
use std::path::PathBuf;

use egui::{
    Color32, CursorIcon, Rect, Role, Sense, Stroke, StrokeKind, TextEdit, Ui, WidgetInfo, pos2,
    vec2,
};
use lucide_icons::Icon;

use crate::ui::cx::Cx;
use crate::ui::folder_choice::browse;
use crate::ui::theme::{self, Theme, rgb};
use crate::ui::widgets::{
    focus_line, paint_icon, secret_field, symbol_field, text_field, with_text_menu,
};

/// How folders are told from other things that are typed.
const FOLDER: Color32 = rgb(0xfcd34d);

/// A line to type a text on.
#[derive(Clone, Copy)]
pub struct Typed<'a> {
    hint: &'a str,
    width: f32,
    symbol: Option<(Icon, Option<Color32>)>,
}

impl<'a> Typed<'a> {
    pub fn new(hint: &'a str) -> Self {
        Self {
            hint,
            width: f32::INFINITY,
            symbol: None,
        }
    }

    pub fn width(self, width: f32) -> Self {
        Self { width, ..self }
    }

    pub fn with(self, symbol: Icon) -> Self {
        let symbol = Some((symbol, None));
        Self { symbol, ..self }
    }

    fn for_folders(self) -> Self {
        let symbol = Some((Icon::Folder, Some(FOLDER)));
        Self { symbol, ..self }
    }

    /// Says whether something else is typed now.
    pub fn show(self, ui: &mut Ui, value: &mut String) -> bool {
        let width = self.width.min(ui.available_width());
        let (is_changed, _) = typed(ui, value, |ui, text| match self.symbol {
            Some((symbol, color)) => symbol_field(ui, symbol, color, text, self.hint, width),
            None => text_field(ui, text, self.hint, width),
        });
        is_changed
    }

    /// The same for a password, which an eye at its end shows.
    pub fn secret(self, ui: &mut Ui, value: &mut String) -> bool {
        const EYE: f32 = 36.0;
        let theme = Theme::of(ui.ctx());
        let id = ui.scope_id().with("is shown");
        let is_shown = ui.data(|d| d.get_temp(id)).unwrap_or(false);
        let width = self.width.min(ui.available_width());
        let (is_changed, field) = typed(ui, value, |ui, text| {
            if is_shown {
                text_field(ui, text, self.hint, width)
            } else {
                secret_field(ui, text, self.hint, width)
            }
        });
        let space = field.with_min_x(field.right() - EYE);
        let eye = ui.interact(space, id, Sense::click());
        let label = if is_shown { "Hide it" } else { "Show it" };
        eye.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let color = if eye.hovered() {
            theme.text
        } else {
            theme.faint
        };
        let symbol = if is_shown { Icon::EyeOff } else { Icon::Eye };
        let painter = ui.painter();
        painter.rect_filled(space.shrink2(vec2(6.0, 4.0)), 0.0, theme.background);
        let at = pos2(space.right() - 20.0, space.center().y);
        paint_icon(painter, at, symbol, 16.0, color);
        if eye.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            ui.data_mut(|d| d.insert_temp(id, !is_shown));
        }
        is_changed
    }
}

/// Keeps what's typed until its field is left. Says whether it's something
/// else then, and where the field is.
fn typed(
    ui: &mut Ui,
    value: &mut String,
    add: impl FnOnce(&mut Ui, &mut String) -> egui::Response,
) -> (bool, Rect) {
    let id = ui.scope_id().with("typed");
    let kept = ui.data(|d| d.get_temp::<String>(id));
    let mut text = kept.unwrap_or_else(|| value.clone());
    let field = add(ui, &mut text);
    if field.has_focus() {
        ui.data_mut(|d| d.insert_temp(id, text));
        return (false, field.rect);
    }
    ui.data_mut(|d| d.remove::<String>(id));
    let is_changed = field.lost_focus() && text != *value;
    if is_changed {
        *value = text;
    }
    (is_changed, field.rect)
}

/// Lines of text in a box, one for each thing.
pub fn lines(ui: &mut Ui, value: &mut Vec<String>) {
    let mut text = value.join("\n");
    let theme = Theme::of(ui.ctx());
    let (is_changed, _) = typed(ui, &mut text, |ui, text| {
        let field = TextEdit::multiline(text)
            .desired_rows(4)
            .desired_width(f32::INFINITY)
            .font(theme::sans(14.0))
            .min_size(vec2(0.0, 96.0))
            .frame(egui::Frame::NONE.inner_margin(egui::vec2(12.0, 8.0)));
        let field = with_text_menu(ui, field);
        let color = if field.has_focus() {
            theme.text
        } else if field.hovered() {
            theme.strong
        } else {
            theme.thin
        };
        let line = Stroke::new(1.0, color);
        ui.painter()
            .rect_stroke(field.rect, theme::RADIUS, line, StrokeKind::Inside);
        field
    });
    if is_changed {
        let lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        *value = lines.map(String::from).collect();
    }
}

/// A whole number, typed or moved by one.
pub fn number(ui: &mut Ui, value: &mut u32, range: RangeInclusive<u32>, width: f32) {
    let theme = Theme::of(ui.ctx());
    let mut text = value.to_string();
    let (is_changed, rect) = typed(ui, &mut text, |ui, text| text_field(ui, text, "", width));
    if is_changed && let Ok(typed) = text.trim().parse::<u32>() {
        *value = typed.clamp(*range.start(), *range.end());
    }
    let center = rect.right_center() - vec2(10.0, 0.0);
    for (symbol, y, label) in [
        (Icon::ChevronUp, -4.5, "More"),
        (Icon::ChevronDown, 4.5, "Less"),
    ] {
        let arrow = Rect::from_center_size(center + vec2(0.0, y), vec2(16.0, 9.0));
        let response = ui.interact(arrow, ui.scope_id().with(label), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        let color = if response.hovered() {
            theme.text
        } else {
            theme.faint
        };
        paint_icon(ui.painter(), arrow.center(), symbol, 10.0, color);
        if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            let next = match symbol {
                Icon::ChevronUp => value.saturating_add(1),
                _ => value.saturating_sub(1),
            };
            *value = next.clamp(*range.start(), *range.end());
        }
    }
}

/// A folder, typed or chosen in the system's own window. Says whether it's
/// another one now.
pub fn folder(ui: &mut Ui, cx: &Cx<'_>, dir: &mut PathBuf, hint: &str, width: f32) -> bool {
    const BUTTON: f32 = 40.0;
    let theme = Theme::of(ui.ctx());
    let width = width.min(ui.available_width());
    let mut is_changed = false;
    let size = vec2(width, BUTTON);
    let layout = egui::Layout::left_to_right(egui::Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        let mut text = dir.to_string_lossy().into_owned();
        let has_one = !text.is_empty();
        let field = Typed::new(hint).for_folders().width(width - BUTTON - 8.0);
        let left = ui.cursor().left();
        if field.show(ui, &mut text) {
            *dir = PathBuf::from(text.trim());
            is_changed = true;
        }
        if has_one {
            let at = pos2(left + width - BUTTON - 8.0 - 20.0, ui.max_rect().center().y);
            // A long path goes on below it.
            let space = Rect::from_center_size(at + vec2(4.0, 0.0), vec2(32.0, 24.0));
            let painter = ui.painter();
            painter.rect_filled(space, 0.0, theme.background);
            paint_icon(painter, at, Icon::Check, 16.0, theme.good());
        }
        if let Some(chosen) = browse(ui, cx) {
            *dir = chosen;
            is_changed = true;
        }
    });
    is_changed
}

/// A share on a line as wide as the page.
pub fn slider(ui: &mut Ui, value: &mut f64, range: RangeInclusive<f64>, step: f64) {
    const KNOB: f32 = 8.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
    let (from, to) = (*range.start(), *range.end());
    let way = rect.x_range().shrink(KNOB);
    let before = *value;
    let mut set = |wanted: f64| {
        let steps = ((wanted - from) / step).round();
        *value = (from + steps * step).clamp(from, to);
    };
    if let Some(at) = response.interact_pointer_pos() {
        let share = egui::remap_clamp(at.x, way.min..=way.max, 0.0..=1.0);
        set(from + f64::from(share) * (to - from));
    }
    if response.has_focus() {
        let pressed = |key| ui.input(|i| i.num_presses(key)) as f64;
        let steps = pressed(egui::Key::ArrowRight) - pressed(egui::Key::ArrowLeft);
        if steps != 0.0 {
            set(before + steps * step);
        }
    }
    let now = *value;
    response.widget_info(|| WidgetInfo::slider(true, now, ""));
    let share = ((now - from) / (to - from)) as f32;
    let knob = pos2(egui::lerp(way.min..=way.max, share), rect.center().y);
    let line = Rect::from_center_size(rect.center(), vec2(rect.width() - 2.0, 8.0));
    let painter = ui.painter();
    let edge = Stroke::new(1.0, theme.ink(0.5));
    painter.rect(line, 4.0, theme.ink(0.22), edge, StrokeKind::Inside);
    painter.rect_filled(line.with_max_x(knob.x), 4.0, theme.accent);
    let radius = if response.hovered() || response.dragged() {
        KNOB
    } else {
        KNOB - 0.5
    };
    painter.circle_filled(knob, radius, theme.accent);
    focus_line(painter, &response);
    response.on_hover_cursor(CursorIcon::PointingHand);
}
