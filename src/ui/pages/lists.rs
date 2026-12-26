//! My lists: the AniList lists, one at a time.

use lucide_icons::Icon;

use super::content;
use crate::anilist::{MediaKind, Status};
use crate::ui::cards;
use crate::ui::cx::{Action, Cx, Page};
use crate::ui::widgets::{Look, button, empty, grid, loading, page_title, tabs, text_field};
use crate::views::Card;

#[derive(Default)]
pub struct ListsPage {
    /// The first that isn't empty, until one is chosen.
    status: Option<Status>,
    filter: String,
}

impl Page for ListsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        content(ui, |ui| {
            page_title(ui, "My lists");
            let Some(mine) = cx.mine else {
                return loading(ui);
            };
            let count = |status: &Status| mine.lists.get(status).map_or(0, Vec::len);
            let Some(first) = Status::ALL.into_iter().find(|s| count(s) > 0) else {
                return no_lists(ui, cx);
            };
            let mut status = self.status.unwrap_or(first);
            let options = Status::ALL.map(|s| (s, s.label(MediaKind::Anime), Some(count(&s))));
            tabs(ui, &mut status, &options);
            self.status = Some(status);
            ui.add_space(6.0);
            text_field(ui, &mut self.filter, "Filter by title", 280.0);
            ui.add_space(16.0);

            let cards = mine.lists.get(&status).map_or(&[][..], Vec::as_slice);
            let cards = matching(cards, &self.filter);
            if cards.is_empty() {
                return empty(
                    ui,
                    Icon::ListFilter,
                    "Nothing here",
                    "No anime to show on this list.",
                );
            }
            let width = cards::poster_width(&cx.settings.ui);
            grid(
                ui,
                cards.len(),
                width,
                cards::poster_height,
                |ui, i, rect| {
                    cards::my_poster(ui, cx, cards[i], rect);
                },
            );
        });
    }
}

fn no_lists(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let is_logged_in = cx.backend.anilist.viewer().is_some();
    let text = if is_logged_in {
        "Right-click an anime to put it on one."
    } else {
        "Log in to see your AniList lists, or right-click an anime to start one here."
    };
    empty(ui, Icon::ListChecks, "Your lists are empty", text);
    ui.vertical_centered(|ui| {
        if !is_logged_in
            && button(ui, Look::Filled, Some(Icon::LogIn), "Log in with AniList").clicked()
        {
            cx.actions.push(Action::LogIn);
        }
    });
}

/// The cards one of whose titles has `filter` in it.
pub fn matching<'a>(cards: &'a [Card], filter: &str) -> Vec<&'a Card> {
    let filter = filter.trim().to_lowercase();
    let is_match = |card: &&Card| {
        let titles = card.media.all_titles();
        filter.is_empty() || titles.iter().any(|t| t.to_lowercase().contains(&filter))
    };
    cards.iter().filter(is_match).collect()
}
