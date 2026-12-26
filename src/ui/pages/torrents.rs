//! The torrent client's torrents.

use std::sync::Arc;
use std::time::Duration;

use egui::{Popup, Rect, vec2};
use lucide_icons::Icon;

use super::content;
use crate::backend::Backend;
use crate::jobs::Task;
use crate::settings::TorrentClientKind;
use crate::torrents::client::{ClientError, State, Torrent, TorrentClient};
use crate::torrents::{self};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{BAD, Theme};
use crate::ui::widgets::{
    Look, button, dialog, empty, icon_button, line, list_row, loading, menu_item, muted,
    name_and_facts, page_title, progress_line, rows, tabs, text_field,
};
use crate::util::Result;
use crate::util::format::{countdown, file_size, speed};

/// How often the client is asked, in seconds.
const EVERY: f64 = 2.0;

/// What the client answered: its version and torrents.
type Answer = std::result::Result<(String, Vec<Torrent>), ClientError>;

#[derive(Default, Clone, Copy, PartialEq)]
enum Filter {
    #[default]
    All,
    Active,
    Done,
}

#[derive(Default)]
pub struct TorrentsPage {
    asking: Option<Task<Answer>>,
    ask_at: f64,
    answer: Option<Answer>,
    filter: Filter,
    /// Something the client was asked to do.
    acting: Option<Task<bool>>,
    /// The link being added, while its dialog is open.
    adding: Option<String>,
    /// To be removed with its files, once that's confirmed.
    removing: Option<Torrent>,
}

impl TorrentsPage {
    fn update(&mut self, ui: &egui::Ui, cx: &Cx<'_>) {
        let now = ui.input(|i| i.time);
        if self.acting.as_ref().and_then(Task::take).is_some() {
            self.acting = None;
            self.ask_at = now;
        }
        if let Some(answer) = self.asking.as_ref().and_then(Task::take) {
            self.asking = None;
            self.answer = Some(answer);
            self.ask_at = now + EVERY;
        }
        if self.asking.is_none() {
            if now >= self.ask_at {
                self.asking = Some(cx.backend.run(ask));
            } else {
                let left = Duration::from_secs_f64(self.ask_at - now);
                ui.ctx().request_repaint_after(left);
            }
        }
    }

    /// Has the client do something, and then asks it how things are.
    fn act(
        &mut self,
        cx: &Cx<'_>,
        act: impl FnOnce(&dyn TorrentClient) -> std::result::Result<(), ClientError> + Send + 'static,
    ) {
        let act = move |b: &Arc<Backend>| -> Result<()> {
            let client = b.torrents.client(&b.settings())?;
            Ok(act(client.as_ref())?)
        };
        self.acting = Some(cx.backend.attempt(act));
    }
}

fn ask(backend: &Arc<Backend>) -> Answer {
    let client = backend.torrents.client(&backend.settings());
    let client = client.map_err(|e| ClientError::Other(e.0))?;
    Ok((client.version()?, client.list()?))
}

impl Page for TorrentsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let host = cx.backend.sharing.download_host_name(cx.backend);
        let host = host.map(|host| format!("The torrent client on {host}"));
        let client = match cx.settings.torrent.default_client {
            _ if host.is_some() => host.as_deref().unwrap_or_default(),
            TorrentClientKind::Qbittorrent => "qBittorrent",
            TorrentClientKind::Transmission => "Transmission",
            TorrentClientKind::None => {
                return content(ui, |ui| {
                    page_title(ui, "Torrents");
                    let text = "Sabiko works with qBittorrent and Transmission.";
                    empty(ui, Icon::Magnet, "Connect a torrent client", text);
                    settings_button(ui, cx);
                });
            }
        };
        self.update(ui, cx);
        content(ui, |ui| {
            page_title(ui, "Torrents");
            match self.answer.clone() {
                None => loading(ui),
                Some(Ok((version, torrents))) => {
                    self.connected(ui, cx, &format!("{client} {version}"), &torrents);
                }
                Some(Err(e)) => self.not_connected(ui, cx, client, &e),
            }
        });
        self.add_dialog(ui, cx);
        self.remove_dialog(ui, cx);
    }
}

fn settings_button(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    ui.vertical_centered(|ui| {
        if button(ui, Look::Word, Some(Icon::Settings), "Settings").clicked() {
            cx.open(Route::Settings);
        }
    });
}

impl TorrentsPage {
    fn not_connected(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, client: &str, e: &ClientError) {
        let title = match e {
            ClientError::Unreachable(_) => format!("{client} isn't answering"),
            ClientError::Refused(_) => format!("{client} needs a login"),
            ClientError::Other(_) => format!("Something is wrong with {client}"),
        };
        empty(ui, Icon::TriangleAlert, &title, &e.to_string());
        if matches!(e, ClientError::Unreachable(_)) {
            ui.vertical_centered(|ui| {
                if self.acting.is_some() {
                    ui.spinner();
                } else if button(ui, Look::Filled, Some(Icon::Power), "Start it").clicked() {
                    let start = |b: &Arc<Backend>| torrents::start_client(b);
                    self.acting = Some(cx.backend.attempt(start));
                }
            });
        }
        settings_button(ui, cx);
    }

