//! What can be clicked is a word, with a soft ground under the pointer. One
//! thing on a page is filled in.

use egui::{
    Color32, CursorIcon, Painter, Popup, Response, Role, Sense, Stroke, StrokeKind, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::Hint;
use super::arrange::inside;
use super::paint::{paint_fine_icon, paint_icon, paint_solid, paint_spinner};
use crate::ui::theme::{self, RADIUS, Theme};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The one thing to do here.
    Filled,
    /// The same on artwork: white or black, whatever the accent.
    OnArt,
    Word,
    /// A word that isn't as important.
    Quiet,
    /// A word that's the one chosen.
    Chosen,
    /// What can't be undone.
    Danger,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Size {
    Tiny,
    Small,
    Usual,
    Large,
    /// As high as the usual one, in smaller letters.
    Fine,
}

struct Measures {
    height: f32,
    padding: f32,
    gap: f32,
    font: f32,
    radius: u8,
}

impl Size {
    fn measures(self) -> Measures {
        let measures = |height, padding, gap, font, radius| Measures {
            height,
            padding,
            gap,
            font,
            radius,
        };
        match self {
            Self::Tiny => measures(28.0, 10.0, 6.0, 12.0, RADIUS),
            Self::Small => measures(32.0, 12.0, 6.0, 13.0, RADIUS),
            Self::Usual => measures(36.0, 16.0, 8.0, 13.0, RADIUS),
            Self::Large => measures(44.0, 20.0, 10.0, 14.0, 8),
            Self::Fine => measures(36.0, 14.0, 8.0, 12.0, RADIUS),
        }
    }
}

struct Colors {
    ground: Color32,
    text: Color32,
}

impl Look {
    fn colors(self, theme: Theme, hover: f32) -> Colors {
        let colors = |ground, text| Colors { ground, text };
        let word = |text| colors(theme.ink(0.08 * hover), text);
        match self {
            Self::Filled => colors(
                theme.accent.gamma_multiply(1.0 - 0.15 * hover),
                theme.on_accent,
            ),
            // Under a light theme, artwork fades to white.
            Self::OnArt if theme.is_light => colors(
                Color32::BLACK.gamma_multiply(1.0 - 0.15 * hover),
                Color32::WHITE,
            ),
            Self::OnArt => colors(
                Color32::WHITE.gamma_multiply(1.0 - 0.15 * hover),
                Color32::BLACK,
            ),
            Self::Word => word(theme.text.gamma_multiply(0.85 + 0.15 * hover)),
            Self::Quiet => word(theme.muted.lerp_to_gamma(theme.text, hover)),
            Self::Chosen => colors(theme.ink(0.12), theme.text),
            Self::Danger => word(theme.bad()),
        }
    }
}

/// A button, with everything it can have.
#[derive(Clone, Copy)]
pub struct Button<'a> {
    look: Look,
    size: Size,
    symbol: Option<Icon>,
    /// Whether the icon is filled in.
    is_solid: bool,
    /// Another one after the label.
    after: Option<Icon>,
    label: &'a str,
    /// Whether only the icon shows: the label is said by a tooltip.
    is_icon: bool,
    is_loading: bool,
    /// Rounder than usual, and wider or narrower.
    radius: Option<u8>,
    width: Option<f32>,
    icon: f32,
    /// Other letters than its size has.
    letters: Option<f32>,
    /// Its padding and its gap.
    space: Option<(f32, f32)>,
    icon_color: Option<Color32>,
}

