//! The torrent client's torrents.

use std::sync::Arc;
use std::time::Duration;

use egui::Color32;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use lucide_icons::Icon;

use super::content;
use crate::backend::{Backend, NoticeKind};
use crate::jobs::Task;
use crate::routes::Section;
use crate::settings::TorrentClientKind;
use crate::torrents::client::{ClientError, State, Torrent, TorrentClient};
use crate::torrents::{self};
use crate::ui::cx::{Action, Cx, Page, Route};
use crate::ui::dialogs::Question;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Hint, Item, Look, below_empty, button, chips, context_menu, dialog, dialog_buttons,
    dialog_note, empty, fit_text, icon_button, icon_field, lined_rows, list_row, loading, menu,
    menu_item, page_head, progress_line, share_line, words_in_middle,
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
    adding: Option<Adding>,
}

#[derive(Default)]
struct Adding {
    link: String,
    /// While it's sent to the client.
    task: Option<Task<bool>>,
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
        let on_host = host.as_ref().map(|h| format!("The torrent client on {h}"));
        let client = match (&on_host, cx.settings.torrent.default_client) {
            (Some(client), _) => client,
            (None, TorrentClientKind::Qbittorrent) => "qBittorrent",
            (None, TorrentClientKind::Transmission) => "Transmission",
            (None, TorrentClientKind::None) => return content(ui, |ui| no_client(ui, cx)),
        };
        self.update(ui, cx);
        content(ui, |ui| {
            let answer = self.answer.clone();
            self.head(ui, cx, client, answer.as_ref());
            match answer {
                None => loading(ui),
                Some(Ok((_, torrents))) => self.connected(ui, cx, &torrents),
                Some(Err(e)) => {
                    let title = match e {
                        ClientError::Refused(_) => format!("{client} needs a login"),
                        _ => format!("Can't reach {client}"),
                    };
                    empty(ui, Icon::TriangleAlert, &title, &e.to_string());
                    let label = Button::new("Torrent settings").with(Icon::Settings2);
                    if host.is_none() && below_empty(ui, label) {
                        cx.open(Route::SettingsAt(Section::Torrents));
                    }
                }
            }
        });
        self.add_dialog(ui, cx, host.as_deref());
    }
}

/// The page while no client was chosen.
fn no_client(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let about = (Some(stopped(ui)), "No torrent client configured");
    page_head(ui, "Torrents", about, |ui| {
        ui.add_enabled_ui(false, |ui| icon_button(ui, Icon::Plus, "Add magnet"));
    });
    let text = "Works with qBittorrent and Transmission.";
    empty(ui, Icon::Magnet, "Connect a torrent client", text);
    if below_empty(ui, Button::new("Open settings").look(Look::Filled)) {
        cx.open(Route::SettingsAt(Section::Torrents));
    }
}

/// The colors of what goes well, and of what doesn't.
fn running(ui: &egui::Ui) -> Color32 {
    Theme::of(ui.ctx()).word(0x04_78_57, 0x00_d4_92)
}

fn stopped(ui: &egui::Ui) -> Color32 {
    Theme::of(ui.ctx()).word(0xbe_12_3c, 0xff_63_7e)
}

impl TorrentsPage {
    /// The page's title, how the client is, and what to do about it.
    fn head(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, client: &str, answer: Option<&Answer>) {
        let whose = if cx.settings.sharing.download_to.is_empty() {
            "your"
        } else {
            "its"
        };
        let (dot, about) = match answer {
            None => (None, client.to_owned()),
            Some(Ok((version, torrents))) => {
                let down = speed(torrents.iter().map(|t| t.down_speed).sum());
                let up = speed(torrents.iter().map(|t| t.up_speed).sum());
                let about = format!("{client} {version} · ↓ {down} · ↑ {up}");
                (Some(running(ui)), about)
            }
            Some(Err(ClientError::Refused(_))) => {
                let about = format!("{client} is running but needs {whose} login");
                (Some(stopped(ui)), about)
            }
            Some(Err(_)) => (Some(stopped(ui)), format!("{client} is not reachable")),
        };
        page_head(ui, "Torrents", (dot, &about), |ui| match answer {
            None => (),
            Some(Ok(_)) => {
                if button(ui, Look::Filled, Some(Icon::Plus), "Add magnet").clicked() {
                    self.adding = Some(Adding::default());
                }
            }
            Some(Err(e)) => {
                if icon_button(ui, Icon::Plus, "Add magnet").clicked() {
                    self.adding = Some(Adding::default());
                }
                self.help(ui, cx, e);
            }
        });
    }

    /// The way out of a client that can't be reached.
    fn help(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, e: &ClientError) {
        if !matches!(e, ClientError::Refused(_)) {
            let start = Button::new("Start client").with(Icon::Power);
            let start = start.look(Look::Filled).loading(self.acting.is_some());
            if start.show(ui).clicked() {
                self.acting = Some(cx.backend.attempt(|b| {
                    torrents::start_client(b)?;
                    b.notify(NoticeKind::Success, "Torrent client started");
                    Ok(())
                }));
            }
        } else if cx.settings.sharing.download_to.is_empty()
            && button(ui, Look::Filled, Some(Icon::Settings2), "Fix login").clicked()
        {
            cx.open(Route::SettingsAt(Section::Torrents));
        }
    }

