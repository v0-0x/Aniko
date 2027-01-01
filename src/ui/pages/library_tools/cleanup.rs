//! Making room in the library: watched episodes, second copies, and the trash.

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{Align2, CursorIcon, Rect, RichText, Sense, StrokeKind, Vec2, pos2, vec2};
use lucide_icons::Icon;

use crate::anilist::MediaId;
use crate::cleanup::{self, Copies, Overview, WatchedFile};
use crate::jobs::{Fetch, Task};
use crate::library::trash::Item;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Hint, Look, Size, at_end, button, check_box, context_menu, dialog, dialog_buttons,
    dropdown_of, framed, framed_rows, is_unseen, loading, menu_item, muted, paint_ending,
    paint_icon, paint_middle, underlined_link,
};
use crate::util::format::{ago, count, file_size, ranges};
use crate::util::unix_now;

const DAY: i64 = 24 * 3600;

/// How far the parts are from each other.
const SECTIONS: f32 = 40.0;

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
            ui.scope(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                space(ui, overview);
                ui.add_space(SECTIONS);
                self.watched(ui, cx, overview);
                self.copies(ui, cx, overview);
                self.trash(ui, cx, &overview.trash);
            });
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
    let theme = Theme::of(ui.ctx());
    let trash = size_of(&overview.trash);
    let mut height = 56.0;
    if overview.drive.is_some() {
        height += 20.0;
    }
    if trash > 0 {
        height += 28.0;
    }
    framed(ui, |ui| {
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let inner = rect.shrink2(vec2(20.0, 16.0));
        let painter = ui.painter();
        let at = inner.left_top() + vec2(8.0, 12.0);
        paint_icon(painter, at, Icon::HardDrive, 16.0, theme.muted);
        let text = format!("Library: {}", file_size(overview.library_bytes));
        let (at, font) = (at + vec2(16.0, 0.0), theme::medium(16.0));
        paint_middle(painter, at, &text, font, theme.text, inner.width());
        let mut bottom = inner.top() + 24.0;
        if let Some((total, free)) = overview.drive {
            let (free_size, total_size) = (file_size(free as i64), file_size(total as i64));
            let text = format!("{free_size} free of {total_size} on its drive");
            let at = inner.right_top() + vec2(0.0, 15.0);
            paint_ending(painter, at, &text, theme::sans(14.0), theme.muted);
            let used = 1.0 - free as f32 / total as f32;
            let color = match used {
                u if u > 0.95 => theme.word(0xbe_12_3c, 0xfb_71_85),
                u if u > 0.85 => theme.warning(),
                _ => theme.accent,
            };
            let meter =
                Rect::from_min_size(pos2(inner.left(), bottom + 12.0), vec2(inner.width(), 8.0));
            painter.rect_filled(meter, 4.0, color.gamma_multiply(0.2));
            let mut full = meter;
            full.set_width(meter.width() * used.clamp(0.0, 1.0));
            painter.rect_filled(full, 4.0, color);
            bottom = meter.bottom();
        }
        if trash > 0 {
            let text = format!("Aniko's trash takes {} of it.", file_size(trash));
            let at = pos2(inner.left(), bottom + 20.0);
            let font = theme::sans(12.0);
            paint_middle(painter, at, &text, font, theme.faint, inner.width());
        }
    });
}

fn size_of(items: &[Item]) -> i64 {
    items.iter().map(|item| item.file.size).sum()
}

/// A section's title and what it's about, with something at its other end.
fn section(
    ui: &mut egui::Ui,
    symbol: Option<Icon>,
    title: &str,
    about: &str,
    end: impl FnOnce(&mut egui::Ui),
) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 42.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let left = at_end(ui, rect, end);
    let painter = ui.painter();
    let mut at = rect.left_top() + vec2(0.0, 11.5);
    if let Some(symbol) = symbol {
        let center = at + vec2(8.0, 0.0);
        paint_icon(painter, center, symbol, 16.0, theme.muted);
        at.x += 24.0;
    }
    let width = left - 12.0 - at.x;
    paint_middle(painter, at, title, theme::bold(15.0), theme.text, width);
    let at = rect.left_top() + vec2(0.0, 32.0);
    paint_middle(painter, at, about, theme::sans(13.0), theme.muted, width);
    ui.add_space(12.0);
}

/// What there is instead of rows.
fn none(ui: &mut egui::Ui, text: &str) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 70.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.rect_stroke(rect, 12.0, theme.line(), StrokeKind::Inside);
    let center = rect.center();
    let font = theme::sans(14.0);
    painter.text(center, Align2::CENTER_CENTER, text, font, theme.muted);
}

/// The buttons below a list.
fn buttons(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 12.0;
        add(ui);
    });
    ui.add_space(SECTIONS);
}

