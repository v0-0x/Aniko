//! Sending files of this computer to another one's library.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Context, Rect, Sense, Ui, Vec2, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::dialogs::Dialog;
use super::theme::{self, Theme};
use super::widgets::{
    Button, Look, Size, button, dialog, dialog_buttons, dialog_note, dropdown_of, icon_button,
    inside, is_unseen, muted, paint_ending, paint_icon, paint_in_line, paint_middle, paragraph,
    progress_line, rows, scrolled_at, words,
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
        let title = "Upload to a server";
        let shown = dialog(ui, "upload", title, 592.0, |ui| {
            dialog_note(
                ui,
                "Send episodes and subtitles, or downloaded manga, to the server's library.",
            );
            ui.spacing_mut().item_spacing.y = 16.0;
            if cx.backend.sharing.takers().is_empty() {
                let text = "No server takes files from this device yet. On the server, in Settings › Other devices, turn on Let it download here for this device.";
                let color = Theme::of(ui.ctx()).muted;
                paragraph(ui, text, theme::sans(14.0), color, 22.75, usize::MAX);
            } else {
                self.targets(ui, cx, is_running);
                self.choose(ui, cx, is_running);
                if is_running || self.items.is_empty() && !sent.is_empty() {
                    sending(ui, &sent);
                } else {
                    self.chosen(ui);
                }
            }
            dialog_buttons(ui, |ui| {
                self.start(ui, cx, &sent, is_running);
                // What's being sent goes on without this window.
                is_done = button(ui, Look::Quiet, None, "Close").clicked();
                if is_running && button(ui, Look::Quiet, None, "Stop").clicked() {
                    uploads.stop();
                }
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
            const GAP: f32 = 12.0;
            let width = (ui.available_width() - GAP) / 2.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                part(ui, "To", width, |ui| {
                    let options: Vec<_> = takers
                        .into_iter()
                        .map(|(host, is_online)| {
                            let off = if is_online { "" } else { " (not on)" };
                            (host.id, format!("{}{off}", host.name))
                        })
                        .collect();
                    dropdown_of(ui, "upload to", width, &mut self.host, &options);
                });
                part(ui, "Into", width, |ui| self.choose_folder(ui, width));
            });
        });
        if self.host != before {
            self.folder = "0".to_owned();
            self.look(cx.backend);
        }
    }

    fn choose_folder(&mut self, ui: &mut Ui, width: f32) {
        let theme = Theme::of(ui.ctx());
        let (text, color) = match (self.folders.get(), self.folders.error()) {
            (_, Some(e)) => (e.to_string(), theme.bad()),
            (None, None) => ("…".to_owned(), theme.muted),
            (Some(folders), _) if folders.folders.is_empty() && !folders.manga => {
                let text = "Set its library folder in its Settings › Local library.";
                (text.to_owned(), theme.warning())
            }
            (Some(folders), _) => {
                let numbered = folders.folders.iter().enumerate();
                let mut options: Vec<_> = numbered
                    .map(|(i, name)| (i.to_string(), name.as_str()))
                    .collect();
                if folders.manga {
                    options.push((MANGA.to_owned(), "Its manga"));
                }
                dropdown_of(ui, "upload into", width, &mut self.folder, &options);
                return;
            }
        };
        paragraph(ui, &text, theme::sans(12.5), color, 18.75, usize::MAX);
    }

    fn choose(&mut self, ui: &mut Ui, cx: &Cx<'_>, is_running: bool) {
        type Choose = fn() -> Option<Vec<PathBuf>>;
        let small = |label| Button::new(label).size(Size::Small);
        let is_free = !is_running && self.choosing.is_none();
        let row = |ui: &mut Ui| {
            let ways: [(Icon, &str, Choose); 2] = [
                (Icon::FilePlusCorner, "Add files", || {
                    rfd::FileDialog::new().pick_files()
                }),
                (Icon::FolderPlus, "Add a folder", || {
                    rfd::FileDialog::new().pick_folder().map(|dir| vec![dir])
                }),
            ];
            for (symbol, label, choose) in ways {
                if small(label).with(symbol).show(ui).clicked() {
                    let find = move |_: &Arc<Backend>| find_items(&choose().unwrap_or_default());
                    self.choosing = Some(cx.backend.run(find));
                }
            }
            if self.folder == MANGA && small("All my downloaded manga").show(ui).clicked() {
                let find = |b: &Arc<Backend>| find_manga(&manga::library(&b.settings().manga).dir);
                self.choosing = Some(cx.backend.run(find));
            }
            let clear = small("Clear").look(Look::Quiet);
            if !self.items.is_empty() && !is_running && clear.show(ui).clicked() {
                self.items.clear();
            }
        };
        ui.add_enabled_ui(is_free, |ui| ui.horizontal(row));
    }

    /// What's to be sent once it begins.
    fn chosen(&mut self, ui: &mut Ui) {
        if self.items.is_empty() {
            return;
        }
        let size: u64 = self.items.iter().map(|item| item.size).sum();
        so_far(ui, self.items.len(), 0, size);
        let mut dropped = None;
        list(ui, self.items.len(), |ui, index| {
            let item = &self.items[index];
            let (symbol, color) = (Icon::Server, Theme::of(ui.ctx()).faint);
            let rect = file_line(ui, 36.0, (symbol, color), item, 26.0);
            let end =
                Rect::from_center_size(rect.right_center() - vec2(8.0, 0.0), Vec2::splat(32.0));
            let drop = |ui: &mut Ui| icon_button(ui, Icon::X, "Remove").clicked();
            if inside(ui, ("remove", index), end, drop) {
                dropped = Some(index);
            }
        });
        if let Some(index) = dropped {
            self.items.remove(index);
        }
    }

    /// The button that begins, or tries again.
    fn start(&mut self, ui: &mut Ui, cx: &Cx<'_>, sent: &[Sent], is_running: bool) {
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
            && !is_running
            && self
                .folders
                .get()
                .is_some_and(|f| f.manga || !f.folders.is_empty());
        let upload = Button::new(&label).look(Look::Filled).with(Icon::Upload);
        let show = |ui: &mut Ui| upload.loading(is_running).show(ui).clicked();
        if ui.add_enabled_ui(is_ready, show).inner {
            cx.backend.sharing.uploads.stop();
            let sharing = &cx.backend.sharing;
            sharing.upload(cx.backend, &self.host, &self.folder, items);
            self.items.clear();
        }
    }
}