    fn connected(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, client: &str, torrents: &[Torrent]) {
        let down = torrents.iter().map(|t| t.down_speed).sum();
        let up = torrents.iter().map(|t| t.up_speed).sum();
        muted(
            ui,
            format!("{client} · ↓ {} · ↑ {}", speed(down), speed(up)),
        );
        ui.add_space(10.0);
        if button(ui, Look::Filled, Some(Icon::Plus), "Add a magnet link").clicked() {
            self.adding = Some(String::new());
        }
        ui.add_space(14.0);
        let filters = [
            (Filter::All, "All", Some(torrents.len())),
            (Filter::Active, "Active", None),
            (Filter::Done, "Done", None),
        ];
        tabs(ui, &mut self.filter, &filters);
        let is_shown = |t: &&Torrent| match self.filter {
            Filter::All => true,
            Filter::Active => t.state.is_active() || t.state == State::Checking,
            Filter::Done => t.progress >= 1.0,
        };
        let shown: Vec<_> = torrents.iter().filter(is_shown).collect();
        if shown.is_empty() {
            let text = "Find some on an anime's Torrents tab.";
            return empty(ui, Icon::Magnet, "No torrents", text);
        }
        rows(ui, |ui| {
            for torrent in shown {
                ui.push_id(&torrent.hash, |ui| self.row(ui, cx, torrent));
            }
        });
    }

    fn row(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, torrent: &Torrent) {
        let theme = Theme::of(ui.ctx());
        let hash = torrent.hash.clone();
        let is_paused = torrent.state.is_paused();
        let mut toggles = false;
        let (row, rect) = list_row(ui, 84.0, 88.0, |ui| {
            let more = icon_button(ui, Icon::Ellipsis, "More");
            Popup::menu(&more).show(|ui| self.menu(ui, cx, torrent));
            let (symbol, label) = if is_paused {
                (Icon::Play, "Go on")
            } else {
                (Icon::Pause, "Pause")
            };
            toggles = icon_button(ui, symbol, label).clicked();
        });
        if toggles && is_paused {
            self.act(cx, move |client| client.resume(&hash));
        } else if toggles {
            self.act(cx, move |client| client.pause(&hash));
        }
        let color = match torrent.state {
            State::Error => BAD,
            _ => theme.muted,
        };
        let text = rect.translate(vec2(0.0, -8.0));
        name_and_facts(ui, text, &torrent.name, &facts(torrent), color);
        let at = rect.left_bottom() - vec2(0.0, 18.0);
        let line = Rect::from_min_size(at, vec2(rect.width(), 3.0));
        progress_line(ui.painter(), line, torrent.progress);
        Popup::context_menu(&row).show(|ui| self.menu(ui, cx, torrent));
    }

    fn menu(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, torrent: &Torrent) {
        let is_here = cx.settings.sharing.download_to.is_empty();
        if is_here && menu_item(ui, Icon::FolderOpen, "Open its folder") {
            let path = torrent.path.clone();
            cx.backend.attempt(move |_| torrents::open_folder(&path));
        }
        if menu_item(ui, Icon::X, "Remove, and keep its files") {
            let hash = torrent.hash.clone();
            self.act(cx, move |client| client.remove(&hash, false));
        }
        if menu_item(ui, Icon::Trash2, "Remove with its files…") {
            self.removing = Some(torrent.clone());
        }
    }

    fn add_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>) {
        let Some(link) = &mut self.adding else {
            return;
        };
        let mut is_done = false;
        let title = "Add a torrent";
        let response = dialog(ui.ctx(), "add torrent", title, 460.0, |ui| {
            muted(
                ui,
                "A magnet link, or the address of a .torrent file. It goes to your library.",
            );
            let field = text_field(ui, link, "magnet:?xt=urn:btih:…", 440.0);
            field.request_focus();
            ui.add_space(10.0);
            let has_link = !link.trim().is_empty();
            let add = |ui: &mut egui::Ui| button(ui, Look::Filled, Some(Icon::Plus), "Add");
            let is_entered = has_link && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if ui.add_enabled_ui(has_link, add).inner.clicked() || is_entered {
                let link = link.clone();
                let add = move |b: &Arc<Backend>| torrents::add_link(b, &link);
                self.acting = Some(cx.backend.attempt(add));
                is_done = true;
            }
        });
        if response.should_close() || is_done {
            self.adding = None;
        }
    }

    fn remove_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>) {
        let Some(torrent) = self.removing.clone() else {
            return;
        };
        let mut is_done = false;
        let title = "Remove it with its files?";
        let response = dialog(ui.ctx(), "remove torrent", title, 440.0, |ui| {
            muted(
                ui,
                format!("What was downloaded of {} is deleted.", torrent.name),
            );
            ui.add_space(10.0);
            line(ui, |ui| {
                if button(ui, Look::Filled, Some(Icon::Trash2), "Delete").clicked() {
                    let hash = torrent.hash.clone();
                    self.act(cx, move |client| client.remove(&hash, true));
                    is_done = true;
                }
                is_done |= button(ui, Look::Word, None, "Keep it").clicked();
            });
        });
        if response.should_close() || is_done {
            self.removing = None;
        }
    }
}

fn facts(torrent: &Torrent) -> String {
    let mut facts = vec![
        torrent.state.name().to_owned(),
        format!("{:.0}%", (torrent.progress * 100.0).floor()),
        file_size(torrent.size),
        format!("↓ {}", speed(torrent.down_speed)),
        format!("↑ {}", speed(torrent.up_speed)),
        format!("{} seeds, {} peers", torrent.seeds, torrent.peers),
    ];
    if let Some(left) = torrent
        .seconds_left
        .filter(|s| *s > 0 && torrent.progress < 1.0)
    {
        facts.push(format!("{} left", countdown(left)));
    }
    facts.push(format!("ratio {:.2}", torrent.ratio));
    facts.join(" · ")
}