fn quiet(ui: &mut egui::Ui, label: &str) -> bool {
    let button = Button::new(label).look(Look::Quiet).size(Size::Small);
    button.show(ui).clicked()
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
        let button = Button::new(&label).with(Icon::Trash2).size(Size::Small);
        let show = |ui: &mut egui::Ui| button.show(ui).clicked();
        ui.add_enabled_ui(can_move, show).inner
    }

    fn watched(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, overview: &Overview) {
        let theme = Theme::of(ui.ctx());
        let about = "Watched to the end here, or marked watched on your list.";
        section(ui, None, "Watched episodes", about, |ui| {
            if dropdown_of(ui, "age", 176.0, &mut self.age, &AGES) {
                self.chosen_anime.clear();
            }
            ui.label(RichText::new("Watched").color(theme.muted));
        });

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
            let age = AGES.iter().find(|(age, _)| *age == self.age);
            let age = age.map_or("", |(_, name)| name);
            none(
                ui,
                &format!("No episodes watched {age} are in the library."),
            );
            ui.add_space(SECTIONS);
            return;
        }
        framed_rows(ui, 63.0, groups.len(), |ui, index| {
            let (id, title, files) = &groups[index];
            self.watched_row(ui, cx, *id, title, files);
        });
        let chosen = groups.iter().filter(|g| self.chosen_anime.contains(&g.0));
        let files: Vec<&WatchedFile> = chosen.flat_map(|(.., files)| files).copied().collect();
        buttons(ui, |ui| {
            let has_all = groups.iter().all(|g| self.chosen_anime.contains(&g.0));
            let label = if has_all { "Select none" } else { "Select all" };
            if quiet(ui, label) {
                self.chosen_anime.clear();
                if !has_all {
                    self.chosen_anime.extend(groups.iter().map(|g| g.0));
                }
            }
            let bytes = files.iter().map(|w| w.file.size).sum();
            if self.move_button(ui, files.len(), bytes) {
                let paths = files.iter().map(|w| w.file.path.clone()).collect();
                self.moving = Some(cx.backend.put_in_trash(paths));
                self.chosen_anime.clear();
            }
        });
    }

    /// An anime with episodes that were watched, ticked as a whole.
    fn watched_row(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        id: MediaId,
        title: &str,
        files: &[&WatchedFile],
    ) {
        let theme = Theme::of(ui.ctx());
        let rect = ui.max_rect();
        let row = ui.interact(rect, ui.scope_id().with("row"), Sense::click());
        let is_on = self.chosen_anime.contains(&id);
        let strength = match (is_on, ui.rect_contains_pointer(rect)) {
            (true, _) => 0.08,
            (false, true) => 0.03,
            (false, false) => 0.0,
        };
        ui.painter().rect_filled(rect, 0.0, theme.ink(strength));
        let center = pos2(rect.left() + 24.0, rect.center().y);
        let square = Rect::from_center_size(center, Vec2::splat(28.0));
        if check_box(ui, square, is_on, title) || row.clicked() {
            toggle(&mut self.chosen_anime, &id);
        }
        row.on_hover_cursor(CursorIcon::PointingHand);
        let size = file_size(files.iter().map(|w| w.file.size).sum());
        let at = rect.right_center() - vec2(16.0, 0.0);
        let size = paint_ending(ui.painter(), at, &size, theme::sans(14.0), theme.muted);

        let mut episodes: Vec<i32> = files.iter().map(|w| w.file.episode).collect();
        episodes.dedup();
        let noun = if episodes.len() == 1 {
            "Episode"
        } else {
            "Episodes"
        };
        let mut facts = format!("{noun} {}", ranges(&episodes));
        if files.len() > episodes.len() {
            facts += &format!(" ({})", count(files.len(), "file"));
        }
        let at = rect.left_top() + vec2(48.0, 22.0);
        let width = size.left() - 16.0 - at.x;
        let (painter, font) = (ui.painter(), theme::medium(14.0));
        let name = paint_middle(painter, at, title, font, theme.text, width);
        let at = at + vec2(0.0, 20.0);
        paint_middle(painter, at, &facts, theme::sans(12.0), theme.faint, width);
        if underlined_link(ui, "anime", name, theme.text) {
            cx.open(Route::Anime(id));
        }
    }

    fn copies(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, overview: &Overview) {
        let copies = &overview.copies;
        if copies.is_empty() {
            return;
        }
        let title = "Episodes there twice";
        let about = "Pick the copies to put away.";
        section(ui, Some(Icon::Copy), title, about, |_| {});
        framed(ui, |ui| {
            for (index, episode) in copies.iter().enumerate() {
                if index > 0 {
                    let across = ui.max_rect().x_range();
                    let line = Theme::of(ui.ctx()).line();
                    ui.painter().hline(across, ui.cursor().top() + 0.5, line);
                    ui.add_space(1.0);
                }
                self.copies_of(ui, episode);
            }
        });
        let files = copies.iter().flat_map(|c| &c.files);
        let chosen: Vec<_> = files
            .filter(|f| self.chosen_copies.contains(&f.path))
            .collect();
        buttons(ui, |ui| {
            if quiet(ui, "Select all but the biggest of each") {
                self.chosen_copies = cleanup::all_but_the_biggest(copies).collect();
            }
            let bytes = chosen.iter().map(|f| f.size).sum();
            if self.move_button(ui, chosen.len(), bytes) {
                let paths = chosen.iter().map(|f| f.path.clone()).collect();
                self.moving = Some(cx.backend.put_in_trash(paths));
                self.chosen_copies.clear();
            }
        });
    }

    /// An episode and its files.
    fn copies_of(&mut self, ui: &mut egui::Ui, episode: &Copies) {
        const FILE: f32 = 26.0;
        let height = 46.0 + FILE * episode.files.len() as f32;
        if is_unseen(ui, height) {
            return;
        }
        let theme = Theme::of(ui.ctx());
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let inner = rect.shrink2(vec2(16.0, 12.0));
        let title = format!("{} · Episode {}", episode.title, episode.episode);
        let at = inner.left_top() + vec2(0.0, 10.0);
        let font = theme::medium(14.0);
        paint_middle(ui.painter(), at, &title, font, theme.text, inner.width());
        for (index, file) in episode.files.iter().enumerate() {
            let top = inner.top() + 28.0 + FILE * index as f32;
            let at = pos2(inner.left(), top);
            let line = Rect::from_min_size(at, vec2(inner.width(), 20.0));
            let row = ui.interact(line, ui.scope_id().with(&file.path), Sense::click());
            let square = Rect::from_center_size(at + vec2(8.0, 10.0), Vec2::splat(20.0));
            let is_on = self.chosen_copies.contains(&file.path);
            let name = file.name();
            if check_box(ui, square, is_on, &name) || row.clicked() {
                toggle(&mut self.chosen_copies, &file.path);
            }
            let row = row.on_hover_cursor(CursorIcon::PointingHand);
            row.hint(file.path.to_string_lossy());
            let mut facts = file_size(file.size);
            if !file.parsed.resolution.is_empty() {
                facts = format!("{} · {facts}", file.parsed.resolution);
            }
            let painter = ui.painter();
            let end = line.right_center();
            let facts = paint_ending(painter, end, &facts, theme::sans(12.0), theme.faint);
            let at = line.left_center() + vec2(28.0, 0.0);
            let width = facts.left() - 12.0 - at.x;
            paint_middle(painter, at, &name, theme::sans(14.0), theme.muted, width);
        }
    }

    fn trash(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, items: &[Item]) {
        let about = "Files stay here for 30 days, or until you empty it.";
        section(ui, Some(Icon::Trash2), "Aniko's trash", about, |ui| {
            if items.is_empty() {
                return;
            }
            let label = format!("Empty the trash ({})", file_size(size_of(items)));
            let button = Button::new(&label).look(Look::Danger).size(Size::Small);
            self.asks_to_empty |= button.show(ui).clicked();
        });
        if items.is_empty() {
            return none(ui, "The trash is empty.");
        }
        framed_rows(ui, 49.0, items.len(), |ui, index| {
            self.trash_row(ui, cx, &items[index]);
        });
    }

    fn trash_row(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, item: &Item) {
        let theme = Theme::of(ui.ctx());
        let rect = ui.max_rect();
        let row = ui.interact(rect, ui.scope_id().with("row"), Sense::click());
        let can_move = self.moving.is_none();
        let mut goes_back = false;
        let end = at_end(ui, rect.shrink2(vec2(16.0, 0.0)), |ui| {
            let button = Button::new("Put back").look(Look::Quiet).with(Icon::Undo2);
            let button = button.size(Size::Tiny).icon_size(14.0);
            let show = |ui: &mut egui::Ui| button.show(ui).clicked();
            goes_back = ui.add_enabled_ui(can_move, show).inner;
            ui.add_space(8.0);
            let facts = format!("{} · {}", file_size(item.file.size), ago(item.deleted_at));
            ui.label(RichText::new(facts).size(12.0).color(theme.faint));
        });
        let at = rect.left_center() + vec2(16.0, 0.0);
        let (font, width) = (theme::sans(14.0), end - 16.0 - at.x);
        let name = item.file.name();
        paint_middle(ui.painter(), at, &name, font, theme.text, width);
        let row = row.hint(item.file.path.to_string_lossy());
        context_menu(&row).show(|ui| {
            goes_back |= can_move && menu_item(ui, Icon::Undo2, "Put back");
            if menu_item(ui, Icon::Info, "Anime page") {
                cx.open(Route::Anime(item.file.media_id));
            }
        });
        if goes_back {
            self.moving = Some(cx.backend.restore_from_trash(vec![item.clone()]));
        }
    }

    fn empty_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>, items: &[Item]) {
        let mut is_done = false;
        let title = format!("Delete the {} for good?", count(items.len(), "file"));
        let shown = dialog(ui.ctx(), "empty trash", &title, 440.0, |ui| {
            let size = file_size(size_of(items));
            muted(ui, format!("This frees {size} and can't be undone."));
            dialog_buttons(ui, |ui| {
                if button(ui, Look::Filled, Some(Icon::Trash2), "Delete").clicked() {
                    self.moving = Some(cx.backend.empty_trash());
                    is_done = true;
                }
                is_done |= button(ui, Look::Word, None, "Cancel").clicked();
            });
        });
        if is_done || shown.should_close() {
            self.asks_to_empty = false;
        }
    }
}
