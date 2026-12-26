//! What's being downloaded, and what was.

use std::time::Duration;

use egui::{Popup, Rect, Sense, vec2};
use lucide_icons::Icon;

use super::content;
use crate::downloads::{Download, Status, download_dir, mode_name};
use crate::jobs::Fetch;
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, BAD, Theme};
use crate::ui::widgets::{
    Look, button, empty, heading, icon_button, loading, menu_item, muted, page_title, paint_line,
    paint_picture, progress_line,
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
    Cancel,
    Retry,
    Remove,
}

impl Act {
    fn look(self) -> (Icon, &'static str) {
        match self {
            Self::Cancel => (Icon::X, "Cancel"),
            Self::Retry => (Icon::RotateCcw, "Try again"),
            Self::Remove => (Icon::Trash2, "Take off the list"),
        }
    }

    fn of(download: &Download) -> &'static [Self] {
        match download.status {
            Status::Queued | Status::Resolving | Status::Downloading => &[Self::Cancel],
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
            let is_retried = matches!(self, Self::Retry);
            b.sharing.change_download(b, &host, &id, is_retried)
        });
    }

    fn run(self, cx: &Cx<'_>, id: &str) {
        let downloads = &cx.backend.downloads;
        match self {
            Self::Cancel => downloads.cancel(id),
            Self::Retry => downloads.retry(id),
            Self::Remove => downloads.remove(id),
        }
    }
}

impl Page for DownloadsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let all = cx.backend.downloads.all().into_iter();
        let (active, finished): (Vec<_>, Vec<_>) = all
            .filter(|d| cx.backend.anilist.is_allowed(d.media_id))
            .partition(|d| d.status.is_active());
        let host = cx.backend.sharing.download_host_name(cx.backend);
        if host.is_some() {
            self.ask(ui, cx);
        }
        content(ui, |ui| {
            page_title(ui, "Downloads");
            if let Some(host) = &host {
                self.elsewhere(ui, cx, host);
                if active.is_empty() && finished.is_empty() {
                    return;
                }
                ui.add_space(26.0);
                heading(ui, "On this computer", None);
            }
            if host.is_none() {
                let text = match download_dir(&cx.settings.library) {
                    Some(dir) => format!("They go to {}", dir.display()),
                    None => "They need a library folder: add one in Settings.".to_owned(),
                };
                muted(ui, text);
            }
            if active.is_empty() && finished.is_empty() {
                let text = "Download episodes from an anime's Watch online tab.";
                return empty(ui, Icon::Download, "No downloads yet", text);
            }
            if !active.is_empty() {
                ui.add_space(20.0);
                heading(ui, "In progress", Some(active.len()));
                // The next one first.
                ui.scope(|ui| {
                    for download in active.iter().rev() {
                        if let Some(act) = row(ui, cx, download, true) {
                            act.run(cx, &download.id);
                        }
                    }
                });
            }
            if !finished.is_empty() {
                ui.add_space(20.0);
                heading(ui, "Before", Some(finished.len()));
                ui.scope(|ui| {
                    for download in &finished {
                        if let Some(act) = row(ui, cx, download, true) {
                            act.run(cx, &download.id);
                        }
                    }
                });
                ui.add_space(12.0);
                if button(ui, Look::Word, Some(Icon::Trash2), "Clear the list").clicked() {
                    cx.backend.downloads.clear_finished();
                }
            }
        });
    }
}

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
    fn elsewhere(&self, ui: &mut egui::Ui, cx: &mut Cx<'_>, host: &str) {
        muted(
            ui,
            format!("They go to {host}: Settings › Devices says where."),
        );
        if let Some(e) = self.elsewhere.error() {
            return empty(ui, Icon::CloudOff, "Couldn't ask it", &e.to_string());
        }
        let Some(all) = self.elsewhere.get() else {
            return loading(ui);
        };
        if all.is_empty() {
            let text = "Download episodes from an anime's Watch online tab.";
            return empty(ui, Icon::Download, "No downloads yet", text);
        }
        ui.add_space(20.0);
        heading(ui, &format!("On {host}"), Some(all.len()));
        ui.scope(|ui| {
            for download in all {
                if let Some(act) = row(ui, cx, download, false) {
                    act.run_there(cx, &download.id);
                }
            }
        });
    }
}

