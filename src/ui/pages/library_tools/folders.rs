//! The library's folders, and the anime each is matched to.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CursorIcon, Rect, RichText, Sense, StrokeKind, Vec2, pos2, vec2};
use lucide_icons::Icon;

use super::file_rows::{Chosen, file_menu};
use crate::backend::NoticeKind;
use crate::folders::{self, Listed};
use crate::jobs::Fetch;
use crate::library::{Index, Kind, LocalFile};
use crate::ui::cx::{Action, Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Hint, Look, Size, at_end, context_menu, empty, fit_text, framed, icon_field, is_unseen,
    loading, menu_item, menu_line, note_word, paint_ending, paint_icon, paint_middle,
    paint_picture,
};
use crate::util::format::{count, file_size};
use crate::util::process;

/// How high a folder's card is while it's closed.
const HEIGHT: f32 = 74.0;

#[derive(Default)]
pub struct Folders {
    /// Those to put right first.
    folders: Fetch<Vec<Listed>>,
    /// What was in the library when they were looked at: that takes the disk.
    index: Option<Arc<Index>>,
    filter: String,
    open: HashSet<PathBuf>,
    chosen: Chosen,
    /// The files of the folder that's to be matched.
    matching: Fetch<Vec<LocalFile>>,
}

impl Folders {
    fn update(&mut self, cx: &mut Cx<'_>) {
        self.folders.poll();
        let index = cx.backend.files();
        let is_same = |known: &Arc<Index>| Arc::ptr_eq(known, &index);
        if !self.index.as_ref().is_some_and(is_same) && !self.folders.is_loading() {
            self.index = Some(index);
            self.folders.start(cx.backend.run(|b| folders::all(b)));
        }
        if self.matching.poll() {
            match (self.matching.get(), self.matching.error()) {
                (Some(files), _) if !files.is_empty() => {
                    cx.actions.push(Action::MatchFiles(files.clone()));
                }
                (Some(_), _) => {
                    let text = "No video files left in this folder";
                    cx.backend.notify(NoticeKind::Error, text);
                }
                (None, Some(e)) => cx.backend.notify(NoticeKind::Error, e.to_string()),
                (None, None) => {}
            }
            self.matching = Fetch::default();
        }
    }

    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        // Taken out for as long as it's shown: its rows change the rest.
        let folders = std::mem::take(&mut self.folders);
        match (folders.get(), folders.error()) {
            (Some(listed), _) if listed.is_empty() => {
                let text = "Set your library folder in Settings and run a scan.";
                empty(ui, Icon::Folder, "No files in your library yet", text);
            }
            (Some(listed), _) => self.list(ui, cx, listed),
            (None, Some(e)) => {
                let title = "Couldn't look through your library folders";
                empty(ui, Icon::FolderX, title, &e.to_string());
            }
            (None, None) => loading(ui),
        }
        self.folders = folders;
    }

    fn list(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, folders: &[Listed]) {
        let theme = Theme::of(ui.ctx());
        ui.add_space(1.0);
        about(ui);
        ui.add_space(10.0);
        let hint = "Filter folders or anime…";
        let width = ui.available_width().min(448.0);
        icon_field(ui, Icon::Search, &mut self.filter, hint, width);
        ui.add_space(8.0);
        let filter = self.filter.trim().to_lowercase();
        let is_shown = |listed: &&Listed| {
            let mut titles = listed.matches.iter().map(|(_, title, _)| title);
            listed.folder.label.to_lowercase().contains(&filter)
                || titles.any(|title| title.to_lowercase().contains(&filter))
        };
        let shown = folders.iter().filter(is_shown);
        let (usable, others): (Vec<_>, Vec<_>) = shown.partition(|l| l.folder.is_usable());
        if usable.is_empty() && others.is_empty() {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                let text = format!("No folder matches “{}”.", self.filter.trim());
                ui.label(RichText::new(text).color(theme.muted));
            });
        }
        for listed in usable {
            self.folder(ui, cx, listed);
        }
        if others.is_empty() {
            return;
        }
        ui.add_space(16.0);
        ui.label(RichText::new("Nothing to match yet").font(theme::bold(16.0)));
        ui.add_space(-6.0);
        let why = "Nothing in these folders can be played.";
        ui.label(RichText::new(why).color(theme.muted));
        for listed in others {
            without_videos(ui, cx, listed);
        }
    }

    fn folder(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, listed: &Listed) {
        let folder = &listed.folder;
        let is_open = self.open.contains(&folder.dir);
        if !is_open && is_unseen(ui, HEIGHT) {
            return;
        }
        let mut wants = None;
        ui.push_id(&folder.dir, |ui| {
            framed(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                head(
                    ui,
                    cx,
                    listed,
                    is_open,
                    self.matching.is_loading(),
                    &mut wants,
                );
                if is_open {
                    self.files(ui, cx, listed);
                }
            });
        });
        match wants {
            Some(Want::Match) => {
                let dirs = HashSet::from([folder.dir.clone()]);
                self.matching
                    .start(cx.backend.run(move |b| b.files_in(&dirs)));
            }
            Some(Want::Unmatch) => cx.backend.unmatch_files(folder.files.clone()),
            Some(Want::Ignore) => cx.backend.ignore_files(folder.files.clone()),
            Some(Want::Open) => open(cx, &folder.dir),
            Some(Want::Toggle) if is_open => _ = self.open.remove(&folder.dir),
            Some(Want::Toggle) => _ = self.open.insert(folder.dir.clone()),
            None => {}
        }
    }

    /// The files of an open folder, below its head.
    fn files(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, listed: &Listed) {
        const ROW: f32 = 36.0;
        let theme = Theme::of(ui.ctx());
        let files = &listed.folder.files;
        let across = ui.max_rect().x_range();
        ui.painter().hline(across, ui.cursor().top(), theme.line());
        ui.add_space(1.0);
        let chosen = self.chosen.of(files);
        if !chosen.is_empty() {
            self.chosen_bar(ui, cx, &chosen);
        }
        for file in files {
            let Some((row, rest)) = self.chosen.row(ui, file, ROW, 16.0) else {
                continue;
            };
            let painter = ui.painter();
            let right = rest.right_center();
            let number = match file.kind {
                Kind::Extra => "OP/ED".to_owned(),
                Kind::Special => "Special".to_owned(),
                Kind::Main if file.episode == 0 => "—".to_owned(),
                Kind::Main => format!("Ep {}", file.episode),
            };
            paint_ending(painter, right, &number, theme::semibold(12.0), theme.text);
            let mut titles = listed.matches.iter();
            let title = titles.find(|(id, ..)| *id == file.media_id);
            let title = title.map_or("Unmatched", |(_, title, _)| title);
            let title = fit_text(painter, title, theme::sans(12.0), theme.faint, 224.0, 1);
            let end = right.x - 92.0 - title.size().x;
            let at = pos2(end, right.y - title.size().y / 2.0);
            painter.galley(at, title, theme.faint);
            let at = rest.left_center() + vec2(12.0, 0.0);
            let (font, width) = (theme::sans(14.0), end - 12.0 - at.x);
            paint_middle(painter, at, &file.name(), font, theme.ink(0.85), width);
            let how = match (file.media_id, file.locked) {
                (0, _) => "",
                (_, true) => "Matched by hand. Scans keep it",
                (_, false) => "Matched automatically",
            };
            file_menu(&row, cx, file, Icon::Link2);
            row.hint(how);
        }
    }

    /// What there is to do with the files chosen in a folder.
    fn chosen_bar(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, chosen: &[LocalFile]) {
        let theme = Theme::of(ui.ctx());
        let size = vec2(ui.available_width(), 45.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let bottom = rect.bottom() - 0.5;
        ui.painter().hline(rect.x_range(), bottom, theme.line());
        let at = rect.left_center() + vec2(16.0, 0.0);
        let text = format!("{} selected", chosen.len());
        let font = theme::sans(12.0);
        paint_middle(ui.painter(), at, &text, font, theme.muted, rect.width());
        let mut is_done = true;
        at_end(ui, rect.shrink2(vec2(16.0, 0.0)), |ui| {
            let small = |ui: &mut egui::Ui, look, symbol, label| {
                let button = Button::new(label).look(look).with(symbol);
                button.size(Size::Tiny).icon_size(14.0).show(ui).clicked()
            };
            if small(ui, Look::Word, Icon::EyeOff, "Ignore") {
                cx.backend.ignore_files(chosen.to_vec());
            } else if small(ui, Look::Word, Icon::Link2Off, "Unmatch") {
                cx.backend.unmatch_files(chosen.to_vec());
            } else if small(ui, Look::Filled, Icon::Link2, "Match selected…") {
                cx.actions.push(Action::MatchFiles(chosen.to_vec()));
            } else {
                is_done = false;
            }
        });
        if is_done {
            self.chosen.forget(chosen);
        }
    }
}