impl<'a> Button<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            look: Look::Word,
            size: Size::Usual,
            symbol: None,
            is_solid: false,
            after: None,
            label,
            is_icon: false,
            is_loading: false,
            radius: None,
            width: None,
            icon: 16.0,
            letters: None,
            space: None,
            icon_color: None,
        }
    }

    /// A button that's only an icon.
    pub fn icon(symbol: Icon, tooltip: &'a str) -> Self {
        Self {
            look: Look::Quiet,
            is_icon: true,
            ..Self::new(tooltip).with(symbol)
        }
    }

    pub fn look(self, look: Look) -> Self {
        Self { look, ..self }
    }

    pub fn size(self, size: Size) -> Self {
        Self { size, ..self }
    }

    pub fn with(self, symbol: impl Into<Option<Icon>>) -> Self {
        let symbol = symbol.into();
        Self { symbol, ..self }
    }

    pub fn solid(self, symbol: Icon) -> Self {
        Self {
            is_solid: true,
            ..self.with(symbol)
        }
    }

    pub fn then(self, symbol: Icon) -> Self {
        let after = Some(symbol);
        Self { after, ..self }
    }

    pub fn rounded(self, radius: u8) -> Self {
        let radius = Some(radius);
        Self { radius, ..self }
    }

    pub fn wide(self, width: f32) -> Self {
        let width = Some(width);
        Self { width, ..self }
    }

    pub fn icon_size(self, icon: f32) -> Self {
        Self { icon, ..self }
    }

    /// With smaller or larger letters.
    pub fn font(self, letters: f32) -> Self {
        let letters = Some(letters);
        Self { letters, ..self }
    }

    /// With this much at its sides, and between its icon and its label.
    pub fn spaced(self, padding: f32, gap: f32) -> Self {
        let space = Some((padding, gap));
        Self { space, ..self }
    }

    pub fn icon_color(self, color: Color32) -> Self {
        let icon_color = Some(color);
        Self { icon_color, ..self }
    }

    /// While it's at it, it turns instead of being clicked.
    pub fn loading(self, is_loading: bool) -> Self {
        Self { is_loading, ..self }
    }

    pub fn show(self, ui: &mut Ui) -> Response {
        if self.is_loading {
            return ui.add_enabled_ui(false, |ui| self.paint(ui)).inner;
        }
        self.paint(ui)
    }

    fn paint(self, ui: &mut Ui) -> Response {
        let icon = self.icon;
        let Measures {
            height,
            padding,
            gap,
            font,
            radius,
        } = self.size.measures();
        let radius = self.radius.unwrap_or(radius);
        let font = self.letters.unwrap_or(font);
        let (padding, gap) = self.space.unwrap_or((padding, gap));
        let has_icon = self.symbol.is_some() || self.is_loading;
        let label = if self.is_icon { "" } else { self.label };
        let text = ui.painter().layout_no_wrap(
            label.to_owned(),
            theme::medium(font),
            Color32::PLACEHOLDER,
        );
        let icon_width = match (has_icon, label.is_empty()) {
            (false, _) => 0.0,
            (true, true) => icon,
            (true, false) => icon + gap,
        };
        let width = if label.is_empty() {
            height
        } else {
            let after = self.after.map_or(0.0, |_| gap + icon);
            text.size().x + icon_width + after + 2.0 * padding
        };
        let (natural, width) = (width, self.width.unwrap_or(width));
        let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::click());
        let is_enabled = ui.is_enabled();
        let is_chosen = self.look == Look::Chosen;
        response
            .widget_info(|| WidgetInfo::selected(Role::Button, is_enabled, is_chosen, self.label));

        let is_open = Popup::is_id_open(ui.ctx(), Popup::default_response_id(&response));
        let hover = ui
            .ctx()
            .animate_bool(response.id, response.hovered() || is_open);
        let theme = Theme::of(ui.ctx());
        let mut colors = self.look.colors(theme, hover);
        let mut painter = ui.painter().clone();
        painter.rect_filled(rect, radius, colors.ground);
        if !is_enabled && matches!(self.look, Look::Filled | Look::OnArt) {
            // It pales together with its ground.
            let page = theme.background;
            colors.text = page.lerp_to_gamma(colors.text, painter.opacity());
            painter.set_opacity(1.0);
        }
        let painter = &painter;
        focus_line(painter, &response);
        let left = if label.is_empty() {
            rect.center().x - icon / 2.0
        } else {
            rect.center().x - natural / 2.0 + padding
        };
        let center = pos2(left + icon / 2.0, rect.center().y);
        if self.is_loading {
            let space = egui::Rect::from_center_size(center, Vec2::splat(icon));
            paint_spinner(painter, space, colors.text);
        } else if let Some(symbol) = self.symbol {
            let paint = if self.is_solid {
                paint_solid
            } else {
                paint_icon
            };
            let color = self.icon_color.unwrap_or(colors.text);
            paint(painter, center, symbol, icon, color);
        }
        if let Some(symbol) = self.after {
            let at = rect.center() + vec2(natural / 2.0 - padding - icon / 2.0, 0.0);
            paint_icon(painter, at, symbol, icon, colors.text.gamma_multiply(0.6));
        }
        painter.galley(
            pos2(left + icon_width, rect.center().y - text.size().y / 2.0),
            text,
            colors.text,
        );
        let response = response.on_hover_cursor(CursorIcon::PointingHand);
        if self.is_icon {
            response.hint(self.label)
        } else {
            response
        }
    }
}

pub fn button(ui: &mut Ui, look: Look, symbol: Option<Icon>, label: &str) -> Response {
    Button::new(label).look(look).with(symbol).show(ui)
}

/// Above a page's title: a word that leads back to the page it's a part of.
pub fn back_word(ui: &mut Ui, label: &str) -> bool {
    let size = vec2(ui.available_width(), 28.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    // The arrow starts where the page does.
    let rect = rect.translate(vec2(-10.0, 0.0));
    let button = Button::new(label).look(Look::Quiet).size(Size::Tiny);
    let show = |ui: &mut Ui| button.with(Icon::ArrowLeft).show(ui).clicked();
    let is_clicked = inside(ui, "back", rect, show);
    ui.add_space(12.0);
    is_clicked
}

/// What the keyboard is on: a line around it, a little off it.
pub fn focus_line(painter: &Painter, response: &Response) {
    if response.has_focus() {
        let stroke = Stroke::new(1.5, Theme::of(painter.ctx()).text);
        painter.rect_stroke(
            response.rect.expand(2.0),
            RADIUS + 2,
            stroke,
            StrokeKind::Outside,
        );
    }
}

/// A button that's only an icon; the tooltip says what it does.
pub fn icon_button(ui: &mut Ui, symbol: Icon, tooltip: &str) -> Response {
    Button::icon(symbol, tooltip).show(ui)
}

/// The same in the bar, larger. `has_ground` is whether it gets one under the
/// pointer.
pub fn bar_button(ui: &mut Ui, symbol: Icon, tooltip: &str, has_ground: bool) -> Response {
    let theme = Theme::of(ui.ctx());
    let ground = if has_ground { 0.08 } else { 0.0 };
    paint_icon_button(ui, symbol, 18.0, tooltip, theme.text, [ground, 0.65])
}

fn paint_icon_button(
    ui: &mut Ui,
    symbol: Icon,
    size: f32,
    tooltip: &str,
    ink: Color32,
    [ground, at_rest]: [f32; 2],
) -> Response {
    let (rect, response) = ui.allocate_exact_size(Vec2::splat(size + 18.0), Sense::click());
    let is_enabled = ui.is_enabled();
    response.widget_info(|| WidgetInfo::labeled(Role::Button, is_enabled, tooltip));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, ink.gamma_multiply(ground * hover));
    focus_line(painter, &response);
    let strength = if is_enabled {
        egui::lerp(at_rest..=1.0, hover)
    } else {
        0.3
    };
    let color = ink.gamma_multiply(strength);
    paint_fine_icon(painter, rect.center(), symbol, size, color);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .hint(tooltip)
}
