//! The user's data as one file, and back.

use std::sync::Arc;

use egui::Ui;

use super::fields::folder;
use super::looking;
use super::rows::{paragraph, setting, setting_below, toggle};
use crate::backend::NoticeKind;
use crate::backup::{self, Backup, schedule};
use crate::jobs::Task;
use crate::settings::{BackupEvery, BackupSettings};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Look, Size, dialog, dialog_buttons, dialog_note, dropdown_of};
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
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx<'_>, settings: &mut BackupSettings) {
        if self.working.as_ref().is_some_and(|w| w.take().is_some()) {
            self.working = None;
        }
        if let Some(backup) = self.opening.as_ref().and_then(Task::take) {
            self.opening = None;
            self.chosen = backup.map(Arc::new);
        }
        let is_free = self.working.is_none() && self.opening.is_none();
        let about =
            "Settings, watch history, list, auto downloader rules and extensions in one file.";
        looking::group(ui, "Backup", about, |ui| {
            let help = "AniList login and torrent client passwords. Keep that backup private.";
            let has_logins = &mut self.has_logins;
            toggle(ui, "Include logins and passwords", help, has_logins);
            let small = |ui: &mut Ui, label: &str| {
                let button = Button::new(label).size(Size::Small);
                let show = |ui: &mut Ui| button.show(ui).clicked();
                ui.add_enabled_ui(is_free, show).inner
            };
            setting(ui, "Make a backup", "", |ui| {
                if small(ui, "Save a backup…") {
                    self.save(cx);
                }
            });
            let help = "Merged with what's here. Aniko restarts after.";
            setting(ui, "Restore a backup", help, |ui| {
                if small(ui, "Choose a backup…") {
                    self.open(cx);
                }
            });
        });
        automatic(ui, cx, settings);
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
            let files = rfd::FileDialog::new()
                .add_filter("Backups", &["json"])
                .set_directory(schedule::dir(&b.settings().backup));
            let read = Backup::open(&files.pick_file()?);
            read.inspect_err(|e| b.notify(NoticeKind::Error, e.to_string()))
                .ok()
        }));
    }

    fn restore_dialog(&mut self, ui: &Ui, cx: &Cx<'_>) {
        let Some(backup) = self.chosen.clone() else {
            return;
        };
        let mut is_done = false;
        let shown = dialog(ui.ctx(), "restore", "Restore this backup?", 510.0, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let theme = Theme::of(ui.ctx());
            let made = format!("From {}, {}.", backup.origin(), ago(backup.created_at));
            dialog_note(ui, &made);
            for content in backup.contents() {
                let text = format!("•  {content}");
                paragraph(ui, &text, theme::sans(14.0), theme.text, 20.0);
                ui.add_space(4.0);
            }
            ui.add_space(8.0);
            let text = "It's merged with what's here. Newer positions and list entries stay. \
                        The current data is saved first in Aniko's data folder. Aniko restarts after.";
            paragraph(ui, text, theme::sans(14.0), theme.muted, 20.0);
            dialog_buttons(ui, |ui| {
                let button = Button::new("Restore").look(Look::Filled);
                if button.loading(self.working.is_some()).show(ui).clicked() {
                    let backup = Arc::clone(&backup);
                    self.working = Some(cx.backend.attempt(move |b| {
                        backup::restore(b, &backup)?;
                        b.restart();
                        Ok(())
                    }));
                }
                is_done = Button::new("Cancel").look(Look::Quiet).show(ui).clicked();
            });
        });
        if (is_done || shown.should_close()) && self.working.is_none() {
            self.chosen = None;
        }
    }
}

/// Those Aniko makes by itself.
fn automatic(ui: &mut Ui, cx: &Cx<'_>, settings: &mut BackupSettings) {
    const EVERY: [(BackupEvery, &str); 4] = [
        (BackupEvery::Never, "Never"),
        (BackupEvery::Day, "Every day"),
        (BackupEvery::Week, "Every week"),
        (BackupEvery::Month, "Every month"),
    ];
    let about = "Made while Aniko runs, without logins and passwords. The newest 8 are kept.";
    looking::group(ui, "Automatic backups", about, |ui| {
        let last = schedule::last(&cx.backend.db);
        let help = last.map_or("None made yet".to_owned(), |at| {
            format!("Last one: {}", ago(at))
        });
        setting(ui, "Back up", &help, |ui| {
            dropdown_of(ui, "every", 144.0, &mut settings.every, &EVERY);
        });
        if settings.every != BackupEvery::Never {
            let help =
                "Choose another drive or a synced folder to still have them if this drive breaks.";
            setting_below(ui, "Backup folder", help, |ui| {
                let own = schedule::dir(&BackupSettings::default());
                folder(
                    ui,
                    cx,
                    &mut settings.dir,
                    &own.to_string_lossy(),
                    f32::INFINITY,
                );
            });
        }
    });
}
