//! Home: what to go on with, over the art of the first of it, and the lists.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use egui::{Align2, Color32, Popup, Rect, RichText, Sense, UiBuilder, Vec2, pos2, vec2};
use lucide_icons::Icon;
use serde::{Deserialize, Serialize};

use super::hero;
use crate::backend::NoticeKind;
use crate::jobs::Task;
use crate::player::Play;
use crate::settings::HomeRow;
use crate::ui::cards::{self, CONTINUE_WIDTH};
use crate::ui::cx::{Action, Cx, Page, Route};
use crate::ui::devices::{self, Around};
use crate::ui::folder_choice::choose_library;
use crate::ui::plugins;
use crate::ui::programs_notice::ProgramsNotice;
use crate::ui::theme::{self, Theme};
use crate::ui::updates;
use crate::ui::widgets::{
    self, Look, PAGE_MARGIN, backdrop, button, empty, fit_text, grid, heading, icon_button,
    loading, menu_choice, menu_item, menu_label, muted, progress_line, row,
};
use crate::util::process::open_folder;
use crate::views::{Card, ContinueItem, Home, Order};

const ORDERS: [(Order, &str); 5] = [
    (Order::Activity, "Recent activity"),
    (Order::Title, "Title"),
    (Order::Score, "Score"),
    (Order::Progress, "Progress"),
    (Order::Airing, "Next airing"),
];

const CHOSEN: &str = "home:shown";

/// How the lists are shown, which is kept.
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct Chosen {
    /// Only anime with files here.
    only_here: bool,
    order: Order,
}

/// How far the rows reach up over the art.
const OVERLAP: f32 = 80.0;

/// Room for the buttons in the corner, where there's no art behind them.
const BUTTONS: f32 = 36.0;

#[derive(Default)]
pub struct HomePage {
    /// Which of what's to go on with the banner shows.
    shown: usize,
    around: Around,
    syncing: Option<Task<bool>>,
    /// Only this genre's anime are in the lists.
    genre: Option<String>,
    /// `None` until it's read.
    chosen: Option<Chosen>,
    programs: ProgramsNotice,
}

impl Page for HomePage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let Some(mine) = cx.mine else {
            ui.add_space(200.0);
            return loading(ui);
        };
        let settings = &cx.settings.ui;
        let rows = settings.home_rows().into_iter();
        let rows: Vec<HomeRow> = rows.filter(|r| settings.shows_on_home(*r)).collect();
        let to_continue: &[ContinueItem] = if rows.contains(&HomeRow::ToContinue) {
            &mine.to_continue
        } else {
            &[]
        };
        if self.chosen.is_none() {
            self.chosen = Some(cx.backend.db.get_kv(CHOSEN).unwrap_or_default());
        }
        self.shown = self.shown.min(to_continue.len().saturating_sub(1));
        self.banner(ui, cx, to_continue);

        let margin = egui::Margin {
            left: PAGE_MARGIN as i8,
            right: PAGE_MARGIN as i8,
            top: 0,
            bottom: 60,
        };
        egui::Frame::new().inner_margin(margin).show(ui, |ui| {
            ui.spacing_mut().item_spacing.y = 12.0;
            if to_continue.is_empty() {
                // The buttons at the top are there.
                ui.add_space(BUTTONS);
            }
            updates::banner(ui, cx);
            devices::notes(ui, cx, &mut self.around);
            plugins::slot(ui, cx, "after-home-screen-toolbar");
            if mine.lists.is_empty() && mine.library.is_empty() && mine.manga.is_empty() {
                welcome(ui, cx);
            }
            if mine.unknown > 0 {
                let what = match mine.unknown {
                    1 => "1 anime in your library is".to_owned(),
                    n => format!("{n} anime in your library are"),
                };
                muted(ui, format!("{what} still being looked up on AniList."));
            }
            self.programs.show(ui, cx);
            if !rows.contains(&HomeRow::Genres) {
                self.genre = None;
            }
            // Only what's to go on with has pictures that stand on the art.
            if rows.first() != Some(&HomeRow::ToContinue) || to_continue.is_empty() {
                ui.add_space(OVERLAP);
            }
            let chosen = self.chosen.unwrap_or_default();
            let mut shown = 0;
            for row in rows {
                match row {
                    HomeRow::ToContinue => self.continue_row(ui, cx, to_continue),
                    // That's about files of anime.
                    HomeRow::Reading if chosen.only_here => {}
                    HomeRow::Reading => {
                        let mut reading = mine.reading();
                        reading.retain(|card| self.is_wanted(card));
                        reading_row(ui, cx, &reading);
                    }
                    HomeRow::Genres => self.genres(ui, mine),
                    HomeRow::List(status) => {
                        shown += self.list(ui, cx, row, mine.listed(status));
                    }
                    HomeRow::Library => {
                        shown += self.list(ui, cx, row, mine.library.iter().collect());
                    }
                }
            }
            if shown == 0 && (self.genre.is_some() || chosen.only_here) {
                self.nothing(ui, cx);
            }
            plugins::slot(ui, cx, "home-screen-bottom");
        });
    }
}

