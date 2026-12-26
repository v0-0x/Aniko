//! The user's data as one file, and back.

use std::sync::Arc;

use egui::RichText;
use lucide_icons::Icon;

use super::toggle;
use crate::backend::NoticeKind;
use crate::backup::{self, Backup};
use crate::jobs::Task;
use crate::ui::cx::Cx;
use crate::ui::theme;
use crate::ui::widgets::{Look, button, dialog, line, loading, muted};
use crate::util::format::ago;

#[derive(Default)]
pub struct BackupSection {
    has_logins: bool,
    /// Saving or restoring one.
    working: Option<Task<bool>>,
    /// Choosing one to restore, and reading it.
    opening: Option<Task<Option<Backup>>>,
    /// The one chosen.
    chosen: Option<Arc<Backup>>,
}

impl BackupSection {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        if self.working.as_ref().is_some_and(|w| w.take().is_some()) {
            self.working = None;
        }
        if let Some(backup) = self.opening.as_ref().and_then(Task::take) {
            self.opening = None;
            self.chosen = backup.map(Arc::new);
        }
        let is_free = self.working.is_none() && self.opening.is_none();

        ui.label(RichText::new("Make a backup").font(theme::medium(14.0)));
        muted(
            ui,
            "Your settings, watch history, list, playlists, extensions and rules in one file. \
             Not your videos.",
        );
        ui.add_space(8.0);
        let help = "Your AniList login and the torrent clients' passwords. Keep the file to yourself then.";
        toggle(ui, "With your logins", help, &mut self.has_logins);
        ui.add_enabled_ui(is_free, |ui| {
            if button(ui, Look::Filled, Some(Icon::Save), "Save a backup…").clicked() {
                self.save(cx);
            }
        });
        ui.add_space(26.0);

        ui.label(RichText::new("Put one back").font(theme::medium(14.0)));
        muted(
            ui,
            "One of Sabiko's or Aniko's. It's merged with what's here: what you did later stays.",
        );
        ui.add_space(8.0);
        ui.add_enabled_ui(is_free, |ui| {
            let icon = Some(Icon::FolderOpen);
            if button(ui, Look::Word, icon, "Choose a backup…").clicked() {
                self.open(cx);
            }
        });
        self.restore_dialog(ui, cx);
    }

    fn save(&mut self, cx: &Cx<'_>) {
        let has_logins = self.has_logins;
        self.working = Some(cx.backend.attempt(move |b| {
            let file = rfd::FileDialog::new()
                .set_file_name(backup::file_name())
                .save_file();
            if let Some(file) = file {
                Backup::new(&b.db, &b.settings(), has_logins)?.save(&file)?;
                b.notify(NoticeKind::Success, format!("Saved {}", file.display()));
            }
            Ok(())
        }));
    }

    fn open(&mut self, cx: &Cx<'_>) {
        self.opening = Some(cx.backend.run(|b| {
            let files = rfd::FileDialog::new().add_filter("Backups", &["json"]);
            let read = Backup::open(&files.pick_file()?);
            read.inspect_err(|e| b.notify(NoticeKind::Error, e.to_string()))
                .ok()
        }));
    }

    fn restore_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>) {
        let Some(backup) = self.chosen.clone() else {
            return;
        };
        let mut is_done = false;
        let shown = dialog(ui.ctx(), "restore", "Put this backup back?", 460.0, |ui| {
            let made = format!("From {}, {}.", backup.origin(), ago(backup.created_at));
            muted(ui, made);
            ui.add_space(4.0);
            for content in backup.contents() {
                ui.label(format!("•  {content}"));
            }
            ui.add_space(4.0);
            muted(
                ui,
                "Sabiko starts again after. What's here now is kept too.",
            );
            ui.add_space(10.0);
            if self.working.is_some() {
                return loading(ui);
            }
            line(ui, |ui| {
                if button(ui, Look::Filled, None, "Put it back").clicked() {
                    let backup = Arc::clone(&backup);
                    self.working = Some(cx.backend.attempt(move |b| {
                        backup::restore(b, &backup)?;
                        b.restart();
                        Ok(())
                    }));
                }
                is_done = button(ui, Look::Word, None, "Cancel").clicked();
            });
        });
        if is_done || shown.should_close() && self.working.is_none() {
            self.chosen = None;
        }
    }
}
