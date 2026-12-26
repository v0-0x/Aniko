//! Making room in the library: watched episodes, second copies, and the trash.

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{ComboBox, Rect, vec2};
use lucide_icons::Icon;

use crate::anilist::MediaId;
use crate::cleanup::{self, Overview, WatchedFile};
use crate::jobs::{Fetch, Task};
use crate::library::trash::Item;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::Theme;
use crate::ui::widgets::{
    Hint, Look, button, check_box, dialog, empty, heading, line, list_row, loading, muted,
    name_and_facts, rows, share_line,
};
use crate::util::format::{ago, count, file_size, ranges};
use crate::util::unix_now;

const DAY: i64 = 24 * 3600;

/// How long ago it was watched, in days.
const AGES: [(i64, &str); 5] = [
    (7, "over a week ago"),
    (30, "over a month ago"),
    (90, "over 3 months ago"),
    (365, "over a year ago"),
    (0, "any time"),
];

pub struct CleanUp {
    overview: Fetch<Overview>,
    /// The state of things the overview is of.
    revision: Option<u64>,
    age: i64,
    chosen_anime: HashSet<MediaId>,
    chosen_copies: HashSet<PathBuf>,
    asks_to_empty: bool,
    /// Files being moved.
    moving: Option<Task<bool>>,
}

impl Default for CleanUp {
    fn default() -> Self {
        Self {
            overview: Fetch::default(),
            revision: None,
            age: 30,
            chosen_anime: HashSet::new(),
            chosen_copies: HashSet::new(),
            asks_to_empty: false,
            moving: None,
        }
    }
}

impl CleanUp {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.overview.poll();
        if self.moving.as_ref().is_some_and(|m| m.take().is_some()) {
            self.moving = None;
        }
        let revision = cx.backend.revision();
        if self.revision != Some(revision) && !self.overview.is_loading() {
            self.revision = Some(revision);
            let overview = cx.backend.run(|b| Ok(cleanup::overview(b)));
            self.overview.start(overview);
        }
        // Taken out for as long as it's shown: its rows change the rest.
        let overview = std::mem::take(&mut self.overview);
        if let Some(overview) = overview.get() {
            space(ui, overview);
            self.watched(ui, cx, overview);
            self.copies(ui, cx, overview);
            self.trash(ui, cx, &overview.trash);
            if self.asks_to_empty {
                self.empty_dialog(ui, cx, &overview.trash);
            }
        } else {
            loading(ui);
        }
        self.overview = overview;
    }
}

/// How much the library takes, and how full its drive is.
fn space(ui: &mut egui::Ui, overview: &Overview) {
    let mut text = format!("Your library takes {}.", file_size(overview.library_bytes));
    let trash = size_of(&overview.trash);
    if trash > 0 {
        text += &format!(" The trash takes another {}.", file_size(trash));
    }
    if let Some((total, free)) = overview.drive {
        let (free_size, total_size) = (file_size(free as i64), file_size(total as i64));
        text += &format!(" {free_size} of {total_size} is free on its drive.");
        muted(ui, text);
        ui.add_space(6.0);
        let width = ui.available_width().min(520.0);
        let (rect, _) = ui.allocate_exact_size(vec2(width, 6.0), egui::Sense::hover());
        let used = 1.0 - free as f32 / total as f32;
        let color = match used {
            u if u > 0.95 => Theme::of(ui.ctx()).bad(),
            u if u > 0.85 => ui.visuals().warn_fg_color,
            _ => Theme::of(ui.ctx()).accent,
        };
        share_line(ui.painter(), rect, used, color);
    } else {
        muted(ui, text);
    }
    ui.add_space(30.0);
}

fn size_of(items: &[Item]) -> i64 {
    items.iter().map(|item| item.file.size).sum()
}

/// A row that's ticked as a whole. Says whether that changes.
fn ticked_row(ui: &mut egui::Ui, height: f32, is_on: bool, label: &str, size: i64) -> (bool, Rect) {
    let (row, rect) = list_row(ui, height, 90.0, |ui| {
        muted(ui, file_size(size));
    });
    let square = Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), vec2(28.0, 28.0));
    let changes = check_box(ui, square, is_on, label) || row.clicked();
    row.on_hover_cursor(egui::CursorIcon::PointingHand);
    (changes, rect.with_min_x(square.right() + 12.0))
}

