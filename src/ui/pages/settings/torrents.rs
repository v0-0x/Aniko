//! The torrent client, searching for torrents, and downloading them by themselves.

use egui::{ComboBox, DragValue};
use lucide_icons::Icon;

use super::{committed_field, setting, toggle};
use crate::settings::{Settings, TorrentClientConfig, TorrentClientKind};
use crate::torrents;
use crate::ui::cx::Cx;
use crate::ui::widgets::{Look, button, choices, heading, muted};
use crate::util::Result;

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
    let help = "The program that downloads torrents. Sabiko talks to its web interface.";
    setting(ui, "Torrent client", help, |ui| {
        let clients = [
            (TorrentClientKind::None, "None"),
            (TorrentClientKind::Transmission, "Transmission"),
            (TorrentClientKind::Qbittorrent, "qBittorrent"),
        ];
        choices(ui, &mut settings.torrent.default_client, &clients);
    });
    match settings.torrent.default_client {
        TorrentClientKind::Qbittorrent => client(ui, cx, &mut settings.qbittorrent, true),
        TorrentClientKind::Transmission => client(ui, cx, &mut settings.transmission, false),
        TorrentClientKind::None => {
            muted(ui, "Torrents can still be played without one.");
        }
    }

    ui.add_space(16.0);
    heading(ui, "Searching", None);
    let torrent = &mut settings.torrent;
    let providers = torrents::providers(cx.backend);
    let help = "Extensions can add more.";
    setting(ui, "Search with", help, |ui| {
        let chosen = providers
            .iter()
            .find(|(id, _)| *id == torrent.default_provider);
        ComboBox::from_id_salt("torrent-provider")
            .selected_text(chosen.map_or("All providers", |(_, name)| name))
            .show_ui(ui, |ui| {
                let all = torrents::ALL.to_owned();
                ui.selectable_value(&mut torrent.default_provider, all, "All providers");
                for (id, name) in &providers {
                    ui.selectable_value(&mut torrent.default_provider, id.clone(), name);
                }
            });
    });
    setting(ui, "Resolution", "", |ui| {
        let resolutions = [
            ("any", "Any"),
            ("480", "480p"),
            ("720", "720p"),
            ("1080", "1080p"),
            ("2160", "2160p"),
        ]
        .map(|(resolution, name)| (resolution.to_owned(), name));
        choices(ui, &mut torrent.preferred_resolution, &resolutions);
    });

    ui.add_space(16.0);
    heading(ui, "Downloading", None);
    let help = "In the library, next to its other episodes when there are some.";
    toggle(
        ui,
        "A folder for each anime",
        help,
        &mut torrent.create_subfolder,
    );
    let help = "How many are downloading, next to Torrents.";
    toggle(ui, "Show the number", help, &mut torrent.show_active_count);
    let help = "Downloads new episodes by the rules on its page.";
    toggle(ui, "Auto downloader", help, &mut torrent.auto_downloader);
    setting(ui, "Check every", "", |ui| {
        ui.label("minutes");
        ui.add(DragValue::new(&mut torrent.auto_download_minutes).range(5..=1440));
    });
}

fn client(ui: &mut egui::Ui, cx: &Cx<'_>, config: &mut TorrentClientConfig, has_category: bool) {
    const WIDTH: f32 = 260.0;
    setting(ui, "Address", "Of its web interface, and its port.", |ui| {
        ui.add(DragValue::new(&mut config.port).update_while_editing(false));
        committed_field(
            ui,
            "client-host",
            &mut config.host,
            "127.0.0.1",
            200.0,
            false,
        );
    });
    setting(ui, "User name", "", |ui| {
        committed_field(ui, "client-user", &mut config.username, "", WIDTH, false);
    });
    setting(ui, "Password", "", |ui| {
        committed_field(ui, "client-password", &mut config.password, "", WIDTH, true);
    });
    toggle(ui, "Use HTTPS", "", &mut config.use_https);
    let help = "The command that starts it when it isn't running.";
    setting(ui, "Starts with", help, |ui| {
        committed_field(
            ui,
            "client-command",
            &mut config.executable,
            "",
            WIDTH,
            false,
        );
    });
    setting(ui, "Tags", "For what Sabiko adds, with commas.", |ui| {
        committed_field(ui, "client-tags", &mut config.tags, "", WIDTH, false);
    });
    if has_category {
        setting(ui, "Category", "", |ui| {
            committed_field(
                ui,
                "client-category",
                &mut config.category,
                "",
                WIDTH,
                false,
            );
        });
    }
    if button(ui, Look::Word, Some(Icon::PlugZap), "Try the connection").clicked() {
        cx.backend.attempt(|b| -> Result<()> {
            let version = b.torrents.client(&b.settings())?.version()?;
            let text = format!("Connected, version {version}");
            b.notify(crate::backend::NoticeKind::Success, text);
            Ok(())
        });
    }
}
