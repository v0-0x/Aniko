//! What's being downloaded, and what was.

use std::borrow::Cow;
use std::time::Duration;

use egui::{Rect, vec2};
use lucide_icons::Icon;

use super::content;
use crate::downloads::{Download, Status, download_dir};
use crate::jobs::Fetch;
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Hint, context_menu, empty, failed, fit_text, group_name, icon_button, lined_rows, list_row,
    loading, menu_item, menu_line, page_head, paint_picture, progress_line, words_in_middle,
};
use crate::util::process::open_folder;

/// How often the computer that downloads go to is asked, in seconds.
const EVERY: f64 = 2.0;

#[derive(Default)]
pub struct DownloadsPage {
    /// Those on the computer that downloads go to, and when to ask again.
    elsewhere: Fetch<Vec<Download>>,
    ask_at: f64,
}

/// What can be done with a download.
#[derive(Clone, Copy)]
enum Act {
    Pause,
    /// From where it was paused.
    Resume,
    Cancel,
    Retry,
    Remove,
}

impl Act {
    fn look(self) -> (Icon, &'static str) {
        match self {
            Self::Pause => (Icon::Pause, "Pause"),
            Self::Resume => (Icon::Play, "Resume"),
            Self::Cancel => (Icon::X, "Cancel"),
            Self::Retry => (Icon::RotateCcw, "Retry"),
            Self::Remove => (Icon::Trash2, "Remove from list"),
        }
    }

    fn of(download: &Download) -> &'static [Self] {
        match download.status {
            Status::Queued | Status::Resolving | Status::Downloading => {
                &[Self::Pause, Self::Cancel]
            }
            Status::Paused => &[Self::Resume, Self::Cancel],
            Status::Failed | Status::Canceled => &[Self::Retry, Self::Remove],
            Status::Completed => &[Self::Remove],
        }
    }

    /// The same on the computer that downloads go to, which keeps its list.
    fn run_there(self, cx: &Cx<'_>, id: &str) {
        let id = id.to_owned();
        cx.backend.attempt(move |b| {
            let Some(host) = b.sharing.download_host(b)? else {
                return Ok(());
            };
            let is_retried = matches!(self, Self::Retry | Self::Resume);
            b.sharing.change_download(b, &host, &id, is_retried)
        });
    }

    fn run(self, cx: &Cx<'_>, id: &str) {
        let downloads = &cx.backend.downloads;
        match self {
            Self::Cancel => downloads.cancel(id),
            Self::Pause => downloads.pause(id),
            Self::Retry | Self::Resume => downloads.retry(id),
            Self::Remove => downloads.remove(id),
        }
    }
}

impl Page for DownloadsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let all = cx.backend.downloads.all().into_iter();
        let all: Vec<_> = all
            .filter(|d| cx.backend.anilist.is_allowed(d.media_id))
            .collect();
        let host = cx.backend.sharing.download_host_name(cx.backend);
        if host.is_some() {
            self.ask(ui, cx);
        }
        content(ui, |ui| {
            if let Some(host) = &host {
                page_head(ui, "Downloads", (None, &format!("Saved on {host}")), |_| {});
                self.elsewhere(ui, cx, host);
                if !all.is_empty() {
                    ui.add_space(24.0);
                    let all: Vec<_> = all.iter().collect();
                    group(ui, cx, "On this device", &all, true);
                }
                return;
            }
            let about = match download_dir(&cx.settings.library) {
                Some(dir) => format!("Saved to {}", dir.display()),
                None => "Add a library folder in Settings to save them there".to_owned(),
            };
            let has_finished = all.iter().any(|d| d.status.is_finished());
            page_head(ui, "Downloads", (None, &about), |ui| {
                if has_finished && icon_button(ui, Icon::Trash2, "Clear finished").clicked() {
                    cx.backend.downloads.clear_finished();
                }
            });
            if all.is_empty() {
                return empty(ui, Icon::Download, "No downloads yet", HOW);
            }
            groups(ui, cx, &all, true);
        });
    }
}

const HOW: &str = "Download an episode from an anime's Watch online tab.";

impl DownloadsPage {
    fn ask(&mut self, ui: &egui::Ui, cx: &Cx<'_>) {
        self.elsewhere.poll();
        let now = ui.input(|i| i.time);
        if now >= self.ask_at && !self.elsewhere.is_loading() {
            self.ask_at = now + EVERY;
            self.elsewhere.start(cx.backend.run(|b| {
                let host = b.sharing.download_host(b)?;
                host.map_or(Ok(Vec::new()), |host| b.sharing.downloads_on(b, &host))
            }));
        }
        let left = Duration::from_secs_f64((self.ask_at - now).max(0.1));
        ui.ctx().request_repaint_after(left);
    }

    /// What's on the computer that downloads go to.
    fn elsewhere(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, host: &str) {
        if let Some(e) = self.elsewhere.error() {
            let (title, why) = ("Couldn't load the host's downloads", e.to_string());
            if failed(ui, title, &why, self.elsewhere.is_loading()) {
                self.ask_at = 0.0;
            }
            return;
        }
        match self.elsewhere.get() {
            None => loading(ui),
            Some(all) if all.is_empty() => {
                let title = format!("Nothing downloading on {host}");
                empty(ui, Icon::Download, &title, HOW);
            }
            Some(all) => groups(ui, cx, all, false),
        }
    }
}

