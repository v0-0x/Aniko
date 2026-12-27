//! What can be clicked over a video.

use egui::{
    Align2, Color32, CornerRadius, CursorIcon, FontId, Painter, Pos2, Rect, Response, Role, Sense,
    Ui, Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Hint, focus_line, paint_fine_icon, paint_icon, paint_solid};

/// White, so strong of 1.
pub(super) fn white(strength: f32) -> Color32 {
    Color32::WHITE.gamma_multiply(strength)
}

/// The box around what's told or offered over a video, a little see-through.
pub(super) fn box_color(ui: &Ui) -> Color32 {
    Theme::of(ui.ctx()).panel.gamma_multiply(0.95)
}

/// A drawing over a video.
#[derive(Clone, Copy)]
pub(super) enum Sign {
    Line(Icon),
    /// Filled in.
    Solid(Icon),
    /// 10 seconds back or on: an arrow around the number.
    TenBack,
    TenOn,
}

impl Sign {
    pub fn paint(self, painter: &Painter, center: Pos2, size: f32, color: Color32) {
        let symbol = match self {
            Self::Line(symbol) => {
                // The font's lines are a little higher than its icons.
                let center = center + vec2(0.0, 0.5);
                return paint_icon(painter, center, symbol, size, color);
            }
            Self::Solid(symbol) => return paint_solid(painter, center, symbol, size, color),
            Self::TenBack => Icon::RotateCcw,
            Self::TenOn => Icon::RotateCw,
        };
        paint_fine_icon(painter, center, symbol, size, color);
        let font = theme::bold(8.5);
        painter.text(center, Align2::CENTER_CENTER, "10", font, color);
    }
}

/// One of the player's buttons: a drawing on nothing.
#[derive(Clone, Copy)]
pub(super) struct Control<'a> {
    sign: Sign,
    label: &'a str,
    is_small: bool,
    is_on: bool,
}

impl<'a> Control<'a> {
    pub fn new(sign: Sign, label: &'a str) -> Self {
        Self {
            sign,
            label,
            is_small: false,
            is_on: false,
        }
    }

    pub fn icon(symbol: Icon, label: &'a str) -> Self {
        Self::new(Sign::Line(symbol), label)
    }

    /// For the small player.
    pub fn small(self, is_small: bool) -> Self {
        Self { is_small, ..self }
    }

    /// What it opens is open, or what it turns on is on: a line under it.
    pub fn on(self, is_on: bool) -> Self {
        Self { is_on, ..self }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        let side = if self.is_small { 32.0 } else { 40.0 };
        let size = match (self.sign, self.is_small) {
            (Sign::Line(_), true) => 16.0,
            (Sign::Line(_), false) | (_, true) => 20.0,
            (_, false) => 24.0,
        };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(side), Sense::click());
        let hover = hover(ui, &response, self.label);
        let painter = ui.painter();
        painter.rect_filled(rect, 8.0, white(0.1 * hover));
        focus_line(painter, &response);
        let given = pressed(&response);
        let strength = match self.sign {
            Sign::Solid(_) => 1.0,
            _ => egui::lerp(0.85..=1.0, hover),
        };
        self.sign
            .paint(painter, rect.center(), size * given, white(strength));
        if self.is_on {
            let center = rect.center_bottom() - vec2(0.0, 5.0);
            let line = Rect::from_center_size(center, vec2(14.0, 2.0));
            painter.rect_filled(line, 1.0, Theme::of(ui.ctx()).accent_on_art());
        }
        response.hint(self.label)
    }
}

/// How far the pointer's effect on a button has come, 0 to 1.
fn hover(ui: &Ui, response: &Response, label: &str) -> f32 {
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    if response.hovered() {
        ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
    }
    ui.ctx().animate_bool(response.id, response.hovered())
}

/// What's pressed gives a little.
fn pressed(response: &Response) -> f32 {
    if response.is_pointer_button_down_on() {
        0.95
    } else {
        1.0
    }
}