fn toggle<T: std::hash::Hash + Eq + Clone>(set: &mut HashSet<T>, item: &T) {
    if !set.remove(item) {
        set.insert(item.clone());
    }
}

impl CleanUp {
    /// The button that moves what's chosen. Says whether it was clicked.
    fn move_button(&self, ui: &mut egui::Ui, files: usize, bytes: i64) -> bool {
        let label = match files {
            0 => "Move to the trash".to_owned(),
            n => {
                let (files, size) = (count(n, "file"), file_size(bytes));
                format!("Move {files} ({size}) to the trash")
            }
        };
        let can_move = files > 0 && self.moving.is_none();
        ui.add_enabled_ui(can_move, |ui| {
            button(ui, Look::Word, Some(Icon::Trash2), &label).clicked()
        })
        .inner
    }

    fn watched(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, overview: &Overview) {
        heading(ui, "Watched episodes", None);
        line(ui, |ui| {
            muted(ui, "Watched");
            let name = |age: i64| AGES.iter().find(|(a, _)| *a == age).map_or("", |(_, n)| n);
            let before = self.age;
            ComboBox::from_id_salt("age")
                .selected_text(name(self.age))
                .show_ui(ui, |ui| {
                    for (age, name) in AGES {
                        ui.selectable_value(&mut self.age, age, name);
                    }
                });
            if self.age != before {
                self.chosen_anime.clear();
            }
        });
        ui.add_space(6.0);

        let before = unix_now() - self.age * DAY;
        let is_old = |w: &&WatchedFile| self.age == 0 || w.at.is_some_and(|at| at < before);
        let groups: Vec<(MediaId, &str, Vec<&WatchedFile>)> = overview
            .watched
            .iter()
            .map(|(id, title, files)| {
                let old = files.iter().filter(is_old).collect::<Vec<_>>();
                (*id, title.as_str(), old)
            })
            .filter(|(.., files)| !files.is_empty())
            .collect();
        if groups.is_empty() {
            muted(ui, "None in your library.");
            ui.add_space(34.0);
            return;
        }
        let theme = Theme::of(ui.ctx());
        rows(ui, |ui| {
            for (id, title, files) in &groups {
                let size = files.iter().map(|w| w.file.size).sum();
                let is_on = self.chosen_anime.contains(id);
                let (changes, rect) = ticked_row(ui, 62.0, is_on, title, size);
                let mut episodes: Vec<i32> = files.iter().map(|w| w.file.episode).collect();
                episodes.dedup();
                let noun = if episodes.len() == 1 {
                    "Episode"
                } else {
                    "Episodes"
                };
                let mut facts = format!("{noun} {}", ranges(&episodes));
                if files.len() > episodes.len() {
                    facts += &format!(" · {}", count(files.len(), "file"));
                }
                name_and_facts(ui, rect, title, &facts, theme.muted);
                if changes {
                    toggle(&mut self.chosen_anime, id);
                }
            }
        });
        ui.add_space(10.0);
        let chosen = groups.iter().filter(|g| self.chosen_anime.contains(&g.0));
        let files: Vec<&WatchedFile> = chosen.flat_map(|(.., files)| files).copied().collect();
        line(ui, |ui| {
            let bytes = files.iter().map(|w| w.file.size).sum();
            if self.move_button(ui, files.len(), bytes) {
                let paths = files.iter().map(|w| w.file.path.clone()).collect();
                self.moving = Some(cx.backend.put_in_trash(paths));
                self.chosen_anime.clear();
            }
            let has_all = groups.iter().all(|g| self.chosen_anime.contains(&g.0));
            let label = if has_all { "Select none" } else { "Select all" };
            if button(ui, Look::Word, None, label).clicked() {
                self.chosen_anime.clear();
                if !has_all {
                    self.chosen_anime.extend(groups.iter().map(|g| g.0));
                }
            }
        });
        ui.add_space(34.0);
    }