impl HomePage {
    /// Whether it's of the chosen genre.
    fn is_wanted(&self, card: &Card) -> bool {
        let genre = self.genre.as_ref();
        genre.is_none_or(|genre| card.media.genres.contains(genre))
    }

    /// Says how many there are in it.
    fn list(
        &self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        row: HomeRow,
        mut cards: Vec<&Card>,
    ) -> usize {
        let chosen = self.chosen.unwrap_or_default();
        cards.retain(|card| self.is_wanted(card) && (card.episodes_here > 0 || !chosen.only_here));
        if cards.is_empty() {
            return 0;
        }
        chosen.order.sort(&mut cards, cx.settings.ui.title_language);
        ui.add_space(26.0);
        heading(ui, row.name(), Some(cards.len()));
        let height = cards::poster_height;
        let width = cards::poster_width(&cx.settings.ui);
        // One can be on a list and in the library: each has its own menu.
        ui.push_id(row.name(), |ui| {
            grid(ui, cards.len(), width, height, |ui, i, rect| {
                cards::my_poster(ui, cx, cards[i], rect);
            });
        });
        cards.len()
    }

    fn choose(&mut self, cx: &Cx<'_>, chosen: Chosen) {
        self.chosen = Some(chosen);
        cx.backend.report(cx.backend.db.set_kv(CHOSEN, &chosen));
    }

    /// What there is when the genre, or having files, leaves nothing.
    fn nothing(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        let chosen = self.chosen.unwrap_or_default();
        let why = match (&self.genre, chosen.only_here) {
            (Some(genre), true) => format!("None of your downloaded anime is tagged {genre}."),
            (Some(genre), false) => format!("Nothing in your lists is tagged {genre}."),
            (None, _) => "None of the anime in your lists are downloaded yet.".to_owned(),
        };
        empty(ui, Icon::ListFilter, "Nothing matches these filters", &why);
        ui.vertical_centered(|ui| {
            if button(ui, Look::Word, Some(Icon::X), "Clear filters").clicked() {
                self.genre = None;
                let chosen = Chosen {
                    only_here: false,
                    ..chosen
                };
                self.choose(cx, chosen);
            }
        });
    }

    /// What's shown, in which order, and what's to do for all of it.
    fn menu(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let before = self.chosen.unwrap_or_default();
        let mut chosen = before;
        menu_label(ui, "Show");
        if menu_choice(ui, chosen.only_here, "Only downloaded anime") {
            chosen.only_here = !chosen.only_here;
        }
        if menu_choice(ui, !chosen.only_here, "Everything in my lists") {
            chosen.only_here = false;
        }
        ui.separator();
        menu_label(ui, "Sort by");
        for (order, name) in ORDERS {
            if menu_choice(ui, chosen.order == order, name) {
                chosen.order = order;
            }
        }
        if chosen != before {
            self.choose(cx, chosen);
        }
        ui.separator();
        if menu_item(ui, Icon::RefreshCw, "Full rescan (match everything again)") {
            cx.backend.scan(true);
        }
        if menu_item(ui, Icon::CloudSync, "Sync with AniList") {
            if cx.backend.anilist.viewer().is_some() {
                cx.backend.sync_now();
            } else {
                cx.actions.push(Action::LogIn);
            }
        }
        for folder in &cx.settings.library.folders {
            let label = match cx.settings.library.folders.as_slice() {
                [_] => "Open library folder".to_owned(),
                _ => format!("Open {}", folder.display()),
            };
            if menu_item(ui, Icon::FolderOpen, &label) {
                cx.backend.report(open_folder(folder));
            }
        }
    }