/// What to do here.
fn about(ui: &mut egui::Ui) {
    let theme = Theme::of(ui.ctx());
    let mut text = LayoutJob::default();
    for (part, is_strong) in [
        ("Wrong or missing match? Use ", false),
        ("Match…", true),
        (" or ", false),
        ("Change match…", true),
        (". Later scans keep your pick.", false),
    ] {
        let font = if is_strong {
            theme::semibold
        } else {
            theme::sans
        };
        text.append(part, 0.0, TextFormat::simple(font(14.0), theme.muted));
    }
    ui.label(text);
}

/// What was clicked on a folder, or in its menu.
enum Want {
    Match,
    Unmatch,
    Ignore,
    Open,
    Toggle,
}

/// What a folder is, what it's matched to, and what to do about it.
fn head(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    listed: &Listed,
    is_open: bool,
    is_matching: bool,
    wants: &mut Option<Want>,
) {
    let theme = Theme::of(ui.ctx());
    let folder = &listed.folder;
    let is_matched = !listed.matches.is_empty();
    let has_files = !folder.files.is_empty();
    let is_right = listed.matches.len() == 1 && folder.unmatched() == 0 && folder.new == 0;
    let match_label = if is_matched {
        "Change match…"
    } else {
        "Match…"
    };
    let toggle_label = if is_open { "Hide files" } else { "Show files" };
    let size = vec2(ui.available_width(), HEIGHT - 2.0);
    let (rect, row) = ui.allocate_exact_size(size, Sense::click());
    let mut buttons = rect;
    buttons.max.x -= 16.0;
    let end = at_end(ui, buttons, |ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        let icon = |ui: &mut egui::Ui, symbol, label| {
            let button = Button::icon(symbol, label).size(Size::Small);
            button.show(ui).clicked()
        };
        let toggle = if is_open {
            Icon::ChevronUp
        } else {
            Icon::ChevronDown
        };
        if has_files && icon(ui, toggle, toggle_label) {
            *wants = Some(Want::Toggle);
        }
        if icon(ui, Icon::FolderOpen, "Open folder") {
            *wants = Some(Want::Open);
        }
        let label = "Ignore folder (never match or show it)";
        if has_files && icon(ui, Icon::EyeOff, label) {
            *wants = Some(Want::Ignore);
        }
        if is_matched && icon(ui, Icon::Link2Off, "Unmatch folder") {
            *wants = Some(Want::Unmatch);
        }
        let look = if is_right { Look::Word } else { Look::Filled };
        let button = Button::new(match_label).look(look).with(Icon::Link2);
        let show = |ui: &mut egui::Ui| button.size(Size::Small).show(ui).clicked();
        if ui.add_enabled_ui(!is_matching, show).inner {
            *wants = Some(Want::Match);
        }
        ui.add_space(6.0);
        matched_to(ui, cx, listed);
    });
    let words = rect.with_max_x(end - 12.0);
    name(
        ui,
        words,
        listed,
        Icon::Folder,
        theme.muted,
        theme.ink(0.05),
    );

    let row = row.hint(folder.dir.to_string_lossy());
    context_menu(&row).show(|ui| {
        if menu_item(ui, Icon::Link2, match_label) {
            *wants = Some(Want::Match);
        }
        if is_matched && menu_item(ui, Icon::Link2Off, "Unmatch folder") {
            *wants = Some(Want::Unmatch);
        }
        if has_files && menu_item(ui, Icon::List, toggle_label) {
            *wants = Some(Want::Toggle);
        }
        if menu_item(ui, Icon::FolderOpen, "Open folder") {
            *wants = Some(Want::Open);
        }
        if has_files {
            menu_line(ui);
            if menu_item(ui, Icon::EyeOff, "Ignore folder") {
                *wants = Some(Want::Ignore);
            }
        }
    });
    if row.clicked() && has_files {
        *wants = Some(Want::Toggle);
    }
}