/// One of two things to choose next to each other, with its name above it.
fn part(ui: &mut Ui, name: &str, width: f32, add: impl FnOnce(&mut Ui)) {
    let color = Theme::of(ui.ctx()).text;
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().item_spacing.y = 6.0;
        words(ui, name, theme::medium(14.0), color, 20.0);
        add(ui);
    });
}

/// How much of all of it is there.
fn so_far(ui: &mut Ui, files: usize, sent: u64, total: u64) {
    let theme = Theme::of(ui.ctx());
    let all = share(sent, total);
    let mut text = format!("{} · ", count(files, "file"));
    if sent > 0 {
        text += &format!("{} of ", file_size(sent.cast_signed()));
    }
    text += &file_size(total.cast_signed());
    let size = vec2(ui.available_width(), 33.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let font = theme::sans(12.5);
    let words = rect.with_max_y(rect.top() + 19.0);
    let painter = ui.painter();
    let part = format!("{:.0}%", (all * 100.0).floor());
    let part = paint_ending(
        painter,
        words.right_center(),
        &part,
        font.clone(),
        theme.muted,
    );
    let width = part.left() - 8.0 - rect.left();
    paint_middle(
        painter,
        words.left_center(),
        &text,
        font,
        theme.muted,
        width,
    );
    progress_line(painter, rect.with_min_y(rect.bottom() - 6.0), all);
}

/// The files one below the other, scrolled when there are many.
fn list(ui: &mut Ui, files: usize, mut show: impl FnMut(&mut Ui, usize)) {
    ui.add_space(8.0 - ui.spacing().item_spacing.y);
    let height = ui.ctx().content_rect().height() * 0.4;
    scrolled_at(height).show(ui, |ui| {
        ui.set_width(ui.available_width());
        rows(ui, |ui| {
            for index in 0..files.min(MOST_SHOWN) {
                show(ui, index);
            }
            if files > MOST_SHOWN {
                muted(ui, format!("And {} more", files - MOST_SHOWN));
            }
        });
    });
}

/// A file with its icon and its size, this much before the row's end. Gives
/// where it is.
fn file_line(
    ui: &mut Ui,
    height: f32,
    (symbol, color): (Icon, egui::Color32),
    item: &Item,
    end: f32,
) -> Rect {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width() - 12.0, height);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.hline(rect.x_range(), rect.bottom() - 0.5, theme.line());
    let middle = rect.center().y;
    paint_icon(
        painter,
        egui::pos2(rect.left() + 8.0, middle),
        symbol,
        16.0,
        color,
    );
    let (at, font) = (egui::pos2(rect.right() - end, middle), theme::sans(12.0));
    let size = file_size(item.size.cast_signed());
    let size = paint_ending(painter, at, &size, font, theme.faint);
    let at = rect.min + vec2(26.0, 8.0);
    let (font, width) = (theme::sans(13.0), size.left() - 10.0 - at.x);
    paint_in_line(painter, at, 19.5, &item.to, font, theme.text, width);
    rect
}