const COVER: egui::Vec2 = vec2(44.0, 64.0);

/// Says what's to be done with a download, on this computer or another.
fn row(ui: &mut egui::Ui, cx: &mut Cx<'_>, download: &Download, is_here: bool) -> Option<Act> {
    let theme = Theme::of(ui.ctx());
    let acts = Act::of(download).iter();
    // What's on another computer's list is for that one to take off.
    let acts = acts.filter(|act| is_here || !matches!(act, Act::Remove));
    let acts: Vec<Act> = acts.copied().collect();
    let mut act = None;
    ui.spacing_mut().item_spacing.y = 0.0;
    let size = vec2(ui.available_width(), COVER.y + 24.0);
    let (rect, row) = ui.allocate_exact_size(size, Sense::click());
    ui.painter()
        .hline(rect.x_range(), rect.bottom(), theme.line());
    let cover = Rect::from_min_size(rect.min + vec2(0.0, 12.0), COVER);
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, &download.image, cover, 4.0, 1.0);

    let buttons = rect.with_min_x(rect.right() - 80.0);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let builder = egui::UiBuilder::new().max_rect(buttons).layout(layout);
    // Not a scope: that would move where the next row goes.
    let mut beside = ui.new_child(builder);
    for option in acts.iter().rev() {
        let (symbol, label) = option.look();
        if icon_button(&mut beside, symbol, label).clicked() {
            act = Some(*option);
        }
    }

    let text = Rect::from_min_max(cover.right_top() + vec2(16.0, 0.0), buttons.left_bottom());
    let painter = ui.painter();
    let (font, width) = (theme::medium(14.5), text.width());
    paint_line(
        painter,
        text.min + vec2(0.0, 4.0),
        &download.title,
        font,
        theme.text,
        width,
    );
    let facts_color = match download.status {
        Status::Failed => BAD,
        Status::Completed => theme.good(),
        _ => theme.muted,
    };
    let at = text.min + vec2(0.0, 25.0);
    paint_line(
        painter,
        at,
        &facts(download),
        theme::sans(13.0),
        facts_color,
        width,
    );
    let below = text.min + vec2(0.0, 46.0);
    if download.status == Status::Downloading && download.so_far.is_empty() {
        let line = Rect::from_min_size(below + vec2(0.0, 5.0), vec2(width, 3.0));
        progress_line(painter, line, download.progress);
    } else {
        let more = match download.status {
            Status::Failed => download.error.clone(),
            Status::Completed => download.path.to_string_lossy().into_owned(),
            _ => String::new(),
        };
        paint_line(painter, below, &more, theme::sans(12.0), theme.faint, width);
    }

    Popup::context_menu(&row).show(|ui| {
        if menu_item(ui, Icon::Info, "The anime's page") {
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
            let (symbol, label) = option.look();
            if menu_item(ui, symbol, label) {
                act = Some(*option);
            }
        }
    });
    let row = match &download.error {
        error if error.is_empty() => row,
        error => row.on_hover_text(error),
    };
    if row
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
    {
        cx.open(Route::Anime(download.media_id));
    }
    act
}

/// What it is and how it's going.
fn facts(download: &Download) -> String {
    let mut facts = vec![
        format!("Episode {}", download.episode),
        mode_name(download.mode).to_owned(),
        download.provider.clone(),
    ];
    match download.status {
        Status::Queued => facts.push("Waiting".into()),
        Status::Resolving => facts.push("Looking for the stream".into()),
        Status::Completed => facts.push("Done".into()),
        Status::Failed => facts.push("Failed".into()),
        Status::Canceled => facts.push("Canceled".into()),
        Status::Downloading => {
            facts.push(if download.so_far.is_empty() {
                format!("{:.0}%", download.progress * 100.0)
            } else {
                format!("{} so far", download.so_far)
            });
            facts.push(download.speed.clone());
            if !download.left.is_empty() {
                facts.push(format!("{} left", download.left));
            }
        }
    }
    facts.retain(|fact| !fact.is_empty());
    facts.join(" · ")
}
