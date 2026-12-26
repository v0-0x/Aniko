//! What Sabiko keeps on the disk, and what it said of itself.

use std::fs;

use egui::{RichText, ScrollArea};
use lucide_icons::Icon;

use super::backup::BackupSection;
use super::{looking, setting};
use crate::backend::NoticeKind;
use crate::jobs::Task;
use crate::paths;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Look, button};
use crate::util::format::{count, file_size};
use crate::util::process::open_folder;
use crate::util::{Result, log};

/// How much is kept that can be got again.
#[derive(Debug, Clone, Copy, Default)]
struct Kept {
    entries: usize,
    pictures: usize,
    bytes: u64,
}

impl Kept {
    fn count(db: &crate::db::Db) -> Self {
        let files = fs::read_dir(paths::image_cache_dir()).into_iter().flatten();
        let sizes = files.filter_map(|file| Some(file.ok()?.metadata().ok()?.len()));
        let (pictures, bytes) = sizes.fold((0, 0), |(n, sum), size| (n + 1, sum + size));
        Self {
            entries: db.count_cached(),
            pictures,
            bytes,
        }
    }
}

fn delete_pictures() -> Result<()> {
    for file in fs::read_dir(paths::image_cache_dir())? {
        fs::remove_file(file?.path())?;
    }
    Ok(())
}

#[derive(Default)]
pub struct DataSection {
    backup: BackupSection,
    kept: Option<Kept>,
    counting: Option<Task<Kept>>,
    /// The history is cleared by one more click.
    asks_to_forget: bool,
}

impl DataSection {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        if looking::shows(ui, "backup restore save export import logins") {
            self.backup.show(ui, cx);
        }
        looking::part(ui, "On the disk");
        let dir = paths::data_dir();
        let help = "Your list, history, settings and extensions.";
        setting(ui, "Data folder", help, |ui| {
            if button(ui, Look::Word, Some(Icon::FolderOpen), "Open").clicked() {
                let dir = dir.clone();
                cx.backend.attempt(move |_| open_folder(&dir));
            }
            ui.label(RichText::new(dir.to_string_lossy()).font(theme::mono(12.0)));
        });
        self.history(ui, cx);
        self.cache(ui, cx);
        looking::part(ui, "Log");
        if looking::shows(ui, "log errors debug") {
            show_log(ui);
        }
    }

    fn history(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        let help = "What was watched here and where it stopped, for Continue watching and Stats. Your list stays as it is.";
        setting(ui, "Watch history", help, |ui| {
            if !self.asks_to_forget {
                let clear = button(ui, Look::Word, Some(Icon::Trash), "Clear");
                self.asks_to_forget = clear.clicked();
                return;
            }
            if button(ui, Look::Word, None, "Keep it").clicked() {
                self.asks_to_forget = false;
            }
            if button(ui, Look::Filled, Some(Icon::Trash), "Clear all of it").clicked() {
                self.asks_to_forget = false;
                cx.backend.attempt(|b| {
                    b.history.clear()?;
                    b.changed();
                    b.notify(NoticeKind::Success, "The watch history is empty");
                    Ok(())
                });
            }
        });
    }

    fn cache(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        if let Some(kept) = self.counting.as_ref().and_then(Task::take) {
            self.counting = None;
            self.kept = Some(kept);
        }
        if self.kept.is_none() && self.counting.is_none() {
            self.counting = Some(cx.backend.run(|b| Kept::count(&b.db)));
        }
        let kept = self.kept.unwrap_or_default();
        let mut is_cleared = false;
        let help = format!(
            "{} from AniList and others, to be there at once and offline.",
            count(kept.entries, "answer")
        );
        setting(ui, "Cache", &help, |ui| {
            if button(ui, Look::Word, Some(Icon::Trash), "Clear").clicked() {
                is_cleared = true;
                cx.backend.attempt(|b| {
                    b.db.clear_cache()?;
                    b.changed();
                    b.notify(NoticeKind::Success, "The cache is empty");
                    Ok(())
                });
            }
        });
        let help = format!(
            "{}, {}: covers, banners and episodes.",
            count(kept.pictures, "picture"),
            file_size(kept.bytes.cast_signed())
        );
        setting(ui, "Pictures", &help, |ui| {
            if button(ui, Look::Word, Some(Icon::Trash), "Delete").clicked() {
                is_cleared = true;
                cx.backend.attempt(|b| {
                    delete_pictures()?;
                    let text = "The pictures are gone. They come back as they're needed.";
                    b.notify(NoticeKind::Success, text);
                    Ok(())
                });
            }
        });
        if is_cleared {
            // Counted after that, as workers take jobs in order, or nearly.
            self.kept = None;
            self.counting = None;
        }
    }
}

fn show_log(ui: &mut egui::Ui) {
    let lines = log::lines();
    if lines.is_empty() {
        looking::note(ui, "Nothing went wrong since Sabiko started.");
        return;
    }
    let theme = Theme::of(ui.ctx());
    let copy = button(ui, Look::Word, Some(Icon::Copy), "Copy");
    if copy.clicked() {
        ui.copy_text(lines.join("\n"));
    }
    let frame = egui::Frame::new()
        .fill(theme.surface)
        .corner_radius(theme::RADIUS)
        .inner_margin(12);
    frame.show(ui, |ui| {
        let list = ScrollArea::vertical()
            .max_height(320.0)
            .stick_to_bottom(true);
        list.auto_shrink([false, true]).show(ui, |ui| {
            for line in &lines {
                ui.label(RichText::new(line).font(theme::mono(11.5)));
            }
        });
    });
}
