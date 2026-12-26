//! The hub this computer uses: whether it's on, and how its computer does.

use egui::{Rect, RichText, Sense, Ui, vec2};
use lucide_icons::Icon;

use super::content;
use crate::jobs::Fetch;
use crate::share::{Hub, Status};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, BAD, Theme};
use crate::ui::widgets::{
    Look, button, empty, heading, line, loading, muted, page_title, paint_line, progress_line,
};
use crate::util::format::{count, duration, file_size};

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
    let model = if system.model.is_empty() {
        &system.hostname
    } else {
        &system.model
    };
    let on_for = duration(system.uptime as f64 / 60.0);
    line(ui, |ui| {
        let version = &status.version;
        muted(
            ui,
            format!("Online · {version} · {model} · on for {on_for}"),
        );
    });
    ui.add_space(14.0);
    let tiles = tiles(status);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(32.0, 26.0);
        for tile in &tiles {
            tile.show(ui);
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
        let used = disk.total - disk.free;
        progress_line(ui.painter(), rect, share(used as f64, disk.total as f64));
    }
}

fn share(part: f64, of: f64) -> f32 {
    if of > 0.0 { (part / of) as f32 } else { 0.0 }
}

/// One thing to know: its value, and what that means.
struct Tile {
    name: &'static str,
    value: String,
    facts: String,
    /// How much of what there is, for what has an end.
    share: Option<f32>,
    is_bad: bool,
}

impl Tile {
    fn new(name: &'static str, value: String, facts: impl Into<String>) -> Self {
        Self {
            name,
            value,
            facts: facts.into(),
            share: None,
            is_bad: false,
        }
    }

    fn show(&self, ui: &mut Ui) {
        let theme = Theme::of(ui.ctx());
        let (rect, _) = ui.allocate_exact_size(vec2(230.0, 74.0), Sense::hover());
        let (painter, width) = (ui.painter(), rect.width());
        let font = theme::sans(12.5);
        paint_line(painter, rect.min, self.name, font, theme.muted, width);
        let at = rect.min + vec2(0.0, 20.0);
        let font = theme::bold(20.0);
        paint_line(painter, at, &self.value, font, theme.text, width);
        let at = rect.min + vec2(0.0, 47.0);
        let color = if self.is_bad { BAD } else { theme.muted };
        paint_line(painter, at, &self.facts, theme::sans(12.5), color, width);
        if let Some(share) = self.share {
            let at = rect.left_bottom() - vec2(0.0, 4.0);
            progress_line(painter, Rect::from_min_size(at, vec2(width, 3.0)), share);
        }
    }
}

fn tiles(status: &Status) -> Vec<Tile> {
    let system = &status.system;
    let plays = match (status.streams, status.converting) {
        (0, _) => Tile::new("Doing now", "Idle".into(), "nothing is playing from it"),
        (n, 0) => Tile::new("Doing now", count(n, "stream"), "sent as they are"),
        (n, converted) => {
            let facts = format!("{converted} converted while it plays");
            Tile::new("Doing now", count(n, "stream"), facts)
        }
    };
    let downloads = match status.downloads {
        0 => "Nothing".to_owned(),
        n => count(n, "episode"),
    };
    let scanning = if status.scanning {
        "and scanning its library"
    } else {
        "onto the server"
    };
    let heat = match system.temp {
        _ if system.throttled => "Slowed down: too hot or underpowered",
        0.0 => "Not known on this computer",
        75.0.. => "Hot",
        _ => "Fine",
    };
    let temperature = if system.temp > 0.0 {
        format!("{:.0} °C", system.temp)
    } else {
        "—".to_owned()
    };
    let (encoder, use_of_it) = if status.encoder.is_empty() {
        ("Nothing", "ffmpeg isn't installed")
    } else {
        (status.encoder.as_str(), "for files a device can't play")
    };
    vec![
        plays,
        Tile::new("Downloading", downloads, scanning),
        Tile {
            share: Some(share(system.cpu, 100.0)),
            ..Tile::new(
                "CPU",
                format!("{:.0}%", system.cpu),
                format!("{} · load {:.2}", count(system.cores, "core"), system.load),
            )
        },
        Tile {
            share: Some(share(system.mem_used as f64, system.mem_total as f64)),
            ..Tile::new(
                "Memory",
                file_size(system.mem_used),
                format!("of {}", file_size(system.mem_total)),
            )
        },
        Tile {
            is_bad: system.throttled,
            ..Tile::new("Temperature", temperature, heat)
        },
        Tile::new(
            "Library",
            format!("{} anime", status.anime),
            format!(
                "{} · {}",
                count(status.files, "episode"),
                file_size(status.size)
            ),
        ),
        Tile::new("Converts with", encoder.to_owned(), use_of_it),
    ]
}
