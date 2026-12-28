//! Aniko in browsers: who can open it, and where.

use std::time::{Duration, Instant};

use egui::{
    Color32, CornerRadius, CursorIcon, OpenUrl, Pos2, Rect, Response, Role, Sense, Ui, UiBuilder,
    Vec2, WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;
use qrcodegen::{QrCode, QrCodeEcc};

use super::fields::{Typed, number};
use super::looking;
use super::rows::{Row, careful, note, paragraph, setting, setting_below, toggle};
use crate::backend::NoticeKind;
use crate::server::home;
use crate::settings::{ServerSettings, Settings};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Hint, Look, Size, paint_icon, switch};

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
}

impl NetworkSection {
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx<'_>, settings: &mut Settings) {
        let about = "Connections from the internet are always refused.";
        looking::group(ui, "Web UI & network", about, |ui| {
            self.page(ui, cx, &mut settings.server);
            let help = "Nothing goes to the internet: Aniko uses what it has here (your list, downloads, covers seen) and list changes wait. Other devices at home still work.";
            let row = Row::new("Offline mode").help(help);
            row.words("internet no connection plane").beside(ui, |ui| {
                switch(ui, &mut settings.offline);
            });
            let help = "Changes at once. No restart needed.";
            setting(ui, "Port", help, |ui| {
                let mut port = u32::from(settings.server.port);
                number(ui, &mut port, 1024..=65535, 112.0);
                settings.server.port = u16::try_from(port).unwrap_or(settings.server.port);
            });
            if let Some(trouble) = cx.backend.server.trouble() {
                note(ui, &trouble, careful(Theme::of(ui.ctx())));
            }
        });
    }

    fn page(&mut self, ui: &mut Ui, cx: &Cx<'_>, server: &mut ServerSettings) {
        let here = format!("http://127.0.0.1:{}", server.port);
        let help = format!("Open Aniko in a browser at {here}");
        setting(ui, "Web UI", &help, |ui| {
            if switch(ui, &mut server.web_ui).changed() && !server.web_ui {
                server.allow_lan = false;
            }
            let open = Button::new("Open").look(Look::Quiet).size(Size::Small);
            let is_there = server.web_ui && cx.backend.server.address().is_some();
            if is_there && open.show(ui).clicked() {
                ui.ctx().open_url(OpenUrl::new_tab(&here));
            }
        });
        let help = "Open Aniko in a browser on phones, TVs and other computers at home.";
        let allows = &mut server.allow_lan;
        if toggle(ui, "Allow devices on my network", help, allows) && server.allow_lan {
            server.web_ui = true;
        }
        if server.allow_lan {
            self.near(ui, cx, server.port);
        }
        if server.web_ui {
            let help = "Asked once per browser, on this computer too.";
            setting_below(ui, "Network password", help, |ui| {
                let field = Typed::new("Leave empty for no password");
                field.secret(ui, &mut server.password);
            });
        }
    }

    /// What it takes for other devices to open the page.
    fn near(&mut self, ui: &mut Ui, cx: &Cx<'_>, port: u16) {
        let asks = if cfg!(windows) {
            "If Windows asks whether Aniko may use private networks, allow it."
        } else if cfg!(target_os = "macos") {
            "If macOS asks whether Aniko may find devices on your network, or accept connections, allow it."
        } else {
            ""
        };
        if !asks.is_empty() {
            note(ui, asks, Theme::of(ui.ctx()).faint);
        }
        self.addresses(ui, cx, port);
    }

    /// What to type on another device, or to point a phone's camera at.
    fn addresses(&mut self, ui: &mut Ui, cx: &Cx<'_>, port: u16) {
        let is_known = |found: &Found| found.port == port && found.at.elapsed() < LOOK_EVERY;
        if !self.found.as_ref().is_some_and(is_known) {
            self.found = Some(Found::look(port));
        }
        let Some(found) = &self.found else { return };
        if !looking::shows(
            ui,
            &["On your other devices, open address phone tv qr code"],
        ) {
            return;
        }
        let theme = Theme::of(ui.ctx());
        ui.add_space(14.0);
        if found.addresses.is_empty() {
            let text = "Can't find this computer's network address. Check that it's connected to your router.";
            paragraph(ui, text, theme::sans(14.0), careful(theme), 20.0);
            ui.add_space(14.0);
            return;
        }
        let whole = ui.available_rect_before_wrap();
        let code_size = found.code.as_ref().map(size_of).unwrap_or_default();
        let words = whole.with_max_x(whole.right() - code_size - 24.0);
        let builder = UiBuilder::new().id_salt("addresses").max_rect(words);
        let mut words = ui.new_child(builder);
        addresses(&mut words, cx, &found.addresses);
        let height = words.min_rect().height().max(code_size);
        let place = Rect::from_min_size(whole.min, vec2(whole.width(), height));
        if let Some(code) = &found.code {
            let at = pos2(place.right() - code_size, place.top());
            paint_code(ui, at, code);
        }
        ui.allocate_rect(place, Sense::hover());
        ui.add_space(14.0);
    }
}

