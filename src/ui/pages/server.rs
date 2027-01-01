//! The servers this computer uses: whether they're on, and how they do.

use egui::text::LayoutJob;
use egui::{Align2, Color32, Rect, Sense, TextFormat, Ui, vec2};
use lucide_icons::Icon;

use super::content;
use crate::jobs::Fetch;
use crate::share::{Hub, Status, Tile, size};
use crate::ui::charts::{card, in_columns, is_wide};
use crate::ui::cx::{Cx, Page, Route, Section};
use crate::ui::theme::{self, Theme, rgb};
use crate::ui::widgets::{empty, page_title, paint_icon, paint_in_line, spinner, words};

/// How often it's asked again, in seconds.
const AGAIN: f64 = 5.0;
/// Between a card's edge and what's in it.
const INSET: f32 = 17.0;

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
            let theme = Theme::of(ui.ctx());
            ui.spacing_mut().item_spacing.y = 0.0;
            page_title(ui, "Server");
            ui.add_space(-2.0);
            let about = "The server this device uses.";
            words(ui, about, theme::sans(14.0), theme.muted, 20.0);
            let Some(hubs) = self.hubs.get() else {
                ui.add_space(72.0);
                ui.vertical_centered(|ui| spinner(ui, 20.0));
                return;
            };
            if hubs.is_empty() {
                ui.add_space(32.0);
                nothing(ui, cx);
            }
            for hub in hubs {
                ui.add_space(32.0);
                ui.push_id(&hub.id, |ui| show_hub(ui, hub));
            }
        });
    }
}

fn nothing(ui: &mut Ui, cx: &mut Cx<'_>) {
    empty(ui, Icon::Server, "No server yet", "");
    let theme = Theme::of(ui.ctx());
    let mut job = LayoutJob::default();
    let plain = TextFormat::simple(theme::sans(14.0), theme.muted);
    let underlined = TextFormat {
        underline: egui::Stroke::new(1.0, theme.text),
        ..TextFormat::simple(theme::sans(14.0), theme.text)
    };
    job.append("Add a mediaserver in ", 0.0, plain.clone());
    job.append("Settings › Devices & network", 0.0, underlined);
    job.append(".", 0.0, plain);
    let label = egui::Label::new(job).sense(Sense::click());
    let response = ui.vertical_centered(|ui| ui.add(label)).inner;
    if response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        cx.open(Route::SettingsAt(Section::Devices));
    }
}

fn show_hub(ui: &mut Ui, hub: &Hub) {
    let theme = Theme::of(ui.ctx());
    let status = hub.status.as_ref();
    show_name(ui, hub);
    ui.add_space(16.0);
    let Some(status) = status else {
        let why = if hub.is_online {
            "It doesn't say how it's doing: it may need an update."
        } else {
            "It didn't answer."
        };
        words(ui, why, theme::sans(14.0), theme.muted, 20.0);
        return;
    };
    // Those of a row are as high as the highest of them.
    let tiles = status.tiles();
    let columns = if is_wide(ui) { 4 } else { 2 };
    for (index, row) in tiles.chunks(columns).enumerate() {
        if index > 0 {
            ui.add_space(12.0);
        }
        let has_share = row.iter().any(|tile| tile.share.is_some());
        let height = if has_share { 133.0 } else { 115.0 };
        in_columns(ui, row.len(), height, |ui, index, rect| {
            show_tile(ui, &row[index], rect);
        });
    }
    show_disks(ui, status);
}