/// What's still to come, and what isn't.
fn groups(ui: &mut egui::Ui, cx: &mut Cx<'_>, all: &[Download], is_here: bool) {
    let (active, finished): (Vec<_>, Vec<_>) = all.iter().partition(|d| !d.status.is_finished());
    group(ui, cx, "In progress", &active, is_here);
    if !active.is_empty() && !finished.is_empty() {
        ui.add_space(24.0);
    }
    group(ui, cx, "History", &finished, is_here);
}

fn group(ui: &mut egui::Ui, cx: &mut Cx<'_>, name: &str, all: &[&Download], is_here: bool) {
    if all.is_empty() {
        return;
    }
    group_name(ui, name);
    lined_rows(ui, |ui| {
        for download in all {
            if let Some(act) = row(ui, cx, download, is_here) {
                if is_here {
                    act.run(cx, &download.id);
                } else {
                    act.run_there(cx, &download.id);
                }
            }
        }
    });
}

/// Says what's to be done with a download, on this computer or another.
fn row(ui: &mut egui::Ui, cx: &mut Cx<'_>, download: &Download, is_here: bool) -> Option<Act> {
    let acts = Act::of(download).iter();
    // What's on another computer's list is for that one to take off, and an
    // older Sabiko there can't pause.
    let acts = acts.filter(|act| is_here || !matches!(act, Act::Remove | Act::Pause));
    let acts: Vec<Act> = acts.copied().collect();
    let mut act = None;
    let buttons_width = acts.len() as f32 * 40.0;
    let (row, rect) = list_row(ui, 88.0, buttons_width, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        for option in acts.iter().rev() {
            let (symbol, label) = option.look();
            if icon_button(ui, symbol, label).clicked() {
                act = Some(*option);
            }
        }
    });
    let cover = Rect::from_min_size(rect.min + vec2(0.0, 12.0), vec2(44.0, 64.0));
    let theme = Theme::of(ui.ctx());
    ui.painter().rect_filled(cover, 8.0, theme.raised);
    paint_picture(ui, cx.images, &download.image, cover, 8.0, 1.0);
    words(ui, rect.with_min_x(cover.right() + 16.0), download);

    context_menu(&row).show(|ui| {
        if menu_item(ui, Icon::Info, "Anime page") {
            cx.open(Route::Anime(download.media_id));
        }
        if is_here
            && download.status == Status::Completed
            && let Some(folder) = download.path.parent()
            && menu_item(ui, Icon::FolderOpen, "Open folder")
        {
            cx.backend.report(open_folder(folder));
        }
        for option in &acts {
            if !matches!(option, Act::Retry | Act::Resume | Act::Pause) {
                menu_line(ui);
            }
            let (symbol, label) = option.look();
            if menu_item(ui, symbol, label) {
                act = Some(*option);
            }
        }
    });
    let row = row.hint(more(download));
    if row
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        cx.open(Route::Anime(download.media_id));
    }
    act
}

/// What it is and how it's going, next to its cover.
fn words(ui: &egui::Ui, rect: Rect, download: &Download) {
    let theme = Theme::of(ui.ctx());
    let line = |text: &str, font, color| {
        let width = rect.width();
        fit_text(ui.painter(), text, font, color, width, 1)
    };
    let color = match download.status {
        Status::Failed => theme.bad(),
        Status::Completed => theme.good().gamma_multiply(0.9),
        _ => theme.muted,
    };
    let mut lines = vec![
        (line(&download.title, theme::medium(16.0), theme.text), 24.0),
        (line(&facts(download), theme::sans(14.0), color), 20.0),
    ];
    let more = more(download);
    if !more.is_empty() {
        let color = match download.status {
            Status::Completed => theme.faint,
            Status::Failed => theme.bad(),
            _ => theme.muted,
        };
        lines.push((line(&more, theme::sans(12.0), color), 16.0));
    }
    let strength = match download.status {
        Status::Resolving => 0.5,
        Status::Downloading if download.so_far.is_empty() => 1.0,
        Status::Queued | Status::Paused if download.progress > 0.0 => 0.5,
        _ => {
            words_in_middle(ui, rect, &lines, 0.0);
            return;
        }
    };
    let below = words_in_middle(ui, rect, &lines, 12.0);
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(strength);
    let bar = below.with_min_y(below.bottom() - 4.0);
    progress_line(&painter, bar, download.progress);
}

/// What went wrong, or the file that came of it.
fn more(download: &Download) -> Cow<'_, str> {
    match download.status {
        Status::Completed => download.path.to_string_lossy(),
        _ => Cow::Borrowed(&download.error),
    }
}

fn facts(download: &Download) -> String {
    let mut facts = vec![
        format!("Episode {}", download.episode),
        download.mode.as_str().to_uppercase(),
        download.provider.clone(),
    ];
    match download.status {
        Status::Queued => facts.push("Queued".into()),
        Status::Paused => facts.push("Paused".into()),
        Status::Resolving => facts.push("Resolving stream".into()),
        Status::Completed => facts.push("Completed".into()),
        Status::Failed => facts.push("Failed".into()),
        Status::Canceled => facts.push("Canceled".into()),
        Status::Downloading => {
            facts.push(if download.so_far.is_empty() {
                format!("{:.0}%", (download.progress * 100.0).floor())
            } else {
                format!("{} downloaded", download.so_far)
            });
            facts.push(download.speed.clone());
            if !download.left.is_empty() {
                facts.push(format!("ETA {}", download.left));
            }
        }
    }
    facts.retain(|fact| !fact.is_empty());
    facts.join(" · ")
}
