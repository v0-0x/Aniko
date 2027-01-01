//! A chapter as one long strip.

use egui::{
    Align2, Color32, CursorIcon, Key, Modifiers, Rect, Role, ScrollArea, Sense, Vec2, WidgetInfo,
    pos2, vec2,
};

use super::TOP;
use super::sheets::Sheets;
use crate::ui::theme::{self, RADIUS};
use crate::ui::widgets::{focus_line, has_keys};

/// How wide it is at most.
const WIDTH: f32 = 768.0;
/// The room for "Next chapter" below the last page.
const NEXT: Vec2 = vec2(122.0, 46.0);
const AROUND_NEXT: f32 = 40.0;
/// How far below the window's top the page that's being read is.
const EYE: f32 = 80.0;
/// This close to the end, the chapter was read.
const END: f32 = 400.0;

/// What's on the screen, kept in place while pages above it get their size.
pub struct Strip {
    /// The page at the window's top, and how far down it that is, 0 to 1.
    anchor: (usize, f32),
    heights: Vec<f32>,
}

#[derive(Default)]
pub struct Seen {
    /// The page that's being read.
    pub page: usize,
    pub is_at_end: bool,
    pub wants_next: bool,
}

impl Strip {
    pub fn at(page: usize) -> Self {
        Self {
            anchor: (page, 0.0),
            heights: Vec::new(),
        }
    }

    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        sheets: &mut Sheets,
        zoom: f32,
        has_next: bool,
    ) -> Seen {
        let count = sheets.len();
        let view = ui.max_rect();
        let width = (WIDTH * zoom).min(view.width());
        let below = if has_next {
            NEXT.y + 2.0 * AROUND_NEXT
        } else {
            0.0
        };
        let heights: Vec<f32> = (0..count).map(|i| width / sheets.ratio(i)).collect();
        let mut tops = Vec::with_capacity(count + 1);
        let mut total = 0.0;
        for height in &heights {
            tops.push(total);
            total += height;
        }

        let mut area = ScrollArea::vertical().auto_shrink(false);
        if heights != self.heights {
            // A page got its size, or it's zoomed: what's read stays there.
            let (page, share) = self.anchor;
            let page = page.min(count.saturating_sub(1));
            let is_start = page == 0 && share == 0.0;
            let at = TOP + tops[page] + share * heights[page];
            area = area.vertical_scroll_offset(if is_start { 0.0 } else { at });
            self.heights.clone_from(&heights);
        }
        let has_keys = has_keys(ui.ctx());
        let pressed = |key| has_keys && ui.input_mut(|i| i.consume_key(Modifiers::NONE, key));
        if pressed(Key::Home) {
            area = area.vertical_scroll_offset(0.0);
        }
        if pressed(Key::End) {
            let end = TOP + total + below - view.height();
            area = area.vertical_scroll_offset(end.max(0.0));
        }
        let mut seen = Seen::default();
        let shown = area.show(ui, |ui| {
            if has_keys {
                scroll_with_keys(ui, view.height());
            }
            let size = vec2(ui.available_width(), TOP + total + below);
            let (all, _) = ui.allocate_exact_size(size, Sense::hover());
            let left = all.center().x - width / 2.0;
            let mut near: Option<(usize, usize)> = None;
            for page in 0..count {
                let at = pos2(left, all.top() + TOP + tops[page]);
                let rect = Rect::from_min_size(at, vec2(width, heights[page]));
                let is_within = |heights: f32| {
                    let screen = view.expand2(vec2(0.0, heights * view.height()));
                    rect.intersects(screen)
                };
                if is_within(3.0) {
                    near = Some((near.map_or(page, |(first, _)| first), page));
                }
                if is_within(1.5) {
                    sheets.want([page]);
                }
                if is_within(0.0) {
                    sheets.show(ui, page, rect);
                }
            }
            let (first, last) = near.unwrap_or_default();
            sheets.keep(first..last + 1);
            if has_next {
                let center = pos2(all.center().x, all.bottom() - below / 2.0);
                seen.wants_next = next_button(ui, Rect::from_center_size(center, NEXT));
            }
        });

        let offset = shown.state.clamped_offset().y;
        let page_at = |y: f32| {
            let below = tops.partition_point(|top| *top <= y);
            below.saturating_sub(1)
        };
        let at = offset - TOP;
        let page = page_at(at);
        self.anchor = (page, (at - tops[page]) / heights[page]);
        if at <= -TOP {
            self.anchor = (0, 0.0);
        }
        seen.page = page_at(at + EYE);
        let end = TOP + total + below - END;
        // Not while pages that didn't load make it look short.
        seen.is_at_end = sheets.is_ready(count - 1) && offset + view.height() >= end;
        seen
    }
}

/// Leads to the next chapter. Says whether to go there.
fn next_button(ui: &mut egui::Ui, rect: Rect) -> bool {
    const LABEL: &str = "Next chapter";
    let response = ui.interact(rect, ui.scope_id().with(LABEL), Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, LABEL));
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    let painter = ui.painter();
    let ground = Color32::WHITE.gamma_multiply(1.0 - 0.15 * hover);
    painter.rect_filled(rect, RADIUS, ground);
    focus_line(painter, &response);
    let (center, font) = (rect.center(), theme::medium(12.0));
    painter.text(center, Align2::CENTER_CENTER, LABEL, font, Color32::BLACK);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// As in a browser.
fn scroll_with_keys(ui: &mut egui::Ui, height: f32) {
    let screen = height * 0.88;
    let keys = [
        (Modifiers::NONE, Key::ArrowDown, 90.0),
        (Modifiers::NONE, Key::ArrowUp, -90.0),
        (Modifiers::NONE, Key::PageDown, screen),
        (Modifiers::NONE, Key::PageUp, -screen),
        (Modifiers::SHIFT, Key::Space, -screen),
        (Modifiers::NONE, Key::Space, screen),
    ];
    for (modifiers, key, by) in keys {
        if ui.input_mut(|i| i.consume_key(modifiers, key)) {
            ui.scroll_with_delta(vec2(0.0, -by));
        }
    }
}

/// The ground behind the pages.
pub const GROUND: Color32 = Color32::BLACK;
