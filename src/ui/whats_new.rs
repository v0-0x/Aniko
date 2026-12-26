//! What's new in Sabiko, told once after an update.

use egui::{Context, RichText, ScrollArea};

use super::theme;
use super::widgets::{Look, button, dialog, muted};
use crate::changes::{RELEASES, Release};
use crate::db::Db;

/// The newest notes that were shown.
const SEEN: &str = "news:seen";

pub struct WhatsNew {
    releases: &'static [Release],
}

impl WhatsNew {
    /// What the user didn't see yet, if Sabiko was used before.
    pub fn unseen(db: &Db, was_used: bool) -> Option<Self> {
        let newest = RELEASES.first()?.id;
        let seen = match db.get_kv::<u32>(SEEN) {
            Some(seen) => seen,
            None if was_used => newest - 1,
            None => {
                mark_seen(db);
                return None;
            }
        };
        let count = RELEASES.iter().take_while(|r| r.id > seen).count();
        (count > 0).then_some(Self {
            releases: &RELEASES[..count],
        })
    }

    pub fn all() -> Self {
        Self { releases: RELEASES }
    }

    /// Says whether it stays open.
    pub fn show(&self, ui: &Context, db: &Db) -> bool {
        let mut is_done = false;
        let shown = dialog(ui, "news", "What's new in Sabiko", 600.0, |ui| {
            let height = ui.ctx().content_rect().height() * 0.62;
            ScrollArea::vertical().max_height(height).show(ui, |ui| {
                ui.set_width(ui.available_width() - 14.0);
                for release in self.releases {
                    show_release(ui, release);
                }
            });
            ui.add_space(12.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                is_done = button(ui, Look::Filled, None, "Got it").clicked();
            });
        });
        let is_open = !is_done && !shown.should_close();
        if !is_open {
            mark_seen(db);
        }
        is_open
    }
}

fn mark_seen(db: &Db) {
    let newest = RELEASES.first().map_or(0, |r| r.id);
    if let Err(e) = db.set_kv(SEEN, &newest) {
        crate::log!("news: {e}");
    }
}

fn show_release(ui: &mut egui::Ui, release: &Release) {
    ui.label(RichText::new(release.title).font(theme::bold(16.0)));
    ui.add_space(6.0);
    for (title, text) in release.changes {
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(*title).font(theme::medium(14.0)));
            muted(ui, *text);
        });
        ui.add_space(8.0);
    }
    ui.add_space(12.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_told_once() {
        let db = Db::in_memory();
        // Nothing is new to who never used it.
        assert!(WhatsNew::unseen(&db, false).is_none());
        assert!(WhatsNew::unseen(&db, true).is_none());
        db.delete_kv(SEEN).unwrap();
        assert_eq!(WhatsNew::unseen(&db, true).unwrap().releases.len(), 1);
        db.set_kv(SEEN, &0).unwrap();
        let all = WhatsNew::unseen(&db, true).unwrap();
        assert_eq!(all.releases.len(), RELEASES.len());
    }

    #[test]
    fn the_newest_is_first() {
        assert!(RELEASES.is_sorted_by(|a, b| a.id > b.id));
    }
}
