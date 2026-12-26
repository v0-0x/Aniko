//! Matching files to an anime by hand: which anime, then which episodes.

use std::sync::Arc;

use egui::{Context, DragValue, RichText, ScrollArea, Sense, pos2, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::dialogs::Dialog;
use super::folder_picker::FolderPicker;
use super::media_picker::{MediaPicker, Picked, paint_media};
use super::theme::{self, Theme};
use super::widgets::{Look, button, choices, dialog, line, muted, paint_line};
use crate::anilist::Media;
use crate::library::{Kind, LocalFile, Numbering, natural_order};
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
            step: Step::Anime(MediaPicker::new(title)),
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
}

impl Dialog for MatchFiles {
    fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        match (&mut self.step, &self.of) {
            (Step::Folders(picker), Some(media)) => {
                let title = format!("Add files to {}", cx.title(media));
                let mut files = None;
                let shown = dialog(ui, "pick folders", &title, 560.0, |ui| {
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

impl MatchFiles {
    fn show_confirm(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        let Step::Confirm(confirm) = &mut self.step else {
            return false;
        };
        let mut is_done = false;
        let mut looks_again = false;
        let shown = dialog(ui, "confirm match", "Check the episodes", 620.0, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let size = vec2(ui.available_width(), 72.0);
            let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
            paint_media(ui, cx, &confirm.media, rect);
            confirm.numbering(ui, &self.files);
            confirm.preview(ui, &self.files);
            line(ui, |ui| {
                let label = format!("Match {}", count(self.files.len(), "file"));
                is_done = button(ui, Look::Filled, Some(Icon::Link2), &label).clicked();
                looks_again = self.of.is_none()
                    && button(ui, Look::Word, None, "Choose another anime").clicked();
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

impl Confirm {
    /// Where the episodes' numbers come from.
    fn numbering(&mut self, ui: &mut egui::Ui, files: &[LocalFile]) {
        let before = self.numbering;
        let shift = match self.numbering {
            Numbering::Shifted(by) => by,
            _ => 0,
        };
        let options = [
            (Numbering::Names, "As their names say"),
            (Numbering::Shifted(shift), "Shifted"),
            (Numbering::InOrder, "1, 2, 3… in order"),
        ];
        line(ui, |ui| {
            choices(ui, &mut self.numbering, &options);
            if let Numbering::Shifted(by) = &mut self.numbering {
                muted(ui, "by");
                ui.add(DragValue::new(by).range(-9999..=9999));
            }
        });
        if self.numbering != before {
            self.episodes = self.numbering.episodes(files, &self.media);
        }
        let total = self.media.episodes.unwrap_or(0);
        let above = self
            .episodes
            .iter()
            .filter(|n| total > 0 && **n > total)
            .count();
        if above > 0 {
            let theme = Theme::of(ui.ctx());
            let verb = if above == 1 { "has" } else { "have" };
            let text = format!(
                "{} {verb} a number above {total}, the last episode. Shift them down?",
                count(above, "file")
            );
            ui.label(RichText::new(text).size(13.0).color(theme.accent));
        }
    }

    fn preview(&self, ui: &mut egui::Ui, files: &[LocalFile]) {
        const HEIGHT: f32 = 28.0;
        let theme = Theme::of(ui.ctx());
        let total = self.media.episodes.unwrap_or(0);
        let area = ScrollArea::vertical().max_height(9.0 * HEIGHT);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            area.show_rows(ui, HEIGHT, files.len(), |ui, seen| {
                for (file, episode) in files[seen.clone()].iter().zip(&self.episodes[seen]) {
                    let size = vec2(ui.available_width(), HEIGHT);
                    let (rect, row) = ui.allocate_exact_size(size, Sense::hover());
                    let painter = ui.painter();
                    let at = pos2(rect.left(), rect.top() + 6.0);
                    let width = rect.width() - 110.0;
                    let font = theme::sans(13.0);
                    paint_line(painter, at, &file.name(), font, theme.muted, width);
                    let color = if total > 0 && *episode > total {
                        theme::BAD
                    } else {
                        theme.text
                    };
                    let at = pos2(rect.right() - 100.0, at.y);
                    let number = number_name(file, *episode);
                    paint_line(painter, at, &number, theme::medium(13.0), color, 100.0);
                    row.on_hover_text(file.path.to_string_lossy());
                }
            });
        });
    }
}

/// What a file is of its anime, in a word or two.
pub fn number_name(file: &LocalFile, episode: i32) -> String {
    match (file.kind, episode) {
        (Kind::Extra, _) => "Extra".to_owned(),
        (Kind::Special, 0) => "Special".to_owned(),
        (Kind::Special, n) => format!("Special {n}"),
        (Kind::Main, 0) => "No number".to_owned(),
        (Kind::Main, n) => format!("Episode {n}"),
    }
}
