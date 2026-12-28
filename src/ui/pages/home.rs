//! Home: what to go on with, over the art of the first of it, and the lists.

use std::cmp::Reverse;
use std::collections::BTreeMap;

use egui::{
    Align, CursorIcon, Frame, Layout, Margin, Rect, RichText, Role, Sense, StrokeKind, Vec2,
    WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;
use serde::{Deserialize, Serialize};

use super::hero::{self, Hero};
use crate::backend::NoticeKind;
use crate::jobs::Task;
use crate::player::Play;
use crate::settings::HomeRow;
use crate::ui::cards::{self, CONTINUE_WIDTH};
use crate::ui::cx::{Action, Cx, Page, Route, ToolsTab};
use crate::ui::devices::{self, Around};
use crate::ui::folder_choice::choose_library;
use crate::ui::plugins;
use crate::ui::programs_notice::ProgramsNotice;
use crate::ui::theme::{self, Theme};
use crate::ui::updates;
use crate::ui::widgets::{
    BAR_HEIGHT, Button, Item, Look, Size, below_empty, button, chip, empty, episode_row,
    focus_line, grid, inside, menu, menu_label, menu_line, page_margin, paint_icon, paint_waiting,
    paragraph, row, word_row,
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

/// How far the rows reach up over the art, and how far its words are off its
/// bottom.
const OVERLAP: f32 = 80.0;
const WORDS_UP: f32 = 112.0;

/// The space below each part of the page.
const APART: f32 = 40.0;

#[derive(Default)]
pub struct HomePage {
    /// Which of what's to go on with the banner shows.
    shown: usize,
    hero: Hero,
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
        ui.spacing_mut().item_spacing.y = 0.0;
        let Some(mine) = cx.mine else {
            return waiting(ui);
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
        self.notes(ui, cx, mine);
        self.banner(ui, cx, to_continue);

        let margin = Margin {
            left: page_margin(ui.ctx()) as i8,
            right: page_margin(ui.ctx()) as i8,
            top: 0,
            bottom: 56,
        };
        Frame::new().inner_margin(margin).show(ui, |ui| {
            part(ui, |ui| {
                plugins::slot(ui, cx, "after-home-screen-toolbar");
            });
            part(ui, |ui| self.programs.show(ui, cx));
            if mine.lists.is_empty() && mine.library.is_empty() && mine.manga.is_empty() {
                part(ui, |ui| welcome(ui, cx));
            }
            if !rows.contains(&HomeRow::Genres) {
                self.genre = None;
            }
            let chosen = self.chosen.unwrap_or_default();
            let mut shown = 0;
            for row in rows {
                part(ui, |ui| match row {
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
                });
            }
            if shown == 0 && (self.genre.is_some() || chosen.only_here) {
                part(ui, |ui| self.nothing(ui, cx));
            }
            plugins::slot(ui, cx, "home-screen-bottom");
        });
    }
}

/// A part of the page, with space below it unless there's nothing in it.
fn part(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui)) {
    let top = ui.cursor().top();
    add(ui);
    if ui.cursor().top() > top {
        ui.add_space(APART);
    }
}

impl HomePage {
    /// What's to be known before anything else, above the art.
    fn notes(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, mine: &Home) {
        ui.add_space(BAR_HEIGHT);
        let top = ui.cursor().top();
        let margin = Margin::symmetric(page_margin(ui.ctx()) as i8, 0);
        Frame::new().inner_margin(margin).show(ui, |ui| {
            updates::banner(ui, cx);
            devices::notes(ui, cx, &mut self.around);
            if mine.unknown > 0 {
                still_unknown(ui, mine.unknown, cx.settings.offline);
            }
            if mine.gone > 0 && gone(ui, mine.gone) {
                cx.open(Route::LibraryTools(ToolsTab::Folders));
            }
        });
        // Else the art goes up behind the bar.
        let after = if ui.cursor().top() > top {
            24.0
        } else {
            -BAR_HEIGHT
        };
        ui.add_space(after);
    }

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
        title(ui, row.name(), cards.len());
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
        if below_empty(ui, Button::new("Clear filters").with(Icon::X)) {
            self.genre = None;
            let chosen = Chosen {
                only_here: false,
                ..chosen
            };
            self.choose(cx, chosen);
        }
    }

    /// What's shown, in which order, and what's to do for all of it.
    fn menu(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let before = self.chosen.unwrap_or_default();
        let mut chosen = before;
        let choice = |ui: &mut egui::Ui, symbol, is_on, label: &str| {
            Item::new(label).with(symbol).on(is_on).show(ui)
        };
        let item = |ui: &mut egui::Ui, symbol, label: &str| choice(ui, symbol, false, label);
        menu_label(ui, "Show");
        let only_here = "Only downloaded anime";
        if choice(ui, Icon::HardDrive, chosen.only_here, only_here) {
            chosen.only_here = !chosen.only_here;
        }
        let everything = "Everything in my lists";
        if choice(ui, Icon::ListFilter, !chosen.only_here, everything) {
            chosen.only_here = false;
        }
        menu_line(ui);
        menu_label(ui, "Sort by");
        for (order, name) in ORDERS {
            if choice(ui, Icon::ArrowDownUp, chosen.order == order, name) {
                chosen.order = order;
            }
        }
        if chosen != before {
            self.choose(cx, chosen);
        }
        menu_line(ui);
        if item(ui, Icon::RefreshCw, "Full rescan (re-match everything)") {
            cx.backend.scan(true);
        }
        if item(ui, Icon::Sparkles, "Sync with AniList") {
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
            if item(ui, Icon::FolderOpen, &label) {
                cx.backend.report(open_folder(folder));
            }
        }
    }

    /// The genres of the user's anime, the most common first.
    fn genres(&mut self, ui: &mut egui::Ui, mine: &Home) {
        let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
        let all = mine.lists.values().flatten();
        for genre in all.flat_map(|card| &card.media.genres) {
            *counts.entry(genre).or_default() += 1;
        }
        if counts.is_empty() {
            return;
        }
        let mut genres: Vec<_> = counts.into_iter().collect();
        genres.sort_by_key(|(_, count)| Reverse(*count));
        word_row(ui, "genres", 40.0, 8.0, |ui| {
            if chip(ui, self.genre.is_none(), "All", None).clicked() {
                self.genre = None;
            }
            for (genre, _) in genres {
                let is_on = self.genre.as_deref() == Some(genre);
                if chip(ui, is_on, genre, None).clicked() {
                    self.genre = (!is_on).then(|| genre.to_owned());
                }
            }
        });
    }

    fn banner(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, items: &[ContinueItem]) {
        let rect = Hero::allocate(ui);
        // The rows below go up over it.
        ui.add_space(-OVERLAP);
        let item = items.get(self.shown);
        let art = item.map_or("", |item| item.media.banner());
        self.hero.show(ui, cx.images, art, rect);
        hero::tools(ui, rect, "tools", 2.0, |ui| self.tools(ui, cx));

        let bottom = rect.bottom() - WORDS_UP;
        self.hero.words(ui, rect, bottom, |ui| match item {
            Some(item) => banner_words(ui, cx, item),
            None => {
                let theme = Theme::of(ui.ctx());
                paragraph(ui, "Aniko", theme::bold(36.0), theme.text, 40.0, 1);
                ui.add_space(4.0);
                hero::label(ui, "Welcome to");
            }
        });
        if items.len() > 1 {
            let right = pos2(rect.right() - page_margin(ui.ctx()), bottom - 16.0);
            hero::arrows(ui, &mut self.shown, items.len(), right);
        }
    }

    /// The buttons in the banner's corner, the last of them first.
    fn tools(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let more = tool(ui, Icon::EllipsisVertical, "Show, sort and more");
        if menu(&more).show(|ui| self.menu(ui, cx)).is_some() {
            let ground = Theme::of(ui.ctx()).ink(0.08);
            ui.painter().rect_filled(more.rect, theme::RADIUS, ground);
        }
        self.sync_button(ui, cx);
        if tool(ui, Icon::FolderSync, "Refresh the library").clicked() {
            cx.backend.scan(false);
        }
        if tool(ui, Icon::Dices, "What should I watch?").clicked() {
            cx.actions.push(Action::PickAnime);
        }
    }

    /// Brings what was watched on the other devices here, and the other way.
    fn sync_button(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        self.syncing.take_if(|task| task.take().is_some());
        let company = cx.backend.sharing.company();
        if company.is_empty() {
            return;
        }
        let label = format!("Sync with {}", company.join(", "));
        let show = |ui: &mut egui::Ui| tool(ui, Icon::ArrowLeftRight, &label).clicked();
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
        let size = vec2(CONTINUE_WIDTH, cards::continue_height(CONTINUE_WIDTH));
        episode_row(ui, "continue", items.len(), size, |ui, index, rect| {
            if cards::continue_card(ui, cx, &items[index], rect) {
                self.shown = index;
            }
        });
        ui.add_space(8.0);
    }
}

