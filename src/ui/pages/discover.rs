//! Discover: what's popular now, soon and always.

use std::sync::Arc;

use egui::vec2;
use lucide_icons::Icon;

use super::content;
use crate::anilist::{Discover, Media};
use crate::jobs::Fetch;
use crate::ui::cards;
use crate::ui::cx::{Cx, Page};
use crate::ui::plugins;
use crate::ui::widgets::{empty, heading, loading, page_title, row};

#[derive(Default)]
pub struct DiscoverPage {
    found: Fetch<Discover>,
    is_started: bool,
}

impl Page for DiscoverPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        if !self.is_started {
            self.is_started = true;
            // What it was the last time, until it's there anew.
            if let Some(known) = cx.backend.anilist.known_discover() {
                self.found.set(known);
            }
            self.found.start(cx.backend.run(|b| b.anilist.discover()));
        }
        self.found.poll();
        content(ui, |ui| {
            page_title(ui, "Discover");
            plugins::slot(ui, cx, "after-discover-screen-header");
            ui.add_space(16.0);
            if let Some(found) = self.found.get() {
                media_row(ui, cx, "Trending now", &found.trending);
                media_row(ui, cx, "Popular this season", &found.this_season);
                media_row(ui, cx, "Coming next season", &found.next_season);
                media_row(ui, cx, "Most popular", &found.popular);
                media_row(ui, cx, "Highest rated", &found.top_rated);
            } else if let Some(error) = self.found.error() {
                empty(
                    ui,
                    Icon::CloudOff,
                    "Couldn't reach AniList",
                    &error.to_string(),
                );
            } else {
                loading(ui);
            }
        });
    }
}

/// A titled row of anime, without those the user doesn't want to see.
pub fn media_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, name: &str, media: &[Arc<Media>]) {
    let shown: Vec<_> = media
        .iter()
        .filter(|m| !(m.is_adult && cx.settings.ui.hide_adult))
        .collect();
    if shown.is_empty() {
        return;
    }
    heading(ui, name, None);
    let width = cards::poster_width(&cx.settings.ui);
    let size = vec2(width, cards::poster_height(width));
    row(
        ui,
        name,
        shown.len(),
        size,
        width * 1.5,
        |ui, index, rect| {
            cards::found_poster(ui, cx, shown[index], rect);
        },
    );
    ui.add_space(26.0);
}
