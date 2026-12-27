//! Searching for torrents, the client that downloads them, and downloading
//! them by themselves.

use egui::{Align, CursorIcon, Id, Layout, Rect, Role, Sense, Ui, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use super::fields::{Typed, number};
use super::looking::{self, turning_arrow};
use super::rows::{Row, paragraph, setting, toggle};
use crate::backend::NoticeKind;
use crate::settings::{Settings, TorrentClientConfig, TorrentClientKind};
use crate::torrents;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Size, dropdown_of, inside, paint_icon, switch};
use crate::util::Result;

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    looking::group(ui, "Torrent search", "", |ui| search(ui, cx, settings));
    let about = "Aniko connects to the client's web interface.";
    looking::group(ui, "Torrent client", about, |ui| client(ui, cx, settings));
    let torrent = &mut settings.torrent;
    looking::group(ui, "Integration", "", |ui| {
        let help = "Next to Torrents, under More.";
        let shows = &mut torrent.show_active_count;
        toggle(ui, "Show active torrent count", help, shows);
        let help = "Inside the library";
        let creates = &mut torrent.create_subfolder;
        toggle(ui, "Create a folder per anime", help, creates);
        let help = "Check RSS rules periodically";
        toggle(ui, "Auto downloader", help, &mut torrent.auto_downloader);
        setting(ui, "Check every (minutes)", "", |ui| {
            number(ui, &mut torrent.auto_download_minutes, 5..=1440, 96.0);
        });
    });
}

fn search(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let torrent = &mut settings.torrent;
    let help = "Install more from Extensions › Marketplace";
    setting(ui, "Default torrent provider", help, |ui| {
        let mut options = vec![(torrents::ALL.to_owned(), "All providers".to_owned())];
        options.extend(torrents::providers(cx.backend));
        let chosen = &mut torrent.default_provider;
        dropdown_of(ui, "provider", 224.0, chosen, &options);
    });
    setting(ui, "Preferred resolution", "", |ui| {
        let resolutions = [
            ("any", "Any"),
            ("2160", "2160p"),
            ("1080", "1080p"),
            ("720", "720p"),
            ("480", "480p"),
        ]
        .map(|(resolution, name)| (resolution.to_owned(), name));
        let chosen = &mut torrent.preferred_resolution;
        dropdown_of(ui, "resolution", 160.0, chosen, &resolutions);
    });
}

fn client(ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings) {
    let used = settings.torrent.default_client;
    let row = Row::new("Use").words("default client qbittorrent transmission");
    row.beside(ui, |ui| {
        let clients = [
            (TorrentClientKind::Qbittorrent, "qBittorrent"),
            (TorrentClientKind::Transmission, "Transmission"),
            (TorrentClientKind::None, "None"),
        ];
        let chosen = &mut settings.torrent.default_client;
        dropdown_of(ui, "client", 176.0, chosen, &clients);
    });
    // One is open at a time: at first the one that's used.
    let id = Id::unique("open torrent client");
    let open = ui.data(|d| d.get_temp::<TorrentClientKind>(id));
    let open = open.unwrap_or(match used {
        TorrentClientKind::Transmission => used,
        _ => TorrentClientKind::Qbittorrent,
    });
    for (kind, name, config) in [
        (
            TorrentClientKind::Qbittorrent,
            "qBittorrent",
            &mut settings.qbittorrent,
        ),
        (
            TorrentClientKind::Transmission,
            "Transmission",
            &mut settings.transmission,
        ),
    ] {
        let words = "host port username password address connection https tags category executable";
        if !looking::shows(ui, &[name, words]) {
            continue;
        }
        let is_open = open == kind;
        ui.push_id(name, |ui| {
            if connection_name(ui, name, is_open, used == kind) {
                let next = if is_open {
                    TorrentClientKind::None
                } else {
                    kind
                };
                ui.data_mut(|d| d.insert_temp(id, next));
            }
            if is_open {
                connection(ui, config, kind);
            }
        });
    }
    let help = "Asks the client for its version.";
    setting(ui, "Check the connection", help, |ui| {
        let test = |ui: &mut Ui| {
            let button = Button::new("Test").with(Icon::Network).size(Size::Small);
            button.show(ui).clicked()
        };
        let has_one = used != TorrentClientKind::None;
        if ui.add_enabled_ui(has_one, test).inner {
            cx.backend.attempt(|b| -> Result<()> {
                let version = b.torrents.client(&b.settings())?.version()?;
                let text = format!("Connected, version {version}");
                b.notify(NoticeKind::Success, text);
                Ok(())
            });
        }
    });
}

