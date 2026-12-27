//! Menus, and what a thing says when it's pointed at.

use std::sync::Arc;

use egui::{
    Color32, CornerRadius, Frame, Galley, Id, Margin, Order, Popup, PopupCloseBehavior, Rect,
    RectAlign, Response, RichText, Role, Sense, Separator, Stroke, Style, Tooltip, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::paint::{fit_text, paint_fine_icon, paint_icon};
use crate::ui::theme::{self, RADIUS, Theme};

/// What's below a button once it was clicked, its right side below the
/// button's.
pub fn menu(button: &Response) -> Popup<'_> {
    Popup::menu(button)
        .align(RectAlign::BOTTOM_END)
        .gap(6.0)
        .style(menu_style)
}

/// What's opened below a button and stays while something is done in it, menus
/// of its own included. Says whether it was left: by a click beside it or a
/// key.
pub fn popover(button: &Response, id: Id, width: f32, add: impl FnOnce(&mut Ui)) -> bool {
    let ui = &button.ctx;
    // A key closes what's open in it first.
    let has_menu = Popup::is_any_open(ui);
    let popup = Popup::from_response(button)
        .id(id)
        .open(true)
        .align(RectAlign::BOTTOM_END)
        .gap(12.0)
        .frame(popover_frame(Theme::of(ui)))
        // Those inside of it close by themselves.
        .close_behavior(PopupCloseBehavior::IgnoreClicks);
    let shown = popup.show(|ui| {
        ui.set_width(width);
        add(ui);
    });
    let is_under_dialog = ui.memory(|m| m.top_modal_layer().is_some());
    let pressed_at = ui.input(|i| {
        let is_pressed = i.pointer.primary_pressed();
        is_pressed.then(|| i.pointer.interact_pos()).flatten()
    });
    // On the page below it, or in the bar.
    let is_left = pressed_at.is_some_and(|at| {
        let layer = ui.layer_id_at(at);
        layer.is_none_or(|layer| layer.order == Order::Background) && !button.rect.contains(at)
    });
    let is_closed = shown.is_some_and(|shown| shown.response.should_close());
    !is_under_dialog && (is_left || (is_closed && !has_menu))
}

/// The same without anything in it that opens more, its left side below what
/// was clicked: it closes by itself.
pub fn small_popover(opener: &Response) -> Popup<'_> {
    Popup::menu(opener)
        .align(RectAlign::BOTTOM_START)
        .gap(12.0)
        .frame(popover_frame(Theme::of(&opener.ctx)))
        .style(egui::style::StyleModifier::default())
        .close_behavior(PopupCloseBehavior::CloseOnClickOutside)
}

fn popover_frame(theme: Theme) -> Frame {
    Frame::new()
        .fill(theme.panel)
        .stroke(Stroke::new(1.0, theme.strong))
        .corner_radius(10)
        .inner_margin(16)
}

/// What a right click on something opens.
pub fn context_menu(thing: &Response) -> Popup<'_> {
    Popup::context_menu(thing).style(menu_style)
}

fn menu_style(style: &mut Style) {
    // The items are one right below the other.
    style.spacing.item_spacing = Vec2::ZERO;
}

/// A line of a menu, with everything it can have.
pub struct Item<'a> {
    label: &'a str,
    symbol: Option<Icon>,
    /// Whether there's a tick instead of the icon, or only room for one.
    tick: Option<bool>,
    /// Whether it's the one chosen of several.
    is_on: bool,
    /// What's at its end, faintly.
    note: &'a str,
    /// How much there's going on, in a pill at its end.
    count: usize,
    height: f32,
    is_danger: bool,
}

impl<'a> Item<'a> {
    pub fn new(label: &'a str) -> Self {
        Self {
            label,
            symbol: None,
            tick: None,
            is_on: false,
            note: "",
            count: 0,
            height: 32.0,
            is_danger: false,
        }
    }

    pub fn with(self, symbol: impl Into<Option<Icon>>) -> Self {
        let symbol = symbol.into();
        Self { symbol, ..self }
    }

    /// One of several choices, with the check at its start.
    pub fn ticked(self, is_on: bool) -> Self {
        let tick = Some(is_on);
        Self { tick, ..self }
    }

    pub fn on(self, is_on: bool) -> Self {
        Self { is_on, ..self }
    }

    pub fn note(self, note: &'a str) -> Self {
        Self { note, ..self }
    }

    pub fn count(self, count: usize) -> Self {
        Self { count, ..self }
    }

    /// With more room around it.
    pub fn tall(self) -> Self {
        let height = 36.0;
        Self { height, ..self }
    }

    /// Something that can't be undone.
    pub fn danger(self) -> Self {
        let is_danger = true;
        Self { is_danger, ..self }
    }