    /// The genres of the user's anime, the most common first.
    fn genres(&mut self, ui: &mut egui::Ui, mine: &Home) {
        const MOST: usize = 14;
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        let all = mine.lists.values().flatten();
        for genre in all.flat_map(|card| &card.media.genres) {
            *counts.entry(genre).or_default() += 1;
        }
        let mut genres: Vec<_> = counts.into_iter().collect();
        genres.sort_by_key(|(_, count)| Reverse(*count));
        genres.truncate(MOST);
        if genres.len() < 2 {
            return;
        }
        ui.add_space(20.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            let look = |is_on| if is_on { Look::Chosen } else { Look::Word };
            if button(ui, look(self.genre.is_none()), None, "All").clicked() {
                self.genre = None;
            }
            for (genre, _) in genres {
                let is_on = self.genre.as_deref() == Some(genre);
                if button(ui, look(is_on), None, genre).clicked() {
                    self.genre = (!is_on).then(|| genre.to_owned());
                }
            }
        });
    }

    fn banner(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, items: &[ContinueItem]) {
        let window = ui.ctx().content_rect().height();
        let height = if items.is_empty() {
            170.0
        } else {
            (window * 0.66).clamp(420.0, 680.0)
        };
        let size = vec2(ui.available_width(), height);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        // The rows below go up over it.
        ui.add_space(-OVERLAP - ui.spacing().item_spacing.y);
        let item = items.get(self.shown);
        if let Some(item) = item {
            backdrop(ui, cx.images, item.media.banner(), rect, 1.0);
        }

        let right = rect.right() - PAGE_MARGIN;
        let tools = Rect::from_min_max(
            pos2(right - 130.0, rect.top() + widgets::BAR_HEIGHT + 12.0),
            pos2(right, rect.top() + widgets::BAR_HEIGHT + 50.0),
        );
        widgets::inside(ui, "tools", tools, |ui| {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
                let more = icon_button(ui, Icon::EllipsisVertical, "Show, sort and more");
                Popup::menu(&more).show(|ui| self.menu(ui, cx));
                if icon_button(ui, Icon::FolderSync, "Refresh the library").clicked() {
                    cx.backend.scan(false);
                }
                if icon_button(ui, Icon::Dices, "What should I watch?").clicked() {
                    cx.actions.push(Action::PickAnime);
                }
                self.sync_button(ui, cx);
            });
        });

        let Some(item) = item else {
            return;
        };
        let bottom = rect.bottom() - OVERLAP - 32.0;
        let words = Rect::from_min_max(
            pos2(rect.left() + PAGE_MARGIN, rect.top()),
            pos2(
                (rect.left() + PAGE_MARGIN + 760.0).min(right - 200.0),
                bottom,
            ),
        );
        let builder = UiBuilder::new()
            .id_salt("words")
            .max_rect(words)
            .layout(egui::Layout::bottom_up(egui::Align::Min));
        // Not a part of this layout, or the rows would go right below it.
        banner_words(&mut ui.new_child(builder), cx, item);
        if items.len() > 1 {
            hero::arrows(ui, &mut self.shown, items.len(), pos2(right, bottom - 18.0));
        }
    }

    /// Brings what was watched on the other devices here, and the other way.
    fn sync_button(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        self.syncing.take_if(|task| task.take().is_some());
        if !cx.backend.sharing.has_company() {
            return;
        }
        let show = |ui: &mut egui::Ui| {
            icon_button(ui, Icon::ArrowLeftRight, "Sync with your other devices").clicked()
        };
        if ui.add_enabled_ui(self.syncing.is_none(), show).inner {
            self.syncing = Some(cx.backend.attempt(|b| {
                let synced = b.sharing.sync_now(b)?;
                b.sync_list();
                b.notify(NoticeKind::Info, synced.describe());
                Ok(())
            }));
        }
    }

    fn continue_row(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, items: &[ContinueItem]) {
        if items.is_empty() {
            return;
        }
        let size = vec2(CONTINUE_WIDTH, cards::episode_height(CONTINUE_WIDTH));
        let picture = CONTINUE_WIDTH * 9.0 / 16.0;
        row(
            ui,
            "continue",
            items.len(),
            size,
            picture,
            |ui, index, rect| {
                if cards::continue_card(ui, cx, &items[index], rect) {
                    self.shown = index;
                }
            },
        );
    }
}

/// The manga being read.
fn reading_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, cards: &[&Card]) {
    if cards.is_empty() {
        return;
    }
    ui.add_space(26.0);
    heading(ui, "Continue reading", Some(cards.len()));
    let width = cards::poster_width(&cx.settings.ui);
    let size = vec2(width, cards::poster_height(width));
    let picture = width * 1.5;
    row(ui, "reading", cards.len(), size, picture, |ui, i, rect| {
        cards::reading_poster(ui, cx, cards[i], rect);
    });
}

