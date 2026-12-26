//! Sabiko's page in browsers, who can open it, and how videos are converted
//! for them.

use std::time::{Duration, Instant};

use egui::{Color32, CornerRadius, OpenUrl, Rect, Sense, pos2, vec2};
use lucide_icons::Icon;
use qrcodegen::{QrCode, QrCodeEcc};

use super::{committed_field, looking, setting};
use crate::jobs::Task;
use crate::server::home;
use crate::server::transcode::{self, Programs};
use crate::settings::{HwAccel, ServerSettings, Settings, TranscodeMode, TranscodeSettings};
use crate::ui::cx::Cx;
use crate::ui::widgets::{Look, badge_word, button, choices, dropdown, muted, switch};

/// How often this computer's addresses are looked up while they're shown.
const LOOK_EVERY: Duration = Duration::from_secs(10);

/// Where the page is found.
struct Found {
    at: Instant,
    port: u16,
    addresses: Vec<String>,
    /// For a phone's camera: the first address.
    code: Option<QrCode>,
}

impl Found {
    fn look(port: u16) -> Self {
        let addresses = home::addresses(port);
        let code = addresses.first().and_then(|address| {
            // Only a text that's far too long has none.
            QrCode::encode_text(address, QrCodeEcc::Medium).ok()
        });
        Self {
            at: Instant::now(),
            port,
            addresses,
            code,
        }
    }
}

#[derive(Default)]
pub struct NetworkSection {
    found: Option<Found>,
    programs: Programs,
    /// Where the programs were looked for.
    looked_in: Option<(String, String)>,
    looking: Option<Task<Programs>>,
}