    /// Shows it, and says whether it was clicked: that closes the menu.
    pub fn show(self, ui: &mut Ui) -> bool {
        const ICON: f32 = 16.0;
        const GAP: f32 = 10.0;
        let theme = Theme::of(ui.ctx());
        let painter = ui.painter();
        let color = if self.is_danger {
            theme.bad()
        } else {
            theme.text
        };
        let note = painter.layout_no_wrap(self.note.to_owned(), theme::sans(12.0), theme.faint);
        let has_icon = self.symbol.is_some() || self.tick.is_some();
        let icon_width = if has_icon { ICON + GAP } else { 0.0 };
        let end_width = if self.is_on { 14.0 + GAP } else { 0.0 }
            + if self.note.is_empty() {
                0.0
            } else {
                note.size().x + GAP
            };
        let room = ui.available_width() - icon_width - end_width - 2.0 * GAP;
        let text = fit_text(painter, self.label, theme::sans(13.0), color, room, 1);
        let width = text.size().x + icon_width + end_width + 2.0 * GAP;
        let (rect, response) =
            ui.allocate_at_least(vec2(width.max(198.0), self.height), Sense::click());
        response.widget_info(|| {
            let is_on = self.is_on || self.tick == Some(true);
            WidgetInfo::selected(Role::Button, true, is_on, self.label.to_owned())
        });
        let painter = ui.painter();
        if response.hovered() || response.has_focus() {
            painter.rect_filled(rect, RADIUS, theme.ink(0.09));
        }
        let at = rect.left_center() + vec2(GAP, 0.0);
        let tick = self.tick.filter(|is_on| *is_on).map(|_| Icon::Check);
        if let Some(symbol) = self.symbol.or(tick) {
            let center = at + vec2(ICON / 2.0, 0.0);
            paint_fine_icon(painter, center, symbol, ICON, theme.muted);
        }
        let middle = vec2(icon_width, -text.size().y / 2.0);
        painter.galley(at + middle, text, color);
        let mut end = rect.right_center() - vec2(GAP, 0.0);
        if self.is_on {
            let center = end - vec2(7.0, 0.0);
            paint_icon(painter, center, Icon::Check, 14.0, color);
            end.x -= 14.0 + GAP;
        }
        painter.galley(end - vec2(note.size().x, note.size().y / 2.0), note, color);
        if let Some(count) = Count::of(ui, self.count) {
            count.paint(ui, rect.right() - GAP - count.width(), rect.center().y);
        }
        if response.clicked() {
            ui.close();
        }
        response.clicked()
    }
}

/// How many things something has going on, in a pill next to its name.
pub struct Count(Arc<Galley>);

impl Count {
    /// Nothing where there are none.
    pub fn of(ui: &Ui, count: usize) -> Option<Self> {
        let text = match count {
            0 => return None,
            1..100 => count.to_string(),
            _ => "99+".to_owned(),
        };
        let color = Theme::of(ui.ctx()).ink(0.85);
        let painter = ui.painter();
        Some(Self(painter.layout_no_wrap(text, theme::sans(11.0), color)))
    }

    pub fn width(&self) -> f32 {
        self.0.size().x + 12.0
    }

    pub fn paint(&self, ui: &Ui, left: f32, middle: f32) {
        let theme = Theme::of(ui.ctx());
        let size = vec2(self.width(), 18.0);
        let pill = Rect::from_min_size(pos2(left, middle - 9.0), size);
        ui.painter().rect_filled(pill, 9.0, theme.ink(0.12));
        let at = pill.center() - self.0.size() / 2.0;
        ui.painter().galley(at, Arc::clone(&self.0), theme.text);
    }
}

pub fn menu_item(ui: &mut Ui, symbol: impl Into<Option<Icon>>, label: &str) -> bool {
    Item::new(label).with(symbol).show(ui)
}

/// One of several choices, with a check at the one that's on.
pub fn menu_choice(ui: &mut Ui, is_on: bool, label: &str) -> bool {
    Item::new(label).on(is_on).show(ui)
}

/// A line between parts of a menu, from one side of it to the other.
pub fn menu_line(ui: &mut Ui) {
    ui.add(Separator::default().spacing(9.0).grow(4.0));
}

/// A caption in a menu.
pub fn menu_label(ui: &mut Ui, text: &str) {
    let theme = Theme::of(ui.ctx());
    let text = RichText::new(text)
        .font(theme::medium(12.0))
        .color(theme.faint);
    let margin = Margin {
        left: 10,
        right: 10,
        top: 7,
        bottom: 4,
    };
    Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.add(egui::Label::new(text).truncate());
    });
}

/// Says what something is, above it, once it's pointed at for a moment.
pub trait Hint {
    fn hint(self, text: impl AsRef<str>) -> Self;
}

impl Hint for Response {
    fn hint(self, text: impl AsRef<str>) -> Self {
        let text = text.as_ref();
        if text.is_empty() {
            return self;
        }
        let theme = Theme::of(&self.ctx);
        let frame = Frame::new()
            .fill(theme.surface)
            .stroke(Stroke::new(1.0, theme.strong))
            .corner_radius(CornerRadius::same(RADIUS))
            .inner_margin(Margin::symmetric(8, 5));
        let mut tooltip = Tooltip::for_enabled(&self);
        tooltip.popup = tooltip.popup.align(RectAlign::TOP).gap(8.0).frame(frame);
        tooltip.show(|ui| {
            let text = RichText::new(text)
                .font(theme::medium(12.0))
                .color(theme.text);
            ui.label(text);
        });
        self
    }
}

/// What's over the page while something is in front of it: it fades towards
/// its own ground.
pub fn behind(theme: Theme) -> Color32 {
    const STRENGTH: u8 = 178;
    match theme.is_light {
        true => Color32::from_white_alpha(STRENGTH),
        false => Color32::from_black_alpha(STRENGTH),
    }
}