/// What the banner says, from the bottom up.
fn banner_words(ui: &mut egui::Ui, cx: &mut Cx<'_>, item: &ContinueItem) {
    let theme = Theme::of(ui.ctx());
    ui.spacing_mut().item_spacing.y = 0.0;
    let is_started = item.left > 0.0;
    ui.horizontal(|ui| {
        let label = if is_started {
            "Resume".to_owned()
        } else {
            format!("Play episode {}", item.episode)
        };
        if button(ui, Look::OnArt, Some(Icon::Play), &label).clicked() {
            cx.play(Play::Episode(item.media.id, item.episode));
        }
        if button(ui, Look::Word, None, "Details").clicked() {
            cx.open(Route::Anime(item.media.id));
        }
    });
    ui.add_space(16.0);
    if is_started {
        let (bar, _) = ui.allocate_exact_size(vec2(256.0, 4.0), Sense::hover());
        progress_line(ui.painter(), bar, item.watched);
        ui.add_space(12.0);
    }

    let width = ui.available_width();
    let paint = |ui: &mut egui::Ui, text: &str, font, color: Color32, lines| {
        let galley = fit_text(ui.painter(), text, font, color, width, lines);
        let (rect, _) = ui.allocate_exact_size(galley.size(), Sense::hover());
        ui.painter().galley(rect.min, galley, color);
    };
    let mut episode = format!("Episode {}", item.episode);
    if item.media.total_episodes() > 0 {
        episode += &format!(" of {}", item.media.total_episodes());
    }
    if !item.title.is_empty() {
        episode += &format!(" · {}", item.title);
    }
    if is_started {
        episode += &format!(" · {} min left", (item.left / 60.0).ceil());
    } else if let Some(minutes) = item.media.duration.filter(|n| *n > 0) {
        episode += &format!(" · {minutes} min");
    }
    paint(ui, &episode, theme::sans(15.0), theme.ink(0.8), 1);
    ui.add_space(8.0);
    paint(ui, cx.title(&item.media), theme::bold(42.0), theme.text, 2);
    ui.add_space(6.0);
    paint(
        ui,
        "Continue watching",
        theme::medium(12.0),
        theme.ink(0.65),
        1,
    );
}

/// What there is before there's anything to watch.
fn welcome(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    ui.add_space(OVERLAP - BUTTONS);
    ui.label(RichText::new("Welcome to Sabiko").font(theme::bold(42.0)));
    muted(ui, "Three quick steps, in any order.");
    ui.add_space(18.0);
    let is_logged_in = cx.backend.anilist.viewer().is_some();
    let has_folder = !cx.settings.library.folders.is_empty();
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = Vec2::splat(18.0);
        let text = "Your lists, progress and scores. Optional.";
        if step(
            ui,
            Icon::LogIn,
            "Connect AniList",
            text,
            "Log in",
            is_logged_in,
        ) {
            cx.actions.push(Action::LogIn);
        }
        let text = "Your files are found and matched by themselves.";
        if step(
            ui,
            Icon::Folder,
            "Choose your library folder",
            text,
            "Choose a folder",
            has_folder,
        ) {
            choose_library(cx);
        }
        let text = "For anime online, more torrents and manga. Optional.";
        let has_extensions = !cx.backend.extensions.installed().is_empty();
        if step(
            ui,
            Icon::Puzzle,
            "Add extensions",
            text,
            "Browse",
            has_extensions,
        ) {
            cx.open(Route::Extensions);
        }
    });
}

fn step(
    ui: &mut egui::Ui,
    symbol: Icon,
    name: &str,
    text: &str,
    action: &str,
    is_done: bool,
) -> bool {
    let theme = Theme::of(ui.ctx());
    // All three next to each other, as long as there's room to read them.
    let gap = ui.spacing().item_spacing.x;
    let width = ((ui.max_rect().width() - 2.0 * gap) / 3.0).clamp(250.0, 340.0);
    let (rect, _) = ui.allocate_exact_size(vec2(width.floor(), 206.0), Sense::hover());
    let painter = ui.painter();
    painter.rect_stroke(rect, 12.0, theme.line(), egui::StrokeKind::Inside);
    widgets::inside(ui, name, rect.shrink(20.0), |ui| {
        ui.label(widgets::icon(symbol, 20.0).color(theme.accent));
        ui.label(RichText::new(name).font(theme::medium(15.0)));
        muted(ui, text);
        ui.add_space(4.0);
        if is_done {
            let at = ui.cursor().min + vec2(0.0, 8.0);
            let font = theme::medium(13.0);
            ui.painter()
                .text(at, Align2::LEFT_TOP, "Done", font, theme.good());
            false
        } else {
            button(ui, Look::Filled, None, action).clicked()
        }
    })
}
