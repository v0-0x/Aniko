//! My lists: the AniList lists, one at a time.

use lucide_icons::Icon;

use super::content;
use crate::anilist::{MediaKind, Status};
use crate::ui::cards;
use crate::ui::cx::{Action, Cx, Page};
use crate::ui::widgets::{
    Look, button, dropdown, empty, grid, line, loading, muted, page_title_with, tabs, text_field,
};
use crate::views::{Card, Order};

const ORDERS: [(Order, &str); 4] = [
    (Order::Activity, "Last updated"),
    (Order::Title, "Title"),
    (Order::Score, "Score"),
    (Order::Progress, "Progress"),
];

#[derive(Default)]
pub struct ListsPage {
    kind: MediaKind,
    /// The first that isn't empty, until one is chosen.
    status: Option<Status>,
    filter: String,
    order: Order,
}

impl ListsPage {
    /// Open at one of the lists.
    pub fn at(kind: MediaKind, status: Status) -> Self {
        Self {
            kind,
            status: Some(status),
            ..Self::default()
        }
    }
}

impl Page for ListsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        content(ui, |ui| {
            let has_manga = cx.settings.manga.enabled;
            page_title_with(ui, "My lists", |ui| {
                // From the right.
                let kinds = [(MediaKind::Manga, "Manga"), (MediaKind::Anime, "Anime")];
                for (kind, name) in kinds {
                    let look = if self.kind == kind {
                        Look::Chosen
                    } else {
                        Look::Word
                    };
                    if has_manga && button(ui, look, None, name).clicked() {
                        self.kind = kind;
                    }
                }
            });
            let Some(mine) = cx.mine else {
                return loading(ui);
            };
            let lists = match self.kind {
                MediaKind::Anime => &mine.lists,
                MediaKind::Manga => &mine.manga,
            };
            let count = |status: &Status| lists.get(status).map_or(0, Vec::len);
            let first = Status::ALL.into_iter().find(|s| count(s) > 0);
            let Some(first) = first else {
                return no_lists(ui, cx, self.kind);
            };
            let mut status = self.status.unwrap_or(first);
            let options = Status::ALL.map(|s| (s, s.label(self.kind), Some(count(&s))));
            tabs(ui, &mut status, &options);
            self.status = Some(status);
            ui.add_space(6.0);
            line(ui, |ui| {
                text_field(ui, &mut self.filter, "Filter by title", 280.0);
                ui.add_space(18.0);
                muted(ui, "Sort by");
                dropdown(ui, "order", &mut self.order, &ORDERS);
            });
            ui.add_space(16.0);

            let cards = lists.get(&status).map_or(&[][..], Vec::as_slice);
            let mut cards = matching(cards, &self.filter);
            if cards.is_empty() {
                let (title, text) = if self.filter.trim().is_empty() {
                    (
                        "Nothing here yet",
                        "Right-click one to put it on this list.",
                    )
                } else {
                    ("Nothing here", "No title on this list has that in it.")
                };
                return empty(ui, Icon::ListFilter, title, text);
            }
            self.order.sort(&mut cards, cx.settings.ui.title_language);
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

fn no_lists(ui: &mut egui::Ui, cx: &mut Cx<'_>, kind: MediaKind) {
    let is_logged_in = cx.backend.anilist.viewer().is_some();
    let one = match kind {
        MediaKind::Anime => "an anime",
        MediaKind::Manga => "a manga",
    };
    let text = if is_logged_in {
        format!("Right-click {one} to put it on one.")
    } else {
        format!("Log in to see your AniList lists, or right-click {one} to start one here.")
    };
    empty(ui, Icon::ListChecks, "Your lists are empty", &text);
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
