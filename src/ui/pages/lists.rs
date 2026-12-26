//! My lists: the AniList lists, one at a time.

use lucide_icons::Icon;

use super::content;
use crate::anilist::{MediaKind, Status};
use crate::ui::cards;
use crate::ui::cx::{Action, Cx, Page};
use crate::ui::widgets::{
    Button, Item, Look, button, chips, choices, empty, grid, icon_field, menu, menu_label,
    page_title_with, waiting_posters, with_end,
};
use crate::views::{Card, Order};

const ORDERS: [(Order, &str); 4] = [
    (Order::Activity, "Last updated"),
    (Order::Title, "Title"),
    (Order::Score, "Score"),
    (Order::Progress, "Progress"),
];

/// How round the corners of the menu's button are.
const ROUNDER: u8 = 10;

pub struct ListsPage {
    kind: MediaKind,
    status: Status,
    filter: String,
    order: Order,
}

impl ListsPage {
    /// Open at one of the lists.
    pub fn at(kind: MediaKind, status: Status) -> Self {
        Self {
            kind,
            status,
            filter: String::new(),
            order: Order::default(),
        }
    }
}

impl Default for ListsPage {
    fn default() -> Self {
        Self::at(MediaKind::Anime, Status::Current)
    }
}

impl Page for ListsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        content(ui, |ui| {
            let has_manga = cx.settings.manga.enabled;
            page_title_with(ui, "My lists", |ui| {
                if has_manga {
                    let kinds = [(MediaKind::Anime, "Anime"), (MediaKind::Manga, "Manga")];
                    choices(ui, &mut self.kind, &kinds);
                }
            });
            ui.add_space(18.0);
            let lists = cx.mine.map(|mine| match self.kind {
                MediaKind::Anime => &mine.lists,
                MediaKind::Manga => &mine.manga,
            });
            self.which(ui, |status| {
                lists.and_then(|l| l.get(&status)).map_or(0, Vec::len)
            });
            ui.add_space(24.0);

            let width = cards::poster_width(&cx.settings.ui);
            let Some(lists) = lists else {
                return waiting_posters(ui, width);
            };
            let cards = lists.get(&self.status).map_or(&[][..], Vec::as_slice);
            let mut shown = matching(cards, &self.filter);
            if shown.is_empty() {
                return if cards.is_empty() {
                    nothing(ui, cx, self.kind);
                } else {
                    let text = "Try another filter or search.";
                    empty(ui, Icon::Search, "Nothing matches", text);
                };
            }
            self.order.sort(&mut shown, cx.settings.ui.title_language);
            let height = cards::poster_height;
            grid(ui, shown.len(), width, height, |ui, i, rect| {
                cards::my_poster(ui, cx, shown[i], rect);
            });
        });
    }
}

impl ListsPage {
    /// Which list is shown, a filter, and the order in a menu.
    fn which(&mut self, ui: &mut egui::Ui, count: impl Fn(Status) -> usize) {
        const FIELD: f32 = 224.0;
        const MENU: f32 = 36.0;
        let options = Status::ALL.map(|s| (s, s.label(self.kind), Some(count(s))));
        let lists = |ui: &mut egui::Ui| {
            chips(ui, &mut self.status, &options);
        };
        with_end(ui, FIELD + 8.0 + MENU, lists, |ui| {
            let order = ORDERS.iter().find(|(order, _)| *order == self.order);
            let label = format!("Sort: {}", order.map_or("", |(_, name)| name));
            let opener = Button::icon(Icon::ArrowDownUp, &label).look(Look::Word);
            let opener = opener.rounded(ROUNDER).show(ui);
            menu(&opener).show(|ui| {
                menu_label(ui, "Sort by");
                for (order, name) in ORDERS {
                    if Item::new(name).ticked(self.order == order).show(ui) {
                        self.order = order;
                    }
                }
            });
            icon_field(ui, Icon::Search, &mut self.filter, "Filter…", FIELD);
        });
    }
}

/// What there is on an empty list.
fn nothing(ui: &mut egui::Ui, cx: &mut Cx<'_>, kind: MediaKind) {
    let name = match kind {
        MediaKind::Anime => "anime",
        MediaKind::Manga => "manga",
    };
    let text = format!("Add {name} to your list from their page.");
    empty(ui, Icon::ListChecks, "Nothing here yet", &text);
    if cx.backend.anilist.viewer().is_some() {
        return;
    }
    ui.vertical_centered(|ui| {
        if button(ui, Look::Filled, Some(Icon::LogIn), "Log in with AniList").clicked() {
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