/// The anime a folder is matched to, from the right.
fn matched_to(ui: &mut egui::Ui, cx: &mut Cx<'_>, listed: &Listed) {
    let theme = Theme::of(ui.ctx());
    let folder = &listed.folder;
    ui.spacing_mut().item_spacing.x = 8.0;
    if !folder.files.is_empty() && folder.new > 0 {
        let new = note_word(ui, &format!("{} new", folder.new), theme.info());
        new.hint("Added since the last scan");
    }
    let unmatched = folder.unmatched();
    if unmatched > 0 && !listed.matches.is_empty() {
        note_word(ui, &format!("{unmatched} unmatched"), theme.warning());
    }
    match listed.matches.as_slice() {
        [] => _ = note_word(ui, "Unmatched", theme.warning()),
        [(id, title, _)] => {
            if cover_link(ui, cx, &listed.cover, title) {
                cx.open(Route::Anime(*id));
            }
        }
        many => {
            for (id, title, count) in many.iter().rev() {
                let word = note_word(ui, &format!("{title} · {count}"), theme.info());
                if word.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    cx.open(Route::Anime(*id));
                }
            }
        }
    }
}

/// An anime's cover and title, to click on.
fn cover_link(ui: &mut egui::Ui, cx: &mut Cx<'_>, cover: &str, title: &str) -> bool {
    const COVER: Vec2 = vec2(24.0, 36.0);
    const SIDE: f32 = 6.0;
    let theme = Theme::of(ui.ctx());
    let font = theme::sans(14.0);
    let title = fit_text(ui.painter(), title, font, theme.ink(0.85), 256.0, 1);
    let size = vec2(COVER.x + 8.0 + title.size().x + 2.0 * SIDE, 44.0);
    let (rect, link) = ui.allocate_exact_size(size, Sense::click());
    let painter = ui.painter();
    if link.hovered() {
        painter.rect_filled(rect, 8.0, theme.ink(0.05));
    }
    let at = rect.left_center() + vec2(SIDE, -COVER.y / 2.0);
    let picture = Rect::from_min_size(at, COVER);
    painter.rect_filled(picture, 4.0, theme.surface);
    paint_picture(ui, cx.images, cover, picture, 4.0, 1.0);
    let at = pos2(
        picture.right() + 8.0,
        rect.center().y - title.size().y / 2.0,
    );
    ui.painter().galley(at, title, theme.text);
    link.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A folder's icon and name, and what's in it or why that can't be played.
fn name(ui: &egui::Ui, rect: Rect, listed: &Listed, symbol: Icon, color: Color32, ground: Color32) {
    let theme = Theme::of(ui.ctx());
    let folder = &listed.folder;
    let painter = ui.painter();
    let center = rect.left_center() + vec2(32.0, 0.0);
    let tile = Rect::from_center_size(center, Vec2::splat(40.0));
    painter.rect_filled(tile, 10.0, ground);
    paint_icon(painter, center, symbol, 20.0, color);
    let at = pos2(tile.right() + 12.0, rect.center().y - 12.0);
    let (font, width) = (theme::semibold(16.0), rect.right() - at.x);
    paint_middle(painter, at, &folder.label, font, theme.text, width);
    let (facts, color) = if !folder.is_usable() {
        (
            folder.problem.clone(),
            theme.warning_link().gamma_multiply(0.8),
        )
    } else if folder.files.is_empty() {
        let videos = count(folder.new, "video");
        (format!("{videos} · not scanned yet"), theme.faint)
    } else {
        let files = count(folder.files.len(), "file");
        (
            format!("{files} · {}", file_size(folder.size())),
            theme.faint,
        )
    };
    let at = at + vec2(0.0, 25.5);
    paint_middle(painter, at, &facts, theme::sans(12.0), color, width);
}

/// A folder there's nothing to match in, and why.
fn without_videos(ui: &mut egui::Ui, cx: &Cx<'_>, listed: &Listed) {
    if is_unseen(ui, HEIGHT) {
        return;
    }
    let folder = &listed.folder;
    let theme = Theme::of(ui.ctx());
    ui.push_id(&folder.dir, |ui| {
        let size = vec2(ui.available_width(), HEIGHT);
        let (rect, row) = ui.allocate_exact_size(size, Sense::click());
        let line = theme.line();
        ui.painter()
            .rect_stroke(rect, 12.0, line, StrokeKind::Inside);
        let mut opens = false;
        let end = at_end(ui, rect.shrink2(vec2(17.0, 0.0)), |ui| {
            let button = Button::icon(Icon::FolderOpen, "Open folder").size(Size::Small);
            opens = button.show(ui).clicked();
        });
        let amber = theme.warning();
        let words = rect.with_max_x(end - 12.0);
        let ground = amber.gamma_multiply(0.1);
        name(ui, words, listed, Icon::TriangleAlert, amber, ground);
        let row = row.hint(folder.dir.to_string_lossy());
        context_menu(&row).show(|ui| {
            opens |= menu_item(ui, Icon::FolderOpen, "Open folder");
        });
        if opens {
            open(cx, &folder.dir);
        }
    });
}

fn open(cx: &Cx<'_>, folder: &Path) {
    if let Err(e) = process::open_folder(folder) {
        cx.backend.notify(NoticeKind::Error, e.0);
    }
}