    fn copies(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, overview: &Overview) {
        let copies = &overview.copies;
        if copies.is_empty() {
            return;
        }
        heading(ui, "Episodes there twice", Some(copies.len()));
        let theme = Theme::of(ui.ctx());
        rows(ui, |ui| {
            for copies in copies {
                for file in &copies.files {
                    let is_on = self.chosen_copies.contains(&file.path);
                    let name = file.name();
                    let (changes, rect) = ticked_row(ui, 62.0, is_on, &name, file.size);
                    let mut facts = format!("{} · Episode {}", copies.title, copies.episode);
                    if !file.parsed.resolution.is_empty() {
                        facts += &format!(" · {}", file.parsed.resolution);
                    }
                    name_and_facts(ui, rect, &name, &facts, theme.muted);
                    if changes {
                        toggle(&mut self.chosen_copies, &file.path);
                    }
                }
            }
        });
        ui.add_space(10.0);
        let files = copies.iter().flat_map(|c| &c.files);
        let chosen: Vec<_> = files
            .filter(|f| self.chosen_copies.contains(&f.path))
            .collect();
        line(ui, |ui| {
            let bytes = chosen.iter().map(|f| f.size).sum();
            if self.move_button(ui, chosen.len(), bytes) {
                let paths = chosen.iter().map(|f| f.path.clone()).collect();
                self.moving = Some(cx.backend.put_in_trash(paths));
                self.chosen_copies.clear();
            }
            let label = "Select all but the biggest of each";
            if button(ui, Look::Word, None, label).clicked() {
                self.chosen_copies = cleanup::all_but_the_biggest(copies).collect();
            }
        });
        ui.add_space(34.0);
    }

    fn trash(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, items: &[Item]) {
        heading(ui, "Trash", (!items.is_empty()).then_some(items.len()));
        if items.is_empty() {
            let text = "What you put away stays here for 30 days, or until you empty it.";
            return empty(ui, Icon::Trash2, "The trash is empty", text);
        }
        line(ui, |ui| {
            muted(ui, "Files stay here for 30 days, or until you empty it.");
            let label = format!("Empty the trash ({})", file_size(size_of(items)));
            if button(ui, Look::Word, Some(Icon::Trash2), &label).clicked() {
                self.asks_to_empty = true;
            }
        });
        let theme = Theme::of(ui.ctx());
        rows(ui, |ui| {
            for item in items {
                let mut goes_back = false;
                let (row, rect) = list_row(ui, 62.0, 240.0, |ui| {
                    ui.add_enabled_ui(self.moving.is_none(), |ui| {
                        goes_back = button(ui, Look::Word, Some(Icon::Undo2), "Put back").clicked();
                    });
                    if button(ui, Look::Word, None, "Open anime").clicked() {
                        cx.open(Route::Anime(item.file.media_id));
                    }
                });
                let facts = format!("{} · {}", file_size(item.file.size), ago(item.deleted_at));
                name_and_facts(ui, rect, &item.file.name(), &facts, theme.muted);
                row.hint(item.file.path.to_string_lossy());
                if goes_back {
                    self.moving = Some(cx.backend.restore_from_trash(vec![item.clone()]));
                }
            }
        });
    }

    fn empty_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>, items: &[Item]) {
        let title = "Empty the trash?";
        let mut is_done = false;
        let shown = dialog(ui.ctx(), "empty trash", title, 440.0, |ui| {
            let (files, size) = (count(items.len(), "file"), file_size(size_of(items)));
            let text = format!("{files} ({size}) will be deleted. That can't be undone.");
            muted(ui, text);
            ui.add_space(10.0);
            line(ui, |ui| {
                if button(ui, Look::Filled, Some(Icon::Trash2), "Delete").clicked() {
                    self.moving = Some(cx.backend.empty_trash());
                    is_done = true;
                }
                is_done |= button(ui, Look::Word, None, "Keep them").clicked();
            });
        });
        if is_done || shown.should_close() {
            self.asks_to_empty = false;
        }
    }
}
