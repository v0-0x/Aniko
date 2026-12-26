//! Sending files of this computer to another one's library.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Context, ScrollArea, Ui, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::dialogs::Dialog;
use super::theme::Theme;
use super::widgets::{
    Look, button, dialog, dropdown, heading, icon_button, line, list_row, muted, name_and_facts,
    paint_icon, progress_line, rows,
};
use crate::backend::Backend;
use crate::jobs::{Fetch, Task};
use crate::manga;
use crate::share::{Folders, Item, MANGA, Progress, Sent, find_items, find_manga};
use crate::util::format::{count, file_size};

/// How long a list is shown whole.
const MOST_SHOWN: usize = 200;

pub struct UploadDialog {
    host: String,
    folders: Fetch<Folders>,
    /// Which of the folders there it goes to: a number, or [`MANGA`].
    folder: String,
    items: Vec<Item>,
    choosing: Option<Task<Vec<Item>>>,
}

impl UploadDialog {
    /// To a computer's library, or that of the first that takes files.
    pub fn new(backend: &Arc<Backend>, host: Option<String>) -> Self {
        let first = || backend.sharing.takers().into_iter().next();
        let host = host.or_else(|| first().map(|(host, _)| host.id));
        let mut dialog = Self {
            host: host.unwrap_or_default(),
            folders: Fetch::default(),
            folder: "0".to_owned(),
            items: Vec::new(),
            choosing: None,
        };
        dialog.look(backend);
        dialog
    }

    fn look(&mut self, backend: &Arc<Backend>) {
        let host = self.host.clone();
        let look = move |b: &Arc<Backend>| b.sharing.folders_on(b, &host);
        self.folders.start(backend.run(look));
    }
}

impl Dialog for UploadDialog {
    fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        self.folders.poll();
        if let Some(found) = self.choosing.as_ref().and_then(Task::take) {
            self.choosing = None;
            let new = found.into_iter().filter(|item| !self.items.contains(item));
            self.items.extend(new.collect::<Vec<_>>());
        }
        let uploads = &cx.backend.sharing.uploads;
        let is_running = uploads.is_running();
        let sent = uploads.all();
        let mut is_done = false;
        let title = "Upload to a library";
        let shown = dialog(ui, "upload", title, 600.0, |ui| {
            muted(
                ui,
                "Episodes with their subtitles, or downloaded manga. What's cut short goes on where it stopped.",
            );
            ui.add_space(8.0);
            self.targets(ui, cx, is_running);
            if !is_running {
                self.choose(ui, cx);
            }
            if is_running || self.items.is_empty() && !sent.is_empty() {
                list(ui, &sent);
            } else {
                self.chosen(ui);
            }
            ui.add_space(12.0);
            line(ui, |ui| {
                if is_running {
                    if button(ui, Look::Word, None, "Stop").clicked() {
                        uploads.stop();
                    }
                } else {
                    self.start(ui, cx, &sent);
                }
                // What's being sent goes on without this window.
                is_done |= button(ui, Look::Word, None, "Close").clicked();
            });
        });
        !is_done && !shown.should_close()
    }
}

impl UploadDialog {
    fn targets(&mut self, ui: &mut Ui, cx: &Cx<'_>, is_running: bool) {
        let takers = cx.backend.sharing.takers();
        let before = self.host.clone();
        ui.add_enabled_ui(!is_running, |ui| {
            line(ui, |ui| {
                muted(ui, "To");
                let options: Vec<_> = takers
                    .into_iter()
                    .map(|(host, is_online)| {
                        let off = if is_online { "" } else { " (not on)" };
                        (host.id, format!("{}{off}", host.name))
                    })
                    .collect();
                dropdown(ui, "upload to", &mut self.host, &options);
                ui.add_space(16.0);
                muted(ui, "Into");
                match (self.folders.get(), self.folders.error()) {
                    (_, Some(e)) => {
                        muted(ui, e.to_string());
                    }
                    (Some(folders), _) if folders.folders.is_empty() && !folders.manga => {
                        muted(ui, "Add a library folder there first");
                    }
                    (Some(folders), _) => {
                        let numbered = folders.folders.iter().enumerate();
                        let mut options: Vec<_> = numbered
                            .map(|(i, name)| (i.to_string(), name.as_str()))
                            .collect();
                        if folders.manga {
                            options.push((MANGA.to_owned(), "Its manga"));
                        }
                        dropdown(ui, "upload into", &mut self.folder, &options);
                    }
                    (None, None) => {
                        ui.spinner();
                    }
                }
            });
        });
        if self.host != before {
            self.folder = "0".to_owned();
            self.look(cx.backend);
        }
    }

    fn choose(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        type Choose = fn() -> Option<Vec<PathBuf>>;
        let is_manga = self.folder == MANGA;
        line(ui, |ui| {
            let ways: [(Icon, &str, Choose); 2] = [
                (Icon::FilePlus, "Add files", || {
                    rfd::FileDialog::new().pick_files()
                }),
                (Icon::FolderPlus, "Add a folder", || {
                    rfd::FileDialog::new().pick_folder().map(|dir| vec![dir])
                }),
            ];
            for (symbol, label, choose) in ways {
                let show = |ui: &mut Ui| button(ui, Look::Word, Some(symbol), label).clicked();
                if ui.add_enabled_ui(self.choosing.is_none(), show).inner {
                    let find = move |_: &Arc<Backend>| find_items(&choose().unwrap_or_default());
                    self.choosing = Some(cx.backend.run(find));
                }
            }
            if is_manga && button(ui, Look::Word, None, "All my downloaded manga").clicked() {
                let find = |b: &Arc<Backend>| find_manga(&manga::library(&b.settings().manga).dir);
                self.choosing = Some(cx.backend.run(find));
            }
            if !self.items.is_empty() && button(ui, Look::Word, None, "Clear").clicked() {
                self.items.clear();
            }
        });
    }

