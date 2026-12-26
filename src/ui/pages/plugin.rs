//! A page that's a plugin's own.

use egui::vec2;
use lucide_icons::Icon;

use crate::ui::cx::{Cx, Page};
use crate::ui::plugins;
use crate::ui::widgets::{BAR_HEIGHT, empty, inside};

pub struct PluginPage {
    plugin: String,
    page: String,
}

impl PluginPage {
    pub fn new(plugin: &str, page: &str) -> Self {
        Self {
            plugin: plugin.to_owned(),
            page: page.to_owned(),
        }
    }
}

impl Page for PluginPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        const EDGE: f32 = 16.0;
        let window = ui.ctx().content_rect();
        let place = window.with_min_y(window.top() + BAR_HEIGHT);
        let place = place.shrink2(vec2(EDGE, EDGE / 2.0));
        let is_there = inside(ui, "page", place, |ui| {
            plugins::page(ui, cx, &self.plugin, &self.page, place.size())
        });
        if !is_there {
            ui.add_space(120.0);
            let text = "Its plugin is turned off, or doesn't have it anymore.";
            empty(ui, Icon::Puzzle, "This page isn't available", text);
        }
    }
}
