//! Matching files to an anime by hand: which anime, then which episodes.

use std::sync::Arc;

use egui::{Align2, Context, CursorIcon, Sense, StrokeKind, UiBuilder, pos2, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::dialogs::Dialog;
use super::folder_picker::FolderPicker;
use super::media_picker::{MediaPicker, Picked, facts, paint_media};
use super::theme::{self, Theme};
use super::widgets::{
    Hint, Look, NumberField, button, dialog, dialog_buttons, dialog_note, dialog_scrolled,
    framed_rows, paint_icon, paint_middle, radio, scrolled_at, words,
};
use crate::anilist::Media;
use crate::library::{LocalFile, Numbering, natural_order};
use crate::util::format::count;

pub struct MatchFiles {
    files: Vec<LocalFile>,
    /// The anime they're for, when that's what it started with.
    of: Option<Arc<Media>>,
    step: Step,
}

enum Step {
    Folders(FolderPicker),
    Anime(MediaPicker),
    Confirm(Confirm),
}

struct Confirm {
    media: Arc<Media>,
    numbering: Numbering,
    /// What that makes each file, in their order.
    episodes: Vec<i32>,
}

impl MatchFiles {
    /// Finds the anime of files.
    pub fn new(files: Vec<LocalFile>) -> Self {
        let mut titles = files.iter().map(LocalFile::title);
        let title = titles.find(|t| !t.is_empty()).unwrap_or_default();
        Self {
            step: Step::Anime(MediaPicker::new(title).note("Later scans keep this match.")),
            of: None,
            files,
        }
    }

    /// Finds the files of an anime.
    pub fn of(media: Arc<Media>) -> Self {
        Self {
            files: Vec::new(),
            of: Some(media),
            step: Step::Folders(FolderPicker::default()),
        }
    }

    fn confirm(&mut self, media: Arc<Media>) {
        self.files
            .sort_by(|a, b| natural_order(&a.name(), &b.name()));
        let numbering = Numbering::suggest(&self.files, &media);
        self.step = Step::Confirm(Confirm {
            episodes: numbering.episodes(&self.files, &media),
            media,
            numbering,
        });
    }

    fn show_confirm(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        let Step::Confirm(confirm) = &mut self.step else {
            return false;
        };
        let mut is_done = false;
        let mut looks_again = false;
        let shown = dialog(ui, "confirm match", "Confirm match", 672.0, |ui| {
            dialog_note(ui, "Check the episode numbers before saving.");
            dialog_scrolled(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 8.0;
                confirm.show_media(ui, cx);
                ui.add_space(12.0);
                confirm.choose_numbering(ui, &self.files);
                ui.add_space(12.0);
                confirm.preview(ui, &self.files);
            });
            dialog_buttons(ui, |ui| {
                let label = format!("Match {}", count(self.files.len(), "file"));
                is_done = button(ui, Look::Filled, Some(Icon::Link2), &label).clicked();
                looks_again = self.of.is_none()
                    && button(ui, Look::Quiet, None, "Pick another anime").clicked();
            });
        });
        if is_done {
            let files = std::mem::take(&mut self.files);
            let media = Arc::clone(&confirm.media);
            cx.backend.match_files(files, media, confirm.numbering);
        } else if looks_again {
            *self = Self::new(std::mem::take(&mut self.files));
            return true;
        }
        !is_done && !shown.should_close()
    }
}

impl Dialog for MatchFiles {
    fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        match (&mut self.step, &self.of) {
            (Step::Folders(picker), Some(media)) => {
                let title = format!("Add files to {}", cx.title(media));
                let mut files = None;
                let shown = dialog(ui, "pick folders", &title, 672.0, |ui| {
                    dialog_note(ui, "Pick the folders that hold this anime.");
                    files = picker.show(ui, cx, media);
                });
                if let Some(files) = files {
                    self.files = files;
                    self.confirm(Arc::clone(media));
                    return true;
                }
                !shown.should_close()
            }
            (Step::Folders(_), None) => false,
            (Step::Anime(picker), _) => {
                let title = format!("Match {} to…", count(self.files.len(), "file"));
                match picker.show(ui, cx, &title) {
                    Some(Picked::Media(media)) => self.confirm(media),
                    Some(Picked::Nothing) => return false,
                    None => {}
                }
                true
            }
            (Step::Confirm(_), _) => self.show_confirm(ui, cx),
        }
    }
}

