//! Choosing an anime or manga by its title, in a dialog.

use std::sync::Arc;

use super::cx::Cx;
use super::widgets::{dialog, menu_item, muted, text_field};
use crate::anilist::{Media, MediaPage, SearchParams};
use crate::jobs::Fetch;

/// How long typing has to stop for the search to start.
const PAUSE: f64 = 0.35;

pub struct MediaPicker {
    text: String,
    /// What was searched for last, and until when to wait with the next.
    searched: Option<String>,
    wait_until: f64,
    found: Fetch<MediaPage>,
}

pub enum Picked {
    Media(Arc<Media>),
    Nothing,
}

impl MediaPicker {
    /// Starts with what's found for `text`.
    pub fn new(text: &str) -> Self {
        Self {
            text: text.to_owned(),
            searched: None,
            wait_until: 0.0,
            found: Fetch::default(),
        }
    }

    /// Shows it. Says once something was chosen, or it was closed.
    pub fn show(&mut self, ui: &egui::Context, cx: &Cx<'_>, title: &str) -> Option<Picked> {
        self.found.poll();
        let mut picked = None;
        let response = dialog(ui, "pick media", title, 460.0, |ui| {
            let field = text_field(ui, &mut self.text, "A title", 420.0);
            if self.searched.is_none() {
                field.request_focus();
            }
            self.search(ui, cx, field.changed());
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .min_scrolled_height(320.0)
                .show(ui, |ui| {
                    if self.found.is_loading() && self.found.get().is_none() {
                        ui.spinner();
                    } else if let Some(e) = self.found.error() {
                        muted(ui, e.to_string());
                    }
                    let found = self.found.get().map_or(&[][..], |page| &page.media);
                    for media in found {
                        let title = cx.title(media);
                        let label = match media.year() {
                            Some(year) => format!("{title} ({year})"),
                            None => title.to_owned(),
                        };
                        if menu_item(ui, None, &label) {
                            picked = Some(Picked::Media(Arc::clone(media)));
                        }
                    }
                });
        });
        if response.should_close() && picked.is_none() {
            picked = Some(Picked::Nothing);
        }
        picked
    }

    fn search(&mut self, ui: &egui::Ui, cx: &Cx<'_>, is_typing: bool) {
        let now = ui.input(|i| i.time);
        if is_typing {
            self.wait_until = now + PAUSE;
        }
        let text = self.text.trim();
        if text.is_empty() || self.searched.as_deref() == Some(text) {
            self.searched.get_or_insert_default();
            return;
        }
        if now < self.wait_until {
            let left = std::time::Duration::from_secs_f64(self.wait_until - now);
            return ui.ctx().request_repaint_after(left);
        }
        self.searched = Some(text.to_owned());
        let params = SearchParams {
            search: Some(text.to_owned()),
            sort: vec!["SEARCH_MATCH".into()],
            page: 1,
            per_page: 20,
            ..SearchParams::default()
        };
        let search = cx.backend.run(move |b| b.anilist.search(&params));
        self.found.start(search);
    }
}