/// A button with a ground of its own.
#[derive(Clone)]
pub(super) struct Plate<'a> {
    pub label: &'a str,
    pub sign: Option<Sign>,
    pub icon: f32,
    pub gap: f32,
    pub height: f32,
    pub padding: f32,
    /// If not as wide as its words need.
    pub width: Option<f32>,
    pub radius: u8,
    pub font: FontId,
    /// Of its ground and its words, at rest and under the pointer.
    pub ground: [Color32; 2],
    pub ink: [Color32; 2],
}

impl<'a> Plate<'a> {
    /// What's most likely wanted: black on white.
    pub fn white(label: &'a str) -> Self {
        Self {
            label,
            sign: None,
            icon: 14.0,
            gap: 8.0,
            height: 36.0,
            padding: 12.0,
            width: None,
            radius: 8,
            font: theme::semibold(13.0),
            ground: [Color32::WHITE, white(0.9)],
            ink: [Color32::BLACK; 2],
        }
    }

    /// The other thing to do: words on nothing.
    pub fn quiet(label: &'a str) -> Self {
        Self {
            font: theme::medium(13.0),
            ground: [Color32::TRANSPARENT, white(0.1)],
            ink: [white(0.8), Color32::WHITE],
            ..Self::white(label)
        }
    }

    /// For the small player.
    pub fn small(self) -> Self {
        let size = 12.0;
        Self {
            height: 32.0,
            font: FontId { size, ..self.font },
            ..self
        }
    }

    fn icon_width(&self) -> f32 {
        self.sign.map_or(0.0, |_| self.icon + self.gap)
    }

    pub fn size(&self, ui: &Ui) -> Vec2 {
        let words = |painter: &Painter| {
            let words = self.label.to_owned();
            painter.layout_no_wrap(words, self.font.clone(), Color32::PLACEHOLDER)
        };
        let needed = || words(ui.painter()).size().x + self.icon_width() + 2.0 * self.padding;
        vec2(self.width.unwrap_or_else(needed), self.height)
    }

    /// One of its corners at `at`.
    pub fn show(self, ui: &Ui, corner: Align2, at: Pos2) -> Response {
        let rect = corner.anchor_size(at, self.size(ui));
        let id = ui.scope_id().with(self.label);
        let response = ui.interact(rect, id, Sense::click());
        let hover = hover(ui, &response, self.label);
        let mix = |[rest, pointed]: [Color32; 2]| rest.lerp_to_gamma(pointed, hover);
        let ink = mix(self.ink);
        let painter = ui.painter();
        let ground = Rect::from_center_size(rect.center(), rect.size() * pressed(&response));
        painter.rect_filled(ground, CornerRadius::same(self.radius), mix(self.ground));
        focus_line(painter, &response);
        let words = painter.layout_no_wrap(self.label.to_owned(), self.font.clone(), ink);
        let width = words.size().x + self.icon_width();
        let left = rect.center().x - width / 2.0;
        if let Some(sign) = self.sign {
            let center = pos2(left + self.icon / 2.0, rect.center().y);
            sign.paint(painter, center, self.icon, ink);
        }
        let at = pos2(
            left + self.icon_width(),
            rect.center().y - words.size().y / 2.0,
        );
        painter.galley(at, words, ink);
        response
    }
}

/// How far something has come that's to be shown, or to go, 0 to 1. It has to
/// be asked for each time it could be there.
pub(super) fn come(ui: &Ui, name: &str, is_shown: bool, seconds: f32) -> f32 {
    let is_still = ui.style().animation_time == 0.0;
    let seconds = if is_still { 0.0 } else { seconds };
    let id = ui.scope_id().with(name);
    ui.ctx().animate_bool_with_time(id, is_shown, seconds)
}

/// Shows what comes up a little as it appears, and goes at once.
pub(super) fn rising(ui: &mut Ui, name: &str, is_shown: bool, show: impl FnOnce(&mut Ui, f32)) {
    let share = come(ui, name, is_shown, 0.28);
    if is_shown {
        let share = crate::ui::widgets::ease(share);
        ui.scope(|ui| {
            ui.multiply_opacity(share);
            show(ui, 6.0 * (1.0 - share));
        });
    }
}
