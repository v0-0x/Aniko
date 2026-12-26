//! Files in rows, of which some can be chosen.

use std::collections::HashSet;
use std::path::PathBuf;

use egui::{CursorIcon, Popup, Rect, Sense, pos2, vec2};
use lucide_icons::Icon;

use crate::library::LocalFile;
use crate::ui::cx::{Action, Cx};
use crate::ui::match_files::number_name;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Look, button, check_box, line, menu_item, paint_line};
use crate::util::format::file_size;

/// The files chosen for what's done next.
#[derive(Default)]
pub struct Chosen(HashSet<PathBuf>);

impl Chosen {
    /// Those of `files` that are chosen.
    pub fn of(&self, files: &[LocalFile]) -> Vec<LocalFile> {
        let is_chosen = |f: &&LocalFile| self.0.contains(&f.path);
        files.iter().filter(is_chosen).cloned().collect()
    }

    /// What there is to do with those chosen, if any are.
    pub fn buttons(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, files: &[LocalFile]) {
        let chosen = self.of(files);
        if chosen.is_empty() {
            return;
        }
        let is_matched = chosen.iter().any(|f| f.media_id != 0);
        let mut is_done = false;
        line(ui, |ui| {
            let label = format!("Match {} chosen…", chosen.len());
            if button(ui, Look::Word, Some(Icon::Link2), &label).clicked() {
                cx.actions.push(Action::MatchFiles(chosen.clone()));
                is_done = true;
            }
            if is_matched && button(ui, Look::Word, Some(Icon::Link2Off), "Unmatch").clicked() {
                cx.backend.unmatch_files(chosen.clone());
                is_done = true;
            }
            if button(ui, Look::Word, Some(Icon::EyeOff), "Ignore").clicked() {
                cx.backend.ignore_files(chosen.clone());
                is_done = true;
            }
        });
        if is_done {
            for file in &chosen {
                self.0.remove(&file.path);
            }
        }
    }

    /// A file that can be chosen, with a menu of its own.
    pub fn row(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, file: &LocalFile) {
        let theme = Theme::of(ui.ctx());
        let size = vec2(ui.available_width(), 32.0);
        let (rect, row) = ui.allocate_exact_size(size, Sense::click());
        if !ui.is_rect_visible(rect) {
            return;
        }
        if row.hovered() {
            ui.painter()
                .rect_filled(rect, theme::RADIUS, theme.ink(0.05));
        }
        let square = Rect::from_min_size(rect.min + vec2(10.0, 2.0), vec2(28.0, 28.0));
        let is_on = self.0.contains(&file.path);
        let name = file.name();
        if (check_box(ui, square, is_on, &name) || row.clicked()) && !self.0.remove(&file.path) {
            self.0.insert(file.path.clone());
        }
        let painter = ui.painter();
        let facts = facts(file);
        let facts = painter.layout_no_wrap(facts, theme::sans(12.5), theme.faint);
        let end = rect.right() - facts.size().x - 10.0;
        let at = pos2(square.right() + 8.0, rect.top() + 7.0);
        painter.galley(pos2(end, at.y), facts, theme.faint);
        let (font, width) = (theme::sans(13.0), end - at.x - 14.0);
        paint_line(painter, at, &name, font, theme.text, width);

        let row = row.on_hover_cursor(CursorIcon::PointingHand);
        Popup::context_menu(&row).show(|ui| {
            if menu_item(ui, Icon::Link2, "Match…") {
                cx.actions.push(Action::MatchFiles(vec![file.clone()]));
            }
            if file.media_id != 0 && menu_item(ui, Icon::Link2Off, "Unmatch") {
                cx.backend.unmatch_files(vec![file.clone()]);
            }
            if menu_item(ui, Icon::EyeOff, "Ignore") {
                cx.backend.ignore_files(vec![file.clone()]);
            }
        });
    }
}

fn facts(file: &LocalFile) -> String {
    // Without an anime, there's only what its name says.
    let number = match (file.media_id, file.parsed.episode) {
        (0, n) if n >= 0 && file.parsed.season > 0 => {
            format!("Season {}, episode {n}", file.parsed.season)
        }
        (0, n) if n >= 0 => format!("Episode {n}"),
        (0, _) => String::new(),
        _ => number_name(file, file.episode),
    };
    let by_hand = if file.locked && file.media_id != 0 {
        "matched by hand"
    } else {
        ""
    };
    let facts = [
        number,
        by_hand.to_owned(),
        file.parsed.release_group.clone(),
        file_size(file.size),
    ];
    let facts = facts.into_iter().filter(|fact| !fact.is_empty());
    facts.collect::<Vec<_>>().join(" · ")
}
