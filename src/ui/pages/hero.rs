//! What the large pictures at the top of Home and Discover share.

use egui::{Pos2, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use crate::ui::theme::Theme;
use crate::ui::widgets::round_arrow;

/// The most marks there are.
const MARKS: usize = 8;

/// Buttons to the one before and after `shown`, and a mark for each, all of
/// them ending at `right`.
pub fn arrows(ui: &mut Ui, shown: &mut usize, count: usize, right: Pos2) {
    let theme = Theme::of(ui.ctx());
    if round_arrow(ui, right - vec2(19.0, 0.0), Icon::ChevronRight, "Next") {
        *shown = (*shown + 1) % count;
    }
    if round_arrow(ui, right - vec2(63.0, 0.0), Icon::ChevronLeft, "Previous") {
        *shown = (*shown + count - 1) % count;
    }
    let mut x = right.x - 96.0;
    for index in (0..count.min(MARKS)).rev() {
        let is_shown = index == *shown;
        let width = if is_shown { 20.0 } else { 10.0 };
        let mark = Rect::from_min_size(pos2(x - width, right.y - 2.0), vec2(width, 4.0));
        let id = ui.scope_id().with(("mark", index));
        let response = ui.interact(mark.expand2(vec2(3.0, 9.0)), id, Sense::click());
        let label = format!("Show {}", index + 1);
        response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_shown, &label));
        let is_lit = is_shown || response.hovered() || response.has_focus();
        let strength = if is_lit { 1.0 } else { 0.3 };
        ui.painter().rect_filled(mark, 2.0, theme.ink(strength));
        if response.clicked() {
            *shown = index;
        }
        x -= width + 6.0;
    }
}
