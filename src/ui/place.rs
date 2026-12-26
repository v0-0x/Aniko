//! How large the window was, for the next time.

use egui::{Context, Vec2, ViewportBuilder, vec2};
use serde::{Deserialize, Serialize};

use crate::db::Db;

const KEY: &str = "window";
const SMALLEST: Vec2 = vec2(900.0, 560.0);

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Place {
    /// While it's neither maximized nor full.
    width: f32,
    height: f32,
    is_maximized: bool,
}

impl Default for Place {
    fn default() -> Self {
        Self {
            width: 1360.0,
            height: 860.0,
            is_maximized: false,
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

    pub fn put(&self, window: ViewportBuilder) -> ViewportBuilder {
        window
            .with_inner_size(vec2(self.width, self.height).max(SMALLEST))
            .with_min_inner_size(SMALLEST)
            .with_maximized(self.is_maximized)
    }

    pub fn update(&mut self, ui: &Context) {
        let zoom = ui.zoom_factor();
        ui.input(|i| {
            let window = i.viewport();
            if window.fullscreen == Some(true) || window.minimized == Some(true) {
                return;
            }
            self.is_maximized = window.maximized == Some(true);
            if let Some(rect) = window.inner_rect.filter(|_| !self.is_maximized) {
                // Without the zoom: the next window starts without it.
                let size = rect.size() * zoom;
                (self.width, self.height) = (size.x, size.y);
            }
        });
    }
}
