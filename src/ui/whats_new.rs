//! What's new in Sabiko, told once after an update.

use egui::{Context, RichText, Sense, vec2};
use lucide_icons::Icon;

use super::cx::{Cx, Route};
use super::theme::{self, Theme};
use super::widgets::{
    Look, button, dialog, dialog_buttons, dialog_scrolled, link, paint_icon, paragraph,
};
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
    pub fn show(&self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        let mut is_done = false;
        let mut page = None;
        let shown = dialog(ui, "news", "What's new in Aniko", 590.0, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            dialog_scrolled(ui, |ui| {
                for (index, release) in self.releases.iter().enumerate() {
                    if index > 0 {
                        ui.add_space(24.0);
                    }
                    page = show_release(ui, release).or(page.take());
                }
            });
            dialog_buttons(ui, |ui| {
                is_done = button(ui, Look::Filled, None, "Got it").clicked();
            });
        });
        let is_open = !is_done && page.is_none() && !shown.should_close();
        if !is_open {
            mark_seen(&cx.backend.db);
        }
        if let Some(page) = page {
            cx.open(page);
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

/// Gives the page to go to, once one is chosen.
fn show_release(ui: &mut egui::Ui, release: &Release) -> Option<Route> {
    let theme = Theme::of(ui.ctx());
    let mut chosen = None;
    ui.spacing_mut().interact_size.y = 20.0;
    ui.horizontal(|ui| {
        let (icon, _) = ui.allocate_exact_size(vec2(16.0, 20.0), Sense::hover());
        let at = icon.center();
        paint_icon(ui.painter(), at, Icon::Sparkles, 16.0, theme.accent_word());
        let font = theme::bold(14.0);
        paragraph(ui, release.title, font, theme.muted, 20.0, 1);
    });
    for change in release.changes {
        ui.add_space(12.0);
        let font = theme::medium(14.0);
        if change.page.is_none() {
            paragraph(ui, change.title, font, theme.text, 20.0, 2);
        } else {
            let title = RichText::new(change.title).font(font);
            if link(ui, title.line_height(Some(20.0))) {
                chosen.clone_from(&change.page);
            }
        }
        ui.add_space(2.0);
        let font = theme::sans(14.0);
        paragraph(ui, change.text, font, theme.muted, 20.0, usize::MAX);
    }
    chosen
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