fn share(part: u64, of: u64) -> f32 {
    if of == 0 {
        1.0
    } else {
        part as f32 / of as f32
    }
}

/// How sending goes, as a whole and file by file.
fn sending(ui: &mut Ui, sent: &[Sent]) {
    let theme = Theme::of(ui.ctx());
    let done = |sent: &Sent| match sent.progress {
        Progress::Done | Progress::WasThere => sent.item.size,
        Progress::Sending(have) => have,
        Progress::Waiting | Progress::Failed(_) => 0,
    };
    let total: u64 = sent.iter().map(|s| s.item.size).sum();
    so_far(ui, sent.len(), sent.iter().map(done).sum(), total);
    // What's going on first.
    let rank = |s: &&Sent| match s.progress {
        Progress::Sending(_) => 0,
        Progress::Failed(_) => 1,
        Progress::Waiting => 2,
        Progress::Done | Progress::WasThere => 3,
    };
    let mut sorted: Vec<&Sent> = sent.iter().collect();
    sorted.sort_by_key(rank);
    list(ui, sorted.len(), |ui, index| {
        let one = sorted[index];
        let (height, mark) = match &one.progress {
            Progress::Waiting => (36.0, (Icon::Server, theme.faint)),
            Progress::Sending(_) => (46.0, (Icon::Server, theme.faint)),
            Progress::Done => (36.0, (Icon::CircleCheck, theme.good())),
            Progress::WasThere => (54.0, (Icon::CircleCheck, theme.good())),
            Progress::Failed(_) => (54.0, (Icon::TriangleAlert, theme.bad())),
        };
        if is_unseen(ui, height) {
            return;
        }
        let rect = file_line(ui, height, mark, &one.item, 0.0);
        let below = rect.min + vec2(26.0, 28.0);
        let width = rect.right() - 80.0 - below.x;
        let (text, color) = match &one.progress {
            Progress::WasThere => ("Already there", theme.muted),
            Progress::Failed(why) => (why.as_str(), theme.bad()),
            Progress::Sending(have) => {
                let line = Rect::from_min_size(below + vec2(0.0, 5.0), vec2(width, 4.0));
                return progress_line(ui.painter(), line, share(*have, one.item.size));
            }
            Progress::Waiting | Progress::Done => return,
        };
        let font = theme::sans(12.0);
        paint_in_line(ui.painter(), below, 18.0, text, font, color, width);
    });
}
