//! The words of a search: what it's narrowed to, and those that were kept.

use egui::{Color32, CursorIcon, Rect, Response, Role, Sense, Stroke, Ui, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use crate::searches::{Pick, Picks};
use crate::ui::theme::{self, RADIUS, Theme};
use crate::ui::widgets::{Hint, fit_text, focus_line, paint_icon};

/// Words in lines, as many as it takes.
pub fn words(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        add(ui);
    });
}

/// One to choose.
pub fn word(ui: &mut Ui, is_on: bool, name: &str) -> bool {
    let pick = if is_on { Pick::Wanted } else { Pick::Off };
    pick_word(ui, pick, name).clicked()
}

/// Something that can be wanted, or left out.
pub fn pick(ui: &mut Ui, picks: &mut Picks, name: &str, description: &str) {
    if pick_word(ui, picks.of(name), name)
        .hint(description)
        .clicked()
    {
        picks.step(name);
    }
}

fn pick_word(ui: &mut Ui, pick: Pick, name: &str) -> Response {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let text = painter.layout_no_wrap(name.to_owned(), theme::medium(13.0), theme.text);
    let size = vec2(text.size().x + 20.0, 32.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let is_on = pick != Pick::Off;
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_on, name));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let (ground, color) = match pick {
        Pick::Off => (0.08 * hover, theme.muted.lerp_to_gamma(theme.text, hover)),
        Pick::Wanted => (0.12, theme.text),
        Pick::Unwanted => (0.12, theme.bad()),
    };
    let painter = ui.painter();
    painter.rect_filled(rect, RADIUS, theme.ink(ground));
    focus_line(painter, &response);
    let place = Rect::from_center_size(rect.center(), text.size());
    painter.galley_with_override_text_color(place.min, text, color);
    if pick == Pick::Unwanted {
        let line = Stroke::new(1.0, color);
        painter.hline(place.x_range(), place.center().y + 0.5, line);
    }
    response.on_hover_cursor(CursorIcon::PointingHand)
}

/// A filter that's set. Says whether to take it off.
pub fn chosen_word(ui: &mut Ui, name: &str, is_unwanted: bool) -> bool {
    const CROSS: f32 = 12.0;
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let text = painter.layout_no_wrap(name.to_owned(), theme::medium(12.0), theme.text);
    let size = vec2(text.size().x + 6.0 + CROSS + 16.0, 28.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let label = format!("Remove {name}");
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &label));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let color = if is_unwanted {
        theme.bad()
    } else {
        theme.ink(0.85 + 0.15 * hover)
    };
    let painter = ui.painter();
    focus_line(painter, &response);
    let at = pos2(rect.left() + 8.0, rect.center().y - text.size().y / 2.0);
    painter.galley_with_override_text_color(at, text, color);
    let cross = rect.right_center() - vec2(8.0 + CROSS / 2.0, 0.0);
    paint_icon(painter, cross, Icon::X, CROSS, color.gamma_multiply(0.6));
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// What to do with a search that was kept.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wish {
    Make,
    Forget,
}

/// One that was kept, with a button that takes it off.
pub fn kept_word(ui: &mut Ui, name: &str) -> Option<Wish> {
    const WIDEST: f32 = 288.0;
    const CROSS: f32 = 24.0;
    let theme = Theme::of(ui.ctx());
    let font = theme::medium(13.0);
    let text = fit_text(ui.painter(), name, font, theme.text, WIDEST - 20.0, 1);
    let size = vec2(text.size().x + 20.0 + CROSS, 32.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let part = |ui: &Ui, rect: Rect, label: &str| {
        let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
        response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
        focus_line(ui.painter(), &response);
        response.on_hover_cursor(CursorIcon::PointingHand)
    };

    let words = rect.with_max_x(rect.right() - CROSS);
    let search = part(ui, words, name);
    let hover = ui.ctx().animate_bool(search.id, search.hovered());
    let painter = ui.painter();
    painter.rect_filled(words, RADIUS, theme.ink(0.08 * hover));
    let color = theme.ink(0.85 + 0.15 * hover);
    let at = words.center() - text.size() / 2.0;
    painter.galley_with_override_text_color(at, text, color);

    let center = rect.right_center() - vec2(CROSS / 2.0, 0.0);
    let space = Rect::from_center_size(center, egui::Vec2::splat(CROSS));
    let forget = part(ui, space, &format!("Remove {name}"));
    let color: Color32 = if forget.hovered() {
        theme.text
    } else {
        theme.faint
    };
    paint_icon(ui.painter(), center, Icon::X, 12.0, color);
    if forget.clicked() || search.middle_clicked() {
        Some(Wish::Forget)
    } else {
        search.clicked().then_some(Wish::Make)
    }
}