impl NetworkSection {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, settings: &mut Settings) {
        self.page(ui, cx, &mut settings.server);
        self.converting(ui, cx, &mut settings.transcode);
    }

    fn page(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, server: &mut ServerSettings) {
        let here = format!("http://127.0.0.1:{}", server.port);
        let help = format!("Sabiko in a browser, on this computer at {here}.");
        setting(ui, "Web page", &help, |ui| {
            if switch(ui, &mut server.web_ui).changed() && !server.web_ui {
                server.allow_lan = false;
            }
            if cx.backend.server.address().is_some()
                && button(ui, Look::Word, Some(Icon::ExternalLink), "Open").clicked()
            {
                ui.ctx().open_url(OpenUrl::new_tab(&here));
            }
        });
        let help = "Phones, TVs and other computers at home can open it. The internet can't.";
        setting(ui, "Allow devices on my network", help, |ui| {
            if switch(ui, &mut server.allow_lan).changed() && server.allow_lan {
                server.web_ui = true;
            }
        });
        if server.allow_lan {
            if cfg!(windows) {
                looking::note(
                    ui,
                    "If Windows asks whether Sabiko may use private networks, allow it.",
                );
            } else if cfg!(target_os = "macos") {
                looking::note(
                    ui,
                    "If macOS asks whether Sabiko may find devices on your network, or accept connections, allow it.",
                );
            }
            self.addresses(ui, server.port);
            let help = "Asked once per device. Not needed on this computer.";
            setting(ui, "Network password", help, |ui| {
                let password = &mut server.password;
                committed_field(ui, "network-password", password, "None", 220.0, true);
            });
        }
        setting(ui, "Port", "The page moves there at once.", |ui| {
            let mut port = server.port.to_string();
            committed_field(ui, "network-port", &mut port, "43311", 90.0, false);
            if let Ok(port @ 1024..) = port.trim().parse() {
                server.port = port;
            }
        });
        if let Some(trouble) = cx.backend.server.trouble() {
            looking::note(ui, &trouble);
        }
    }

    /// What to type on another device, or to point a phone's camera at.
    fn addresses(&mut self, ui: &mut egui::Ui, port: u16) {
        if !looking::shows(ui, "addresses devices phone tv qr code") {
            return;
        }
        let is_known = |found: &Found| found.port == port && found.at.elapsed() < LOOK_EVERY;
        if !self.found.as_ref().is_some_and(is_known) {
            self.found = Some(Found::look(port));
        }
        let Some(found) = &self.found else { return };
        if found.addresses.is_empty() {
            muted(
                ui,
                "This computer isn't on a network. Connect it to your Wi-Fi or router.",
            );
            ui.add_space(14.0);
            return;
        }
        ui.horizontal(|ui| {
            if let Some(code) = &found.code {
                paint_code(ui, code);
                ui.add_space(16.0);
            }
            ui.vertical(|ui| {
                for address in &found.addresses {
                    ui.horizontal(|ui| {
                        ui.label(address);
                        if button(ui, Look::Word, Some(Icon::Copy), "Copy").clicked() {
                            ui.copy_text(address.clone());
                        }
                    });
                }
                muted(
                    ui,
                    "Type one with http://, not https://. On a Mac, browsers need Local Network \
                     access in the system's settings. A VPN on this computer can block other \
                     devices.",
                );
            });
        });
        ui.add_space(18.0);
    }

    fn converting(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, transcode: &mut TranscodeSettings) {
        looking::part(ui, "Converting videos");
        self.look_for_programs(cx, transcode);
        let help = "What a browser or a TV can't play is converted by ffmpeg while it plays.";
        setting(ui, "ffmpeg", help, |ui| {
            for (name, version) in [
                ("ffprobe", &self.programs.ffprobe),
                ("ffmpeg", &self.programs.ffmpeg),
            ] {
                if self.looking.is_none() {
                    badge_word(ui, version.is_some());
                }
                let version = version.as_deref().unwrap_or_default();
                muted(ui, format!("{name} {version}").trim_end());
                ui.add_space(8.0);
            }
        });
        setting(ui, "Convert", "", |ui| {
            let modes = [
                (TranscodeMode::Transcode, "Always"),
                (TranscodeMode::Direct, "Never"),
                (TranscodeMode::Auto, "When needed"),
            ];
            choices(ui, &mut transcode.mode, &modes);
        });
        let help = "Your graphics card converts it, if it can. It's faster and quieter.";
        setting(ui, "Hardware acceleration", help, |ui| {
            let kinds = [
                (HwAccel::Off, "None (processor)"),
                (HwAccel::Vaapi, "VA-API (AMD, Intel)"),
                (HwAccel::Nvenc, "NVENC (Nvidia)"),
                (HwAccel::Qsv, "Quick Sync (Intel)"),
                (HwAccel::Amf, "AMF (AMD)"),
                (HwAccel::Videotoolbox, "VideoToolbox"),
                (HwAccel::V4l2m2m, "V4L2 (Raspberry Pi)"),
            ];
            let chosen = transcode.hw_accel;
            let kinds = kinds.into_iter();
            let kinds: Vec<_> = kinds
                .filter(|(kind, _)| kind.is_here() || *kind == chosen)
                .collect();
            dropdown(ui, "hardware", &mut transcode.hw_accel, &kinds);
        });
        if transcode.hw_accel == HwAccel::Vaapi {
            setting(ui, "VA-API device", "", |ui| {
                let node = &mut transcode.vaapi_node;
                committed_field(ui, "vaapi", node, "/dev/dri/renderD128", 220.0, false);
            });
        }
        let help = "The faster, the less the processor has to do, and the larger the video.";
        setting(ui, "Speed", help, |ui| {
            let presets = TranscodeSettings::PRESETS.map(|name| (name.to_owned(), name));
            dropdown(ui, "preset", &mut transcode.preset, &presets);
        });
        for (name, path) in [
            ("ffmpeg", &mut transcode.ffmpeg_path),
            ("ffprobe", &mut transcode.ffprobe_path),
        ] {
            setting(ui, &format!("Path of {name}"), "", |ui| {
                committed_field(ui, name, path, name, 260.0, false);
            });
        }
    }

    fn look_for_programs(&mut self, cx: &Cx<'_>, settings: &TranscodeSettings) {
        let paths = (settings.ffmpeg_path.clone(), settings.ffprobe_path.clone());
        if self.looked_in.as_ref() != Some(&paths) {
            self.looked_in = Some(paths);
            let settings = settings.clone();
            self.looking = Some(cx.backend.run(move |_| transcode::programs(&settings)));
        }
        if let Some(programs) = self.looking.as_ref().and_then(Task::take) {
            self.programs = programs;
            self.looking = None;
        }
    }
}

/// Dark on light with a margin, as cameras want it.
fn paint_code(ui: &mut egui::Ui, code: &QrCode) {
    const DOT: f32 = 4.0;
    const MARGIN: i32 = 3;
    let side = (code.size() + 2 * MARGIN) as f32 * DOT;
    let (rect, _) = ui.allocate_exact_size(vec2(side, side), Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, Color32::WHITE);
    for y in 0..code.size() {
        for x in 0..code.size() {
            if code.get_module(x, y) {
                let at = vec2((x + MARGIN) as f32, (y + MARGIN) as f32) * DOT;
                let from = rect.min + at;
                let dot = Rect::from_min_max(from, pos2(from.x + DOT, from.y + DOT));
                painter.rect_filled(dot, CornerRadius::ZERO, Color32::BLACK);
            }
        }
    }
}