/// While the user's anime are read: where everything will be.
fn waiting(ui: &mut egui::Ui) {
    let banner = Hero::allocate(ui);
    let title = pos2(page_margin(ui.ctx()), banner.bottom() - WORDS_UP - 44.0);
    paint_waiting(ui, Rect::from_min_size(title, vec2(384.0, 44.0)), 8);
    ui.add_space(-OVERLAP);
    let margin = Margin::symmetric(page_margin(ui.ctx()) as i8, 0);
    Frame::new().inner_margin(margin).show(ui, |ui| {
        let size = vec2(CONTINUE_WIDTH, CONTINUE_WIDTH * 9.0 / 16.0);
        let (area, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
        for index in 0..3 {
            let at = area.min + vec2(index as f32 * (size.x + 20.0), 0.0);
            paint_waiting(ui, Rect::from_min_size(at, size), 8);
        }
        ui.add_space(APART);
        grid(ui, 12, 160.0, cards::poster_height, |ui, _, rect| {
            cards::waiting_poster(ui, rect);
        });
    });
}

/// How many anime AniList couldn't be asked about yet.
fn still_unknown(ui: &mut egui::Ui, count: usize, is_offline: bool) {
    let are = if count == 1 { "is" } else { "are" };
    let until = if is_offline {
        "not looked up on AniList yet. Turn Offline mode off for that."
    } else {
        "still being looked up on AniList."
    };
    let text = format!("{count} anime in your library {are} {until}");
    slim_note(ui, "unknown", Icon::RefreshCw, &text);
}

/// How many aren't on AniList, for the user to match their files again. Says
/// whether to go there.
fn gone(ui: &mut egui::Ui, count: usize) -> bool {
    let are = if count == 1 { "isn't" } else { "aren't" };
    let text = format!(
        "{count} anime in your library {are} on AniList any more. Match the files again in Library tools."
    );
    let note = slim_note(ui, "gone", Icon::FolderSearch, &text).interact(Sense::click());
    note.widget_info(|| WidgetInfo::labeled(Role::Link, true, &text));
    focus_line(ui.painter(), &note);
    note.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A line of its own to know about.
fn slim_note(ui: &mut egui::Ui, name: &str, symbol: Icon, text: &str) -> egui::Response {
    let theme = Theme::of(ui.ctx());
    ui.add_space(16.0);
    let size = vec2(ui.available_width(), 38.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let (ground, line) = (theme.over_art(0.03), theme.line());
    painter.rect(rect, 8, ground, line, StrokeKind::Inside);
    let at = rect.left_center() + vec2(20.0, 0.0);
    paint_icon(painter, at, symbol, 14.0, theme.muted);
    let words = rect.shrink2(vec2(12.0, 9.0));
    inside(ui, name, words.with_min_x(at.x + 15.0), |ui| {
        paragraph(ui, text, theme::sans(13.0), theme.muted, 19.5, 1);
    });
    response
}

/// A button on the art.
fn tool(ui: &mut egui::Ui, symbol: Icon, label: &str) -> egui::Response {
    let button = Button::icon(symbol, label).look(Look::Word);
    button.size(Size::Small).show(ui)
}

/// A list's name and how many are on it, with a hairline between them.
fn title(ui: &mut egui::Ui, name: &str, count: usize) {
    const HEIGHT: f32 = 28.0;
    const LINE_UP: f32 = 9.5;
    const GAP: f32 = 10.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    let name = painter.layout_no_wrap(name.to_owned(), theme::bold(20.0), theme.text);
    let count = painter.layout_no_wrap(count.to_string(), theme::sans(14.0), theme.faint);
    let from = rect.left() + name.size().x + GAP;
    let to = rect.right() - count.size().x - GAP;
    painter.hline(from..=to, rect.bottom() - LINE_UP, theme.line());
    let up = |height: f32| vec2(0.0, height / 2.0);
    let count_at = rect.right_center() - vec2(count.size().x, -2.0) - up(count.size().y);
    painter.galley(count_at, count, theme.faint);
    painter.galley(rect.left_center() - up(name.size().y), name, theme.text);
    ui.add_space(16.0);
}

/// The manga being read.
fn reading_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, cards: &[&Card]) {
    if cards.is_empty() {
        return;
    }
    title(ui, "Continue reading", cards.len());
    let size = vec2(cards::ROW_WIDTH, cards::poster_height(cards::ROW_WIDTH));
    ui.add_space(4.0);
    row(ui, "reading", cards.len(), size, |ui, i, rect| {
        cards::reading_poster(ui, cx, cards[i], rect);
    });
    ui.add_space(12.0);
}

/// What the banner says, from the bottom up.
fn banner_words(ui: &mut egui::Ui, cx: &mut Cx<'_>, item: &ContinueItem) {
    let theme = Theme::of(ui.ctx());
    let is_started = item.left > 0.0;
    let id = item.media.id;
    hero::buttons(ui, |ui| {
        let label = if is_started {
            "Resume".to_owned()
        } else {
            format!("Play episode {}", item.episode)
        };
        let play = Button::new(&label).look(Look::OnArt).solid(Icon::Play);
        if play.show(ui).clicked() {
            cx.play(Play::Episode(id, item.episode));
        }
        if button(ui, Look::Word, None, "Details").clicked() {
            cx.open(Route::Anime(id));
        }
    });
    ui.add_space(16.0);
    if is_started {
        let (bar, _) = ui.allocate_exact_size(vec2(256.0, 4.0), Sense::hover());
        ui.painter().rect_filled(bar, 2, theme.over_art(0.2));
        let done = bar.with_max_x(bar.left() + bar.width() * item.watched.clamp(0.0, 1.0));
        ui.painter().rect_filled(done, 2, theme.accent);
        ui.add_space(12.0);
    }

    let number = format!("Episode {}", item.episode);
    let total = match item.media.total_episodes() {
        1.. => format!(" of {}", item.media.total_episodes()),
        _ => String::new(),
    };
    let name = match item.title.as_str() {
        "" => String::new(),
        name if name == number => String::new(),
        name => format!(" · {name}"),
    };
    let left = match item.media.duration {
        _ if is_started => format!(" · {} min left", (item.left / 60.0).round().max(1.0)),
        Some(minutes) if minutes > 0 => format!(" · {minutes} min"),
        _ => String::new(),
    };
    hero::facts(
        ui,
        &[(&number, 0.8), (&total, 0.5), (&name, 0.8), (&left, 0.5)],
    );
    ui.add_space(8.0);
    if hero::title(ui, cx.title(&item.media), true).clicked() {
        cx.open(Route::Anime(id));
    }
    ui.add_space(6.0);
    hero::label(ui, "Continue watching");
}

/// What there is before there's anything to watch.
fn welcome(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let theme = Theme::of(ui.ctx());
    let is_logged_in = cx.backend.anilist.viewer().is_some();
    let has_folder = !cx.settings.library.folders.is_empty();
    let has_extensions = !cx.backend.extensions.installed().is_empty();
    let steps = [
        Step {
            symbol: Icon::LogIn,
            title: "Connect AniList",
            text: "Sync your lists, progress and scores. Optional.",
            action: "Log in",
            look: Look::Filled,
            is_done: is_logged_in,
        },
        Step {
            symbol: Icon::FolderOpen,
            title: "Choose your library folder",
            text: "Aniko scans it and matches your files to AniList.",
            action: "Choose a folder",
            look: Look::Word,
            is_done: has_folder,
        },
        Step {
            symbol: Icon::Puzzle,
            title: "Add extensions",
            text: "Get streaming, torrent and manga providers.",
            action: "Browse extensions",
            look: Look::Word,
            is_done: has_extensions,
        },
    ];
    let frame = Frame::new()
        .stroke(theme.line())
        .corner_radius(12)
        .inner_margin(28);
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        let font = theme::bold(20.0);
        paragraph(ui, "Let’s set things up", font, theme.text, 28.0, 1);
        ui.add_space(4.0);
        let font = theme::sans(14.0);
        paragraph(ui, "Three quick steps.", font, theme.muted, 20.0, 1);
        ui.add_space(24.0);
        let mut chosen = None;
        // Below each other where there's no room to read them.
        let columns = if ui.available_width() < 640.0 { 1 } else { 3 };
        let width = (ui.available_width() + STEP_GAP) / columns as f32 - STEP_GAP;
        let rows = steps.len().div_ceil(columns) as f32;
        let size = vec2(ui.available_width(), rows * (STEP + STEP_GAP) - STEP_GAP);
        let (area, _) = ui.allocate_exact_size(size, Sense::hover());
        for (index, step) in steps.iter().enumerate() {
            let cell = vec2((index % columns) as f32, (index / columns) as f32);
            let at = area.min + cell * (vec2(width, STEP) + Vec2::splat(STEP_GAP));
            let rect = Rect::from_min_size(at, vec2(width, STEP));
            if step.show(ui, index + 1, rect) {
                chosen = Some(index);
            }
        }
        match chosen {
            Some(0) => cx.actions.push(Action::LogIn),
            Some(1) => choose_library(cx),
            Some(_) => cx.open(Route::Extensions),
            None => {}
        }
    });
}