/// Each to be copied with a click, and what can be in the way.
fn addresses(ui: &mut Ui, cx: &Cx<'_>, addresses: &[String]) {
    let theme = Theme::of(ui.ctx());
    let title = "On your other devices, open";
    paragraph(ui, title, theme::medium(14.0), theme.text, 20.0);
    ui.add_space(8.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(8.0);
        for address in addresses {
            if address_button(ui, address).clicked() {
                ui.copy_text(address.clone());
                cx.backend.notify(NoticeKind::Success, "Address copied");
            }
        }
    });
    ui.add_space(8.0);
    let text = "Use http://, not https://. On a Mac, Chrome, Brave and Firefox need Local Network \
                access in System Settings › Privacy & Security. A VPN on this computer can block \
                other devices.";
    paragraph(ui, text, theme::sans(12.0), theme.faint, 16.0);
}

fn address_button(ui: &mut Ui, address: &str) -> Response {
    let theme = Theme::of(ui.ctx());
    let font = theme::mono(14.0);
    let text = ui
        .painter()
        .layout_no_wrap(address.to_owned(), font, theme.text);
    let size = vec2(text.size().x + 46.0, 32.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, address));
    let is_lit = response.hovered() || response.has_focus();
    let ground = theme.ink(if is_lit { 0.12 } else { 0.05 });
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, ground);
    let at = rect.left_center() + vec2(12.0, -text.size().y / 2.0);
    painter.galley(at, text, theme.text);
    let at = rect.right_center() - vec2(19.0, 0.0);
    paint_icon(painter, at, Icon::Copy, 14.0, theme.faint);
    response
        .on_hover_cursor(CursorIcon::PointingHand)
        .hint("Copy")
}

/// How large a square of the code is, and the margin around it, of those.
const DOT: f32 = 3.0;
const MARGIN: i32 = 3;

fn size_of(code: &QrCode) -> f32 {
    (code.size() + 2 * MARGIN) as f32 * DOT
}

/// Dark on light with a margin, as cameras want it.
fn paint_code(ui: &Ui, corner: Pos2, code: &QrCode) {
    let rect = Rect::from_min_size(corner, Vec2::splat(size_of(code)));
    let painter = ui.painter();
    painter.rect_filled(rect, 6.0, Color32::WHITE);
    for y in 0..code.size() {
        for x in 0..code.size() {
            if code.get_module(x, y) {
                let at = vec2((x + MARGIN) as f32, (y + MARGIN) as f32) * DOT;
                let dot = Rect::from_min_size(rect.min + at, Vec2::splat(DOT));
                painter.rect_filled(dot, CornerRadius::ZERO, Color32::BLACK);
            }
        }
    }
}