/// The name of a client that its connection folds under. Says whether it was
/// clicked.
fn connection_name(ui: &mut Ui, name: &str, is_open: bool, is_used: bool) -> bool {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 48.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let name = format!("{name} connection");
    response.widget_info(|| WidgetInfo::selected(Role::Button, true, is_open, &name));
    let painter = ui.painter();
    let middle = rect.left_center() + vec2(16.0, 0.0);
    let at = middle + vec2(8.0, 0.0);
    paint_icon(painter, at, Icon::HardDrive, 16.0, theme.muted);
    let name = painter.layout_no_wrap(name, theme::medium(14.0), theme.text);
    let at = middle + vec2(26.0, -name.size().y / 2.0);
    let end = at.x + name.size().x;
    painter.galley(at, name, theme.text);
    if is_used {
        let color = theme.accent_word();
        let word = painter.layout_no_wrap("In use".to_owned(), theme::medium(12.0), color);
        let at = pos2(end + 10.0, middle.y - word.size().y / 2.0);
        painter.galley(at, word, color);
    }
    let at = rect.right_center() - vec2(24.0, 0.0);
    turning_arrow(ui, &response, at, is_open);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Where a client is, and how to log in to it.
fn connection(ui: &mut Ui, config: &mut TorrentClientConfig, kind: TorrentClientKind) {
    let theme = Theme::of(ui.ctx());
    let width = ui.max_rect().x_range();
    ui.painter()
        .hline(width, ui.cursor().top() + 0.5, theme.line());
    egui::Frame::new().inner_margin(16).show(ui, |ui| {
        ui.set_width(ui.available_width());
        named(ui, "Host", "", |ui| {
            Typed::new("127.0.0.1").show(ui, &mut config.host);
        });
        ui.add_space(16.0);
        // Three beside each other, or below each other in a narrow window.
        let is_wide = ui.available_width() > 500.0;
        let gap = 16.0;
        let columns = if is_wide { 3.0 } else { 1.0 };
        let each = (ui.available_width() - (columns - 1.0) * gap) / columns;
        let mut port = u32::from(config.port);
        let start = ui.cursor().min;
        for (index, name) in ["Username", "Password", "Port"].into_iter().enumerate() {
            let index = index as f32;
            let place = if is_wide {
                vec2(index * (each + gap), 0.0)
            } else {
                vec2(0.0, index * (62.0 + gap))
            };
            let place = Rect::from_min_size(start + place, vec2(each, 62.0));
            inside(ui, name, place, |ui| {
                named(ui, name, "", |ui| match name {
                    "Username" => {
                        Typed::new("").show(ui, &mut config.username);
                    }
                    "Password" => {
                        Typed::new("").secret(ui, &mut config.password);
                    }
                    _ => number(ui, &mut port, 1..=65535, each),
                });
            });
            ui.allocate_rect(place, Sense::hover());
        }
        config.port = u16::try_from(port).unwrap_or(config.port);
        ui.add_space(16.0);
        let hint = match kind {
            TorrentClientKind::Transmission => "/usr/bin/transmission-gtk",
            _ => "/usr/bin/qbittorrent",
        };
        named(ui, "Executable", "", |ui| {
            Typed::new(hint).show(ui, &mut config.executable);
        });
        ui.add_space(16.0);
        let help = "Comma separated, like aniko,anime";
        named(ui, "Tags", help, |ui| {
            Typed::new("").show(ui, &mut config.tags);
        });
        ui.add_space(16.0);
        if kind == TorrentClientKind::Qbittorrent {
            named(ui, "Category", "", |ui| {
                Typed::new("").show(ui, &mut config.category);
            });
            ui.add_space(16.0);
        }
        let size = vec2(ui.available_width(), 20.0);
        let layout = Layout::left_to_right(Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            switch(ui, &mut config.use_https);
            ui.label("Use HTTPS");
        });
    });
}

/// A field below what it's called.
fn named(ui: &mut Ui, name: &str, help: &str, add: impl FnOnce(&mut Ui)) {
    let theme = Theme::of(ui.ctx());
    ui.push_id(name, |ui| {
        paragraph(ui, name, theme::medium(14.0), theme.text, 20.0);
        ui.add_space(6.0);
        add(ui);
        if !help.is_empty() {
            ui.add_space(6.0);
            paragraph(ui, help, theme::sans(12.0), theme.faint, 16.0);
        }
    });
}