/// How high one of the steps is, and the space between them.
const STEP: f32 = 188.0;
const STEP_GAP: f32 = 12.0;

/// Something to set up.
struct Step<'a> {
    symbol: Icon,
    title: &'a str,
    text: &'a str,
    action: &'a str,
    look: Look,
    is_done: bool,
}

impl Step<'_> {
    /// Says whether to do it.
    fn show(&self, ui: &mut egui::Ui, number: usize, rect: Rect) -> bool {
        let theme = Theme::of(ui.ctx());
        ui.painter().rect_filled(rect, 8, theme.over_art(0.03));
        inside(ui, self.title, rect.shrink(20.0), |ui| {
            if self.is_done {
                ui.multiply_opacity(0.6);
            }
            let (icon, ground, note) = if self.is_done {
                let green = theme.good();
                (green, green.gamma_multiply(0.15), " · done")
            } else {
                (theme.ink(0.8), theme.over_art(0.06), "")
            };
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                let (square, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                ui.painter().rect_filled(square, 8, ground);
                paint_icon(ui.painter(), square.center(), self.symbol, 18.0, icon);
                let text = RichText::new(format!("Step {number}{note}"));
                ui.label(text.size(12.0).color(theme.faint));
            });
            ui.add_space(12.0);
            paragraph(ui, self.title, theme::medium(16.0), theme.text, 24.0, 1);
            ui.add_space(12.0);
            paragraph(ui, self.text, theme::sans(14.0), theme.muted, 20.0, 2);
            let at_end = Layout::bottom_up(Align::Min);
            let action = Button::new(self.action).look(self.look).size(Size::Small);
            !self.is_done && ui.with_layout(at_end, |ui| action.show(ui)).inner.clicked()
        })
    }
}
