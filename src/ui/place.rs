//! Where the window was and how large, for the next time.

use egui::{Context, Pos2, Rect, Vec2, ViewportBuilder, ViewportCommand, vec2};
use serde::{Deserialize, Serialize};

use crate::db::Db;

const KEY: &str = "window";
const SMALLEST: Vec2 = vec2(900.0, 560.0);
const FIRST: Vec2 = vec2(1440.0, 900.0);

/// In points, as if nothing was zoomed: the next window starts like that.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// While it's neither maximized nor full.
    width: f32,
    height: f32,
    is_maximized: bool,
    /// Not known on Wayland.
    at: Option<[f32; 2]>,
    /// The size of the screen it was on.
    screen: Option<[f32; 2]>,
    /// It was looked whether that's the screen there is now.
    #[serde(skip)]
    is_checked: bool,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            width: FIRST.x,
            height: FIRST.y,
            is_maximized: false,
            at: None,
            screen: None,
            is_checked: false,
        }
    }
}

impl Place {
    pub fn load(db: &Db) -> Self {
        db.get_kv(KEY).unwrap_or_default()
    }

    pub fn save(&self, db: &Db) {
        if let Err(e) = db.set_kv(KEY, self) {
            crate::log!("window: {e}");
        }
    }

    pub fn is_known(&self) -> bool {
        self.at.is_some()
    }

    pub fn put(&self, window: ViewportBuilder) -> ViewportBuilder {
        let window = window
            .with_inner_size(vec2(self.width, self.height).max(SMALLEST))
            .with_min_inner_size(SMALLEST)
            .with_maximized(self.is_maximized);
        match self.at {
            Some(at) => window.with_position(at),
            None => window,
        }
    }

    pub fn update(&mut self, ui: &Context) {
        let zoom = ui.zoom_factor();
        let window = ui.input(|i| {
            let window = i.viewport();
            let is_away = window.fullscreen == Some(true) || window.minimized == Some(true);
            let is_maximized = window.maximized == Some(true);
            let rects = (window.inner_rect, window.outer_rect);
            (!is_away).then_some((rects, is_maximized, window.monitor_size))
        });
        let Some(((inner, outer), is_maximized, screen)) = window else {
            return;
        };
        let screen = screen.map(|screen| screen * zoom);
        if !self.is_checked && screen.is_some() {
            self.is_checked = true;
            if let Some(at) =
                self.at
                    .and(centered(self.screen.map(Vec2::from), screen, outer, zoom))
            {
                ui.send_viewport_cmd(ViewportCommand::OuterPosition(at));
            }
        }
        self.is_maximized = is_maximized;
        self.screen = screen.map(<[f32; 2]>::from);
        if is_maximized {
            return;
        }
        if let Some(rect) = inner {
            let size = rect.size() * zoom;
            (self.width, self.height) = (size.x, size.y);
        }
        self.at = outer.map(|rect| (rect.min.to_vec2() * zoom).into());
    }
}

/// Where a window goes when the screen isn't the one it was on: that place
/// may not be there any more.
fn centered(
    before: Option<Vec2>,
    now: Option<Vec2>,
    window: Option<Rect>,
    zoom: f32,
) -> Option<Pos2> {
    let now = now?;
    if before.is_some_and(|before| (before - now).length() < 1.0) {
        return None;
    }
    let free = (now / zoom - window?.size()).max(Vec2::ZERO);
    Some((free / 2.0).to_pos2())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goes_to_the_middle_of_another_screen() {
        let window = Some(Rect::from_min_size(
            Pos2::new(1800.0, 900.0),
            vec2(1000.0, 600.0),
        ));
        let (large, small) = (Some(vec2(2560.0, 1440.0)), Some(vec2(1200.0, 800.0)));
        assert_eq!(centered(large, large, window, 1.0), None);
        let middle = Some(Pos2::new(100.0, 100.0));
        assert_eq!(centered(large, small, window, 1.0), middle);
    }
}
