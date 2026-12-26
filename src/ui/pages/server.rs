//! The hub this computer uses: whether it's on, and how its computer does.

use egui::{Rect, RichText, Sense, Ui, vec2};
use lucide_icons::Icon;

use super::content;
use crate::jobs::Fetch;
use crate::share::{Hub, Tile};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, empty, heading, line, loading, muted, page_title, paint_line, progress_line,
};
use crate::util::format::file_size;

/// How often it's asked again, in seconds.
const AGAIN: f64 = 5.0;

#[derive(Default)]
pub struct ServerPage {
    hubs: Fetch<Vec<Hub>>,
    /// When to ask next.
    next: f64,
}

impl Page for ServerPage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        self.hubs.poll();
        let now = ui.input(|i| i.time);
        if now >= self.next && !self.hubs.is_loading() {
            self.next = now + AGAIN;
            let ask = cx.backend.run(|b| Ok(b.sharing.hubs(b)));
            self.hubs.start(ask);
        }
        let left = std::time::Duration::from_secs_f64((self.next - now).max(0.1));
        ui.ctx().request_repaint_after(left);
        content(ui, |ui| {
            page_title(ui, "Server");
            muted(ui, "The server at home that this computer uses.");
            let Some(hubs) = self.hubs.get() else {
                return loading(ui);
            };
            if hubs.is_empty() {
                let text =
                    "Turn on library sharing, and allow this computer on the server's dashboard.";
                empty(ui, Icon::Server, "No server yet", text);
                ui.vertical_centered(|ui| {
                    if button(ui, Look::Filled, None, "Open the settings").clicked() {
                        cx.open(Route::Settings);
                    }
                });
            }
            for hub in hubs {
                ui.push_id(&hub.id, |ui| show_hub(ui, hub));
            }
        });
    }
}

fn show_hub(ui: &mut Ui, hub: &Hub) {
    ui.add_space(20.0);
    let status = hub.status.as_ref();
    let name = status.map(|s| s.name.as_str()).filter(|n| !n.is_empty());
    heading(ui, name.unwrap_or(&hub.name), None);
    let Some(status) = status else {
        muted(
            ui,
            if hub.is_online {
                "It doesn't say how it's doing: it may need an update."
            } else {
                "It's off or away."
            },
        );
        return;
    };
    let system = &status.system;
    muted(ui, status.about());
    ui.add_space(14.0);
    let tiles = status.tiles();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(32.0, 26.0);
        for tile in &tiles {
            show_tile(ui, tile);
        }
    });
    let disks = system.disks.as_deref().unwrap_or_default();
    if disks.is_empty() {
        return;
    }
    ui.add_space(20.0);
    heading(ui, "Storage", None);
    for disk in disks {
        ui.add_space(6.0);
        line(ui, |ui| {
            ui.label(RichText::new(&disk.path).font(theme::medium(14.0)));
            let (free, total) = (file_size(disk.free), file_size(disk.total));
            muted(ui, format!("{free} free of {total}"));
        });
        let size = vec2(ui.available_width(), 4.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        progress_line(ui.painter(), rect, disk.used());
    }
}

fn show_tile(ui: &mut Ui, tile: &Tile) {
    let theme = Theme::of(ui.ctx());
    let (rect, _) = ui.allocate_exact_size(vec2(230.0, 74.0), Sense::hover());
    let (painter, width) = (ui.painter(), rect.width());
    let font = theme::sans(12.5);
    paint_line(painter, rect.min, tile.name, font, theme.muted, width);
    let at = rect.min + vec2(0.0, 20.0);
    let font = theme::bold(20.0);
    paint_line(painter, at, &tile.value, font, theme.text, width);
    let at = rect.min + vec2(0.0, 47.0);
    let color = if tile.is_bad {
        theme.bad()
    } else {
        theme.muted
    };
    paint_line(painter, at, &tile.facts, theme::sans(12.5), color, width);
    if let Some(share) = tile.share {
        let at = rect.left_bottom() - vec2(0.0, 4.0);
        progress_line(painter, Rect::from_min_size(at, vec2(width, 3.0)), share);
    }
}