    fn connected(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, torrents: &[Torrent]) {
        let filters = [
            (Filter::All, "All", Some(torrents.len())),
            (Filter::Active, "Active", None),
            (Filter::Done, "Completed", None),
        ];
        chips(ui, &mut self.filter, &filters);
        ui.add_space(16.0);
        let is_shown = |t: &&Torrent| match self.filter {
            Filter::All => true,
            Filter::Active => t.state.is_active() || t.state == State::Checking,
            Filter::Done => t.progress >= 1.0,
        };
        let shown: Vec<_> = torrents.iter().filter(is_shown).collect();
        if shown.is_empty() {
            return empty(ui, Icon::Magnet, "No torrents", "");
        }
        lined_rows(ui, |ui| {
            for torrent in shown {
                ui.push_id(&torrent.hash, |ui| self.row(ui, cx, torrent));
            }
        });
    }

    fn row(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, torrent: &Torrent) {
        let hash = torrent.hash.clone();
        let is_paused = torrent.state.is_paused();
        let mut toggles = false;
        let (row, rect) = list_row(ui, 92.0, 76.0, |ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            let more = icon_button(ui, Icon::EllipsisVertical, "More");
            menu(&more).show(|ui| self.menu(ui, cx, torrent));
            let (symbol, label) = if is_paused {
                (Icon::Play, "Resume")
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
        let (theme, painter) = (Theme::of(ui.ctx()), ui.painter());
        let (name, font) = (&torrent.name, theme::medium(16.0));
        let name = fit_text(painter, name, font, theme.text, rect.width(), 1);
        let is_cut = name.elided;
        let facts = painter.layout_job(facts(theme, torrent, rect.width()));
        let below = words_in_middle(ui, rect, &[(name, 24.0), (facts, 20.0)], 14.0);
        let bar = below.with_min_y(below.bottom() - 4.0);
        if torrent.progress >= 1.0 {
            share_line(painter, bar, 1.0, running(ui));
        } else {
            progress_line(painter, bar, torrent.progress);
        }
        context_menu(&row).show(|ui| self.menu(ui, cx, torrent));
        if is_cut {
            row.hint(&torrent.name);
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, torrent: &Torrent) {
        let is_here = cx.settings.sharing.download_to.is_empty();
        if is_here && menu_item(ui, Icon::FolderOpen, "Open folder") {
            let path = torrent.path.clone();
            cx.backend.attempt(move |_| torrents::open_folder(&path));
        }
        if menu_item(ui, Icon::Trash2, "Remove torrent (keep files)") {
            let hash = torrent.hash.clone();
            self.act(cx, move |client| client.remove(&hash, false));
        }
        let delete = Item::new("Remove torrent and delete files").with(Icon::Trash2);
        if delete.danger().show(ui) {
            let question = Question::DeleteTorrent(torrent.hash.clone(), torrent.name.clone());
            cx.actions.push(Action::Ask(question));
        }
    }

    fn add_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>, host: Option<&str>) {
        const WIDTH: f32 = 510.0;
        let Some(adding) = &mut self.adding else {
            return;
        };
        if let Some(is_added) = adding.task.as_ref().and_then(Task::take) {
            adding.task = None;
            if is_added {
                self.adding = None;
                self.ask_at = ui.input(|i| i.time);
                return;
            }
        }
        let (link, is_sent) = (&mut adding.link, adding.task.is_some());
        let mut adds = false;
        let response = dialog(ui.ctx(), "add torrent", "Add a torrent", WIDTH, |ui| {
            let whose = host.map_or("your".to_owned(), |host| format!("{host}'s"));
            let about =
                format!("Paste a magnet link or .torrent URL. Saves to {whose} library folder.");
            dialog_note(ui, &about);
            let hint = "magnet:?xt=urn:btih:…";
            icon_field(ui, Icon::Magnet, link, hint, f32::INFINITY).request_focus();
            let has_link = !link.trim().is_empty();
            adds = has_link && ui.input(|i| i.key_pressed(egui::Key::Enter));
            dialog_buttons(ui, |ui| {
                let add = Button::new("Add").look(Look::Filled).loading(is_sent);
                adds |= ui
                    .add_enabled_ui(has_link, |ui| add.show(ui))
                    .inner
                    .clicked();
            });
        });
        if adds && !is_sent {
            let link = link.clone();
            let done = host.map_or("Added to the torrent client".to_owned(), |host| {
                format!("Sent to {host}'s torrent client")
            });
            adding.task = Some(cx.backend.attempt(move |b| {
                torrents::add_link(b, &link)?;
                b.notify(NoticeKind::Success, done);
                Ok(())
            }));
        }
        if response.should_close() {
            self.adding = None;
        }
    }
}

/// How it's going, on one line: its state in a color when that says something.
fn facts(theme: Theme, torrent: &Torrent, width: f32) -> LayoutJob {
    let mut facts = vec![
        String::new(),
        format!("{:.0}%", (torrent.progress * 100.0).floor()),
        file_size(torrent.size),
        format!("↓ {}", speed(torrent.down_speed)),
        format!("↑ {}", speed(torrent.up_speed)),
        format!("{} seeds", torrent.seeds),
        format!("{} peers", torrent.peers),
    ];
    let left = torrent.seconds_left.filter(|s| *s > 0);
    if let Some(left) = left.filter(|_| torrent.progress < 1.0) {
        facts.push(format!("ETA {}", countdown(left)));
    }
    facts.push(format!("Ratio {:.2}", torrent.ratio));
    let color = match torrent.state {
        State::Error => theme.bad(),
        State::Stalled => theme.word(0x92_40_0e, 0xfe_e6_85),
        _ => theme.muted,
    };
    let mut job = LayoutJob {
        wrap: TextWrapping::truncate_at_width(width),
        ..LayoutJob::default()
    };
    let font = theme::sans(14.0);
    let state = TextFormat::simple(font.clone(), color);
    job.append(torrent.state.name(), 0.0, state);
    let rest = TextFormat::simple(font, theme.muted);
    job.append(&facts.join(" · "), 0.0, rest);
    job
}