impl Confirm {
    /// The anime they're matched to.
    fn show_media(&self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let theme = Theme::of(ui.ctx());
        let size = vec2(ui.available_width(), 106.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let ground = theme.surface.gamma_multiply(0.6);
        let line = theme.line();
        ui.painter()
            .rect(rect, 10.0, ground, line, StrokeKind::Inside);
        let facts = facts(&self.media, "episodes");
        paint_media(ui, cx, &self.media, &facts, rect.shrink(13.0));
    }

    /// Where the episodes' numbers come from.
    fn choose_numbering(&mut self, ui: &mut egui::Ui, files: &[LocalFile]) {
        let before = self.numbering;
        let theme = Theme::of(ui.ctx());
        let title = "Episode numbers";
        words(ui, title, theme::medium(14.0), theme.text, 20.0);
        let shift = match self.numbering {
            Numbering::Shifted(by) => by,
            _ => 0,
        };
        for (option, label) in [
            (Numbering::Names, "From the file names"),
            (Numbering::Shifted(shift), "Shift the numbers"),
            (Numbering::InOrder, "1, 2, 3… in file-name order"),
        ] {
            if self.choice(ui, option, label) {
                self.numbering = option;
            }
        }
        if self.numbering != before {
            self.episodes = self.numbering.episodes(files, &self.media);
        }
        let total = self.media.episodes.unwrap_or(0);
        let above = self.episodes.iter().filter(|n| total > 0 && **n > total);
        let above = above.count();
        if above > 0 {
            let verb = if above == 1 { "gets" } else { "get" };
            let text = format!(
                "{} {verb} an episode number above {total}. Shift the numbers down if needed.",
                count(above, "file")
            );
            words(ui, text, theme::sans(12.0), theme.warning(), 16.0);
        }
    }

    /// One way to number them. Says whether it's chosen now.
    fn choice(&mut self, ui: &mut egui::Ui, option: Numbering, label: &str) -> bool {
        const FIELD: f32 = 80.0;
        let theme = Theme::of(ui.ctx());
        let is_on = self.numbering == option;
        let by = match &mut self.numbering {
            Numbering::Shifted(by) if is_on => Some(by),
            _ => None,
        };
        let height = if by.is_some() { 58.0 } else { 42.0 };
        let size = vec2(ui.available_width(), height);
        let (rect, row) = ui.allocate_exact_size(size, Sense::click());
        let (line, ground) = if is_on {
            let accent = theme.accent;
            (accent.gamma_multiply(0.5), accent.gamma_multiply(0.16))
        } else {
            let hover = if row.hovered() { 0.03 } else { 0.0 };
            (theme.thin, theme.ink(hover))
        };
        ui.painter()
            .rect(rect, 10.0, ground, (1.0, line), StrokeKind::Inside);
        let inner = rect.shrink2(vec2(13.0, 1.0));
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        let builder = UiBuilder::new()
            .id_salt(label)
            .max_rect(inner)
            .layout(layout);
        let mut inner = ui.new_child(builder);
        let is_clicked = radio(&mut inner, is_on, label);
        if let Some(by) = by {
            inner.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                NumberField::new("by", FIELD, -9999..=9999).show(ui, by);
                let by = egui::RichText::new("by").font(theme::sans(12.0));
                ui.label(by.color(theme.muted));
            });
        }
        let row = row.on_hover_cursor(CursorIcon::PointingHand);
        is_clicked || row.clicked() && !is_on
    }

    fn preview(&self, ui: &mut egui::Ui, files: &[LocalFile]) {
        const NUMBER: f32 = 96.0;
        let theme = Theme::of(ui.ctx());
        let total = self.media.episodes.unwrap_or(0);
        scrolled_at(256.0).show(ui, |ui| {
            framed_rows(ui, 37.0, files.len(), |ui, index| {
                let (file, episode) = (&files[index], self.episodes[index]);
                let rect = ui.max_rect().shrink2(vec2(12.0, 0.0));
                let row = ui.interact(rect, ui.scope_id().with("row"), Sense::hover());
                let painter = ui.painter();
                let color = if total > 0 && episode > total {
                    theme.warning()
                } else {
                    theme.text
                };
                let (at, number) = (rect.right_center(), file.number_name(episode));
                let font = theme::semibold(14.0);
                painter.text(at, Align2::RIGHT_CENTER, number, font, color);
                let at = pos2(rect.right() - NUMBER - 19.0, rect.center().y);
                paint_icon(painter, at, Icon::ArrowRight, 14.0, theme.faint);
                let (width, font) = (at.x - 19.0 - rect.left(), theme::sans(14.0));
                let (at, name) = (rect.left_center(), file.name());
                paint_middle(painter, at, &name, font, theme.ink(0.85), width);
                row.hint(file.path.to_string_lossy());
            });
        });
    }
}