/// A server's name, whether it's on and what it is, in a row.
fn show_name(ui: &mut Ui, hub: &Hub) {
    const GAP: f32 = 12.0;
    let theme = Theme::of(ui.ctx());
    let status = hub.status.as_ref();
    let name = status.map(|s| s.name.as_str()).filter(|n| !n.is_empty());
    let (dot, state, color) = if hub.is_online {
        (rgb(0x00_d4_92), "Online", theme.good())
    } else {
        (theme.ink(0.2), "Off or away", theme.muted)
    };
    let size = vec2(ui.available_width(), 28.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let middle = rect.left_center();
    painter.circle_filled(middle + vec2(4.0, 0.0), 4.0, dot);
    let mut left = rect.left() + 8.0 + GAP;
    let mut word = |text: &str, font, color| {
        let at = egui::pos2(left, middle.y);
        let rect = painter.text(at, Align2::LEFT_CENTER, text, font, color);
        left = rect.right() + GAP;
    };
    word(name.unwrap_or(&hub.name), theme::bold(20.0), theme.text);
    word(state, theme::medium(12.0), color);
    if let Some(status) = status {
        let version = format!("mediaserver {}", status.version);
        word(&version, theme::sans(14.0), theme.muted);
        word(&status.about(), theme::sans(14.0), theme.faint);
    }
}

fn icon_of(tile: &Tile) -> Icon {
    match tile.name {
        "Doing now" => Icon::MonitorPlay,
        "Downloading" => Icon::ArrowDownToLine,
        "Memory" => Icon::MemoryStick,
        "Temperature" => Icon::Thermometer,
        "Library" => Icon::LibraryBig,
        _ => Icon::Cpu,
    }
}

fn show_tile(ui: &Ui, tile: &Tile, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    card(ui, rect);
    let rect = rect.shrink(INSET);
    let (painter, width) = (ui.painter(), rect.width());
    let center = rect.min + vec2(8.0, 9.0);
    paint_icon(painter, center, icon_of(tile), 16.0, theme.muted);
    let line = |at, height, text: &str, font, color, width| {
        paint_in_line(painter, at, height, text, font, color, width);
    };
    let at = rect.min + vec2(24.0, 0.0);
    let font = theme::medium(12.0);
    line(at, 18.0, tile.name, font, theme.muted, width - 24.0);
    let at = rect.min + vec2(0.0, 26.0);
    let font = theme::bold(24.0);
    line(at, 32.0, &tile.value, font, theme.text, width);
    let at = rect.min + vec2(0.0, 62.0);
    let color = if tile.is_bad {
        theme.warning()
    } else {
        theme.muted
    };
    line(at, 18.75, &tile.facts, theme::sans(12.5), color, width);
    if let Some(share) = tile.share {
        let at = rect.min + vec2(0.0, 88.75);
        meter(ui, Rect::from_min_size(at, vec2(width, 6.0)), share);
    }
}

/// How full something is: its color says when that's nearly all of it.
fn meter(ui: &Ui, rect: Rect, share: f32) {
    const FULL: Color32 = rgb(0xf0_61_6d);
    const NEARLY: Color32 = rgb(0xf5_b9_42);
    let color = match share {
        0.9.. => FULL,
        0.75.. => NEARLY,
        _ => Theme::of(ui.ctx()).accent,
    };
    let painter = ui.painter();
    painter.rect_filled(rect, 3.0, color.gamma_multiply(0.2));
    let used = rect.with_max_x(rect.left() + rect.width() * share.clamp(0.0, 1.0));
    painter.rect_filled(used, 3.0, color);
}

fn show_disks(ui: &mut Ui, status: &Status) {
    const HEAD: f32 = 32.0;
    const DISK: f32 = 32.0;
    const GAP: f32 = 16.0;
    let theme = Theme::of(ui.ctx());
    let disks = status.system.disks.as_deref().unwrap_or_default();
    if disks.is_empty() {
        return;
    }
    ui.add_space(16.0);
    let height = 2.0 * INSET + HEAD + disks.len() as f32 * (DISK + GAP) - GAP;
    let size_of_all = vec2(ui.available_width(), height);
    let (rect, _) = ui.allocate_exact_size(size_of_all, Sense::hover());
    card(ui, rect);
    let rect = rect.shrink(INSET);
    let (painter, font) = (ui.painter(), theme::sans(14.0));
    let center = rect.min + vec2(8.0, 10.0);
    paint_icon(painter, center, Icon::HardDrive, 16.0, theme.muted);
    let line = |at, text: &str, font, color, width| {
        paint_in_line(painter, at, 20.0, text, font, color, width)
    };
    let at = rect.min + vec2(24.0, 0.0);
    line(at, "Storage", theme::medium(14.0), theme.text, 200.0);
    for (index, disk) in disks.iter().enumerate() {
        let top = rect.top() + HEAD + index as f32 * (DISK + GAP);
        let row = rect.with_min_y(top);
        let free = format!("{} free", size(disk.free));
        let of = format!(" of {}", size(disk.total));
        let end = egui::pos2(row.right(), top + 10.0);
        let of = painter.text(end, Align2::RIGHT_CENTER, of, font.clone(), theme.faint);
        let end = egui::pos2(of.left(), top + 10.0);
        let free = painter.text(end, Align2::RIGHT_CENTER, free, font.clone(), theme.text);
        let room = free.left() - row.left() - 12.0;
        line(row.min, &disk.path, font.clone(), theme.muted, room);
        let bar = Rect::from_min_size(row.min + vec2(0.0, 26.0), vec2(row.width(), 6.0));
        meter(ui, bar, disk.used());
    }
}
