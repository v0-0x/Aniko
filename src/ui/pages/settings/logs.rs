//! What's kept only to be quick, and what Aniko said of itself.

use egui::{Align, Layout, RichText, Stroke, Ui};
use lucide_icons::Icon;

use super::looking;
use super::rows::{Row, paragraph};
use crate::backend::NoticeKind;
use crate::jobs::Task;
use crate::kept::{Kept, delete_pictures};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Look, Size, scrolled_at};
use crate::util::format::{count, file_size};
use crate::util::log;

#[derive(Default)]
pub struct LogsSection {
    kept: Option<Kept>,
    counting: Option<Task<Kept>>,
}

impl LogsSection {
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        self.cache(ui, cx);
        if looking::shows(ui, &["Logs errors debug copy"]) {
            show_log(ui);
        }
    }

    fn cache(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        if let Some(kept) = self.counting.as_ref().and_then(Task::take) {
            self.counting = None;
            self.kept = Some(kept);
        }
        if self.kept.is_none() && self.counting.is_none() {
            self.counting = Some(cx.backend.run(|b| Kept::count(&b.db)));
        }
        let kept = self.kept.unwrap_or_default();
        let mut is_cleared = false;
        let clear = |ui: &mut Ui, label: &str| {
            let button = Button::new(label).look(Look::Danger).size(Size::Small);
            button.with(Icon::Trash2).show(ui).clicked()
        };
        let about = "AniList data, episode metadata and search results.";
        looking::group(ui, "Cache", about, |ui| {
            let entries = if kept.answers == 1 {
                "entry"
            } else {
                "entries"
            };
            let name = format!("{} cached {entries}", kept.answers);
            Row::new(&name).id("entries").beside(ui, |ui| {
                if clear(ui, "Clear cache") {
                    is_cleared = true;
                    cx.backend.attempt(|b| {
                        b.db.clear_cache()?;
                        b.changed();
                        b.notify(NoticeKind::Success, "Cache cleared");
                        Ok(())
                    });
                }
            });
            let name = format!(
                "Artwork: {} ({})",
                count(kept.pictures, "image"),
                file_size(kept.bytes.cast_signed())
            );
            let help = "Covers, banners and episode thumbnails";
            Row::new(&name).help(help).id("artwork").beside(ui, |ui| {
                if clear(ui, "Clear artwork") {
                    is_cleared = true;
                    cx.backend.attempt(|b| {
                        delete_pictures()?;
                        let text = "Artwork cache cleared. Covers will download again.";
                        b.notify(NoticeKind::Success, text);
                        Ok(())
                    });
                }
            });
        });
        if is_cleared {
            // Counted after that, as workers take jobs in order, or nearly.
            self.kept = None;
            self.counting = None;
        }
    }
}

fn show_log(ui: &mut Ui) {
    let lines = log::lines();
    let theme = Theme::of(ui.ctx());
    let size = egui::vec2(ui.available_width(), 32.0);
    let layout = Layout::right_to_left(Align::Center);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        let copy = Button::new("Copy").look(Look::Quiet).size(Size::Small);
        let has_any = !lines.is_empty();
        if ui
            .add_enabled_ui(has_any, |ui| copy.show(ui))
            .inner
            .clicked()
        {
            ui.copy_text(lines.join("\n"));
        }
        ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
            paragraph(ui, "Logs", theme::bold(16.0), theme.text, 24.0);
        });
    });
    ui.add_space(12.0);
    let height = ui.ctx().content_rect().height() * 0.6;
    let frame = egui::Frame::new()
        .stroke(Stroke::new(1.0, theme.thin))
        .corner_radius(12)
        .inner_margin(16);
    frame.show(ui, |ui| {
        let list = scrolled_at(height - 34.0).stick_to_bottom(true);
        list.auto_shrink([false, true]).show(ui, |ui| {
            let text = if lines.is_empty() {
                "No logs yet.".to_owned()
            } else {
                lines.join("\n")
            };
            let text = RichText::new(text).font(theme::mono(12.0));
            let text = text.line_height(Some(19.5)).color(theme.ink(0.8));
            ui.add(egui::Label::new(text).selectable(true));
        });
    });
}