    fn chosen(&mut self, ui: &mut Ui) {
        if self.items.is_empty() {
            return;
        }
        let size: u64 = self.items.iter().map(|item| item.size).sum();
        let size = file_size(size.cast_signed());
        heading(ui, &format!("{size} to send"), Some(self.items.len()));
        let mut dropped = None;
        scroll(ui, |ui| {
            for (index, item) in self.items.iter().take(MOST_SHOWN).enumerate() {
                let (_, rect) = list_row(ui, 46.0, 40.0, |ui| {
                    if icon_button(ui, Icon::X, "Leave it out").clicked() {
                        dropped = Some(index);
                    }
                });
                let theme = Theme::of(ui.ctx());
                let size = file_size(item.size.cast_signed());
                name_and_facts(ui, rect, &item.to, &size, theme.muted);
            }
            left_out(ui, self.items.len());
        });
        if let Some(index) = dropped {
            self.items.remove(index);
        }
    }

    /// The button that begins, or tries again.
    fn start(&mut self, ui: &mut Ui, cx: &Cx<'_>, sent: &[Sent]) {
        let failed = |sent: &&Sent| matches!(sent.progress, Progress::Failed(_));
        let failed: Vec<Item> = sent.iter().filter(failed).map(|s| s.item.clone()).collect();
        let (label, items) = if !self.items.is_empty() {
            (
                format!("Upload {}", count(self.items.len(), "file")),
                self.items.clone(),
            )
        } else if !failed.is_empty() {
            ("Try again".to_owned(), failed)
        } else {
            ("Upload".to_owned(), Vec::new())
        };
        let is_ready = !items.is_empty()
            && self
                .folders
                .get()
                .is_some_and(|f| f.manga || !f.folders.is_empty());
        let show = |ui: &mut Ui| button(ui, Look::Filled, Some(Icon::Upload), &label).clicked();
        if ui.add_enabled_ui(is_ready, show).inner {
            cx.backend.sharing.uploads.stop();
            let sharing = &cx.backend.sharing;
            sharing.upload(cx.backend, &self.host, &self.folder, items);
            self.items.clear();
        }
    }
}

fn scroll(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ScrollArea::vertical()
        .max_height(320.0)
        .show(ui, |ui| rows(ui, add));
}

fn left_out(ui: &mut Ui, count: usize) {
    if count > MOST_SHOWN {
        muted(ui, format!("And {} more", count - MOST_SHOWN));
    }
}

/// How sending goes, as a whole and file by file.
fn list(ui: &mut Ui, sent: &[Sent]) {
    let theme = Theme::of(ui.ctx());
    let done = |sent: &Sent| match sent.progress {
        Progress::Done | Progress::WasThere => sent.item.size,
        Progress::Sending(have) => have,
        Progress::Waiting | Progress::Failed(_) => 0,
    };
    let total: u64 = sent.iter().map(|s| s.item.size).sum();
    let so_far: u64 = sent.iter().map(done).sum();
    let share = |part: u64, of: u64| {
        if of == 0 {
            1.0
        } else {
            part as f32 / of as f32
        }
    };
    let all = share(so_far, total);
    let text = format!(
        "{} · {} of {} · {:.0}%",
        count(sent.len(), "file"),
        file_size(so_far.cast_signed()),
        file_size(total.cast_signed()),
        (all * 100.0).floor()
    );
    muted(ui, text);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 4.0), egui::Sense::hover());
    progress_line(ui.painter(), rect, all);
    scroll(ui, |ui| {
        // What's going on first.
        let rank = |s: &&Sent| match s.progress {
            Progress::Sending(_) => 0,
            Progress::Failed(_) => 1,
            Progress::Waiting => 2,
            Progress::Done | Progress::WasThere => 3,
        };
        let mut sorted: Vec<&Sent> = sent.iter().collect();
        sorted.sort_by_key(rank);
        for one in sorted.into_iter().take(MOST_SHOWN) {
            let (_, rect) = list_row(ui, 46.0, 0.0, |_| {});
            let size = file_size(one.item.size.cast_signed());
            let (symbol, color, facts) = match &one.progress {
                Progress::Waiting => (Icon::Clock, theme.faint, size),
                Progress::Sending(have) => {
                    let part = share(*have, one.item.size);
                    let facts = format!("{:.0}% of {size}", part * 100.0);
                    (Icon::Upload, theme.accent, facts)
                }
                Progress::Done => (Icon::CircleCheck, theme.good(), size),
                Progress::WasThere => (Icon::CircleCheck, theme.good(), "Already there".to_owned()),
                Progress::Failed(why) => (Icon::CircleAlert, theme.bad(), why.clone()),
            };
            paint_icon(
                ui.painter(),
                rect.left_center() + vec2(9.0, 0.0),
                symbol,
                16.0,
                color,
            );
            let words = rect.with_min_x(rect.left() + 30.0);
            name_and_facts(ui, words, &one.item.to, &facts, theme.muted);
        }
        left_out(ui, sent.len());
    });
}
