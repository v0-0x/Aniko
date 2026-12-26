//! The anime there are files of.

mod rows;

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use egui::{RichText, Sense, Stroke, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anilist::{MediaId, MediaKind};
use crate::backend::NoticeKind;
use crate::library::{Host, Source};
use crate::shelf::{Format, List, Shelf, ShelfLook, Sort};
use crate::ui::cards;
use crate::ui::cx::{Action, Cx, Page, Route, Section, ToolsTab};
use crate::ui::folder_choice::choose_library;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Chip, Hint, Item, Look, button, choices, empty, framed, grid, icon, icon_field,
    icon_link, menu, menu_label, menu_line, page_title_with, plain_heading, progress_line, row,
    rows as in_rows, waiting_posters, with_end,
};
use crate::util::format::{count, file_size};
use crate::util::process;

/// Where it's remembered how the library is shown.
const LOOK: &str = "library-look";

/// How far the page's parts are from each other, and how round the corners of
/// its buttons are.
const SECTIONS: f32 = 32.0;
const ROUNDER: u8 = 10;

#[derive(Default)]
pub struct LibraryPage {
    /// Once the page was opened.
    look: Option<ShelfLook>,
    filter: String,
    /// Whose files are shown.
    source: Source,
    /// Those of one computer only, and what they were taken from.
    of_one: Option<(Arc<Shelf>, Source, Arc<Shelf>)>,
    shown: Shown,
    /// Those whose files are listed.
    open: HashSet<MediaId>,
}

/// What's shown, and what it was chosen by.
#[derive(Default)]
struct Shown {
    shelf: Arc<Shelf>,
    look: ShelfLook,
    filter: String,
    /// Places in the shelf.
    anime: Vec<usize>,
}

impl Page for LibraryPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        content(ui, |ui| {
            let has_folder = !cx.settings.library.folders.is_empty() && !cx.settings.library.off;
            self.head(ui, cx, has_folder);
            let hosts = cx.backend.sharing.hosts();
            let is_there = match &self.source {
                Source::All => true,
                Source::Here => !hosts.is_empty() && !cx.settings.library.off,
                Source::Host(id) => hosts.iter().any(|host| host.id == *id),
            };
            if !is_there {
                self.source = Source::All;
            }
            let Some(mine) = cx.mine else {
                ui.add_space(SECTIONS);
                return waiting_posters(ui, cards::poster_width(&cx.settings.ui));
            };
            let shelf = self.of_source(cx, &mine.shelf);
            self.summary(ui, cx, &shelf, &hosts, mine.unknown);
            if !hosts.is_empty() {
                self.choose_source(ui, cx, &hosts);
            }
            // What's below is that far from what's above it.
            ui.add_space(SECTIONS - ui.spacing().item_spacing.y);
            if !shelf.anime.is_empty() {
                return self.anime(ui, cx, &shelf);
            }
            if let Some(progress) = cx.backend.scan_progress().filter(|_| has_folder) {
                scanning(ui, &progress.message, progress.done, progress.total);
            } else {
                nothing(ui, cx);
            }
        });
    }
}

fn open(cx: &Cx<'_>, folder: &Path) {
    if let Err(e) = process::open_folder(folder) {
        cx.backend.notify(NoticeKind::Error, e.0);
    }
}

/// The first scan, which can take a while.
fn scanning(ui: &mut egui::Ui, message: &str, done: usize, total: usize) {
    const WIDTH: f32 = 576.0;
    const MARGIN: f32 = 24.0;
    let theme = Theme::of(ui.ctx());
    ui.vertical_centered(|ui| {
        ui.set_max_width(WIDTH);
        framed(ui, |ui| {
            egui::Frame::new().inner_margin(MARGIN).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    ui.label(icon(Icon::FolderSync, 20.0).color(theme.accent_word()));
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 4.0;
                        ui.label(RichText::new("Scanning your library…").font(theme::bold(16.0)));
                        let message = match message {
                            "" => "Looking for video files…",
                            message => message,
                        };
                        let message = RichText::new(message).color(theme.muted);
                        ui.add(egui::Label::new(message).truncate());
                    });
                });
                ui.add_space(8.0);
                let size = vec2(ui.available_width(), 6.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                progress_line(ui.painter(), rect, done as f32 / total.max(1) as f32);
                ui.add_space(4.0);
                let note = RichText::new("A big first scan can take a few minutes.");
                let note = note.size(12.0).color(theme.faint);
                ui.with_layout(egui::Layout::top_down(egui::Align::Min), |ui| {
                    ui.label(note)
                });
            });
        });
    });
}

fn nothing(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let library = &cx.settings.library;
    if library.off {
        let text = "No other device is sharing one right now.";
        empty(ui, Icon::Share2, "This computer's library is off", text);
        let more = |ui: &mut egui::Ui| button(ui, Look::Filled, None, "Other devices").clicked();
        if ui.vertical_centered(more).inner {
            cx.open(Route::SettingsAt(Section::Devices));
        }
        return;
    }
    let Some(folder) = library.folders.first() else {
        let text = "Pick the folder your anime is in.";
        empty(ui, Icon::HardDrive, "Choose your library folder", text);
        ui.vertical_centered(|ui| {
            if button(ui, Look::Filled, Some(Icon::FolderOpen), "Choose a folder").clicked() {
                choose_library(cx);
            }
        });
        return;
    };
    let text = format!(
        "Download episodes, or copy video files to {}.",
        folder.display()
    );
    empty(ui, Icon::HardDrive, "No downloaded anime yet", &text);
    let scan = |ui: &mut egui::Ui| button(ui, Look::Word, Some(Icon::FolderSync), "Scan now");
    if ui.vertical_centered(scan).inner.clicked() {
        cx.backend.scan(false);
    }
}

impl LibraryPage {
    fn head(&self, ui: &mut egui::Ui, cx: &mut Cx<'_>, has_folder: bool) {
        page_title_with(ui, "Local library", |ui| {
            let is_mine = !matches!(self.source, Source::Host(_)) && has_folder;
            if is_mine {
                let is_scanning = cx.backend.scan_progress().is_some();
                let label = if is_scanning { "Scanning…" } else { "Scan" };
                let scan = Button::new(label).look(Look::Filled).rounded(ROUNDER);
                let scan = scan.with(Icon::FolderSync).loading(is_scanning).show(ui);
                if scan.hint("Scan for new files").clicked() {
                    cx.backend.scan(false);
                }
            }
            let icon = |ui: &mut egui::Ui, symbol, label| {
                let button = Button::icon(symbol, label).look(Look::Word);
                button.rounded(ROUNDER).show(ui).clicked()
            };
            if is_mine
                && let Some(folder) = cx.settings.library.folders.first()
                && icon(ui, Icon::FolderOpen, "Open library folder")
            {
                open(cx, folder);
            }
            if !cx.backend.sharing.takers().is_empty() && icon(ui, Icon::Upload, "Upload") {
                let to = match &self.source {
                    Source::Host(id) => Some(id.clone()),
                    _ => None,
                };
                cx.actions.push(Action::Upload(to));
            }
        });
        // The line below it belongs to it.
        ui.add_space(-6.0);
    }

    /// Everyone's files, or only those of one computer.
    fn choose_source(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, hosts: &[Host]) {
        let mut options = vec![(Source::All, "Every library", Icon::Library)];
        if !cx.settings.library.off {
            options.push((Source::Here, "This computer", Icon::HardDrive));
        }
        for host in hosts {
            let source = Source::Host(host.id.clone());
            options.push((source, host.name.as_str(), Icon::Share2));
        }
        ui.add_space(12.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for (source, name, symbol) in options {
                let chip = Chip::new(name).with(symbol);
                if chip.show(ui, self.source == source).clicked() {
                    self.source = source;
                }
            }
        });
    }

    fn of_source(&mut self, cx: &Cx<'_>, all: &Arc<Shelf>) -> Arc<Shelf> {
        if self.source == Source::All {
            self.of_one = None;
            return Arc::clone(all);
        }
        if let Some((from, source, shelf)) = &self.of_one
            && Arc::ptr_eq(from, all)
            && *source == self.source
        {
            return Arc::clone(shelf);
        }
        let anime = all
            .anime
            .iter()
            .map(|a| (Arc::clone(&a.media), a.entry.clone()));
        let files = cx.backend.files().of(&self.source);
        let shelf = Arc::new(Shelf::new(anime, &files));
        self.of_one = Some((Arc::clone(all), self.source.clone(), Arc::clone(&shelf)));
        shelf
    }

    /// Whose files these are and how many, and what still needs a hand.
    fn summary(
        &self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        shelf: &Shelf,
        hosts: &[Host],
        unknown: usize,
    ) {
        let theme = Theme::of(ui.ctx());
        let of = match &self.source {
            Source::Host(id) => hosts.iter().find(|host| host.id == *id),
            _ => None,
        };
        let mut facts: Vec<String> = Vec::new();
        facts.extend(of.map(|host| format!("Shared by {}", host.name)));
        if !shelf.anime.is_empty() {
            facts.push(format!("{} anime", shelf.anime.len()));
            facts.push(count(shelf.episodes(), "episode"));
            facts.push(file_size(shelf.size()));
        }
        let unmatched = match of {
            None => cx.backend.files().unmatched.len(),
            Some(_) => 0,
        };
        if facts.is_empty() && unknown == 0 && unmatched == 0 {
            return;
        }
        let size = vec2(ui.available_width(), 20.0);
        let layout = egui::Layout::left_to_right(egui::Align::Center);
        ui.allocate_ui_with_layout(size, layout, |ui| {
            ui.spacing_mut().item_spacing.x = 16.0;
            if !facts.is_empty() {
                ui.label(RichText::new(facts.join(" · ")).color(theme.muted));
            }
            if unknown > 0 {
                let text = format!("{unknown} still being looked up");
                ui.label(RichText::new(text).color(theme.muted));
            }
            if unmatched > 0 {
                let label = count(unmatched, "unmatched file");
                let color = theme.warning_link();
                if icon_link(ui, Icon::FolderSearch, &label, color).clicked() {
                    cx.open(Route::LibraryTools(ToolsTab::Unmatched));
                }
            }
        });
    }

    fn anime(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, shelf: &Arc<Shelf>) {
        if self.filter.is_empty() {
            newest(ui, cx, shelf);
        }
        let saved = || cx.backend.db.get_kv(LOOK).unwrap_or_default();
        let before = self.look.get_or_insert_with(saved).clone();
        let mut look = before.clone();
        self.look_row(ui, shelf, &mut look);
        if look != before {
            if let Err(e) = cx.backend.db.set_kv(LOOK, &look) {
                cx.backend.notify(NoticeKind::Error, e.0);
            }
            self.look = Some(look.clone());
        }
        ui.add_space(16.0);

        self.choose(cx, shelf, look);
        let shown = &self.shown.anime;
        if shown.is_empty() {
            let text = "Try another filter or search.";
            return empty(ui, Icon::Search, "Nothing matches", text);
        }
        if self.shown.look.is_list {
            let line = Theme::of(ui.ctx()).line();
            let top = ui.cursor().top();
            ui.painter().hline(ui.max_rect().x_range(), top, line);
            in_rows(ui, |ui| {
                for index in shown {
                    rows::show(ui, cx, &shelf.anime[*index], &mut self.open);
                }
            });
            return;
        }
        let width = cards::poster_width(&cx.settings.ui);
        let height = cards::poster_height;
        grid(ui, shown.len(), width, height, |ui, i, rect| {
            let anime = &shelf.anime[shown[i]];
            cards::shelved_poster(ui, cx, anime, rect);
        });
    }

    /// Which of the lists is shown, a filter, and the rest in one menu.
    fn look_row(&mut self, ui: &mut egui::Ui, shelf: &Shelf, look: &mut ShelfLook) {
        const FIELD: f32 = 240.0;
        const MENU: f32 = 36.0;
        let mut options = vec![(None, "All")];
        options.extend(shelf.lists(look).into_iter().map(|(list, _)| {
            let name = match list {
                List::On(status) => status.label(MediaKind::Anime),
                List::None => "Not on my list",
            };
            (Some(list), name)
        }));
        let mut chosen = shelf.list(look);
        let mut changed = false;
        let lists = |ui: &mut egui::Ui| changed = choices(ui, &mut chosen, &options);
        with_end(ui, FIELD + 8.0 + MENU, lists, |ui| {
            look_menu(ui, shelf, look);
            let hint = "Filter by title…";
            icon_field(ui, Icon::Search, &mut self.filter, hint, FIELD);
        });
        if changed {
            look.list = chosen;
        }
    }

    /// Chooses anew what's shown when something it depends on changed.
    fn choose(&mut self, cx: &Cx<'_>, shelf: &Arc<Shelf>, look: ShelfLook) {
        let shown = &self.shown;
        let is_same = Arc::ptr_eq(&shown.shelf, shelf);
        if is_same && shown.look == look && shown.filter == self.filter {
            return;
        }
        let language = cx.settings.ui.title_language;
        self.shown = Shown {
            anime: shelf.shown(&look, &self.filter, language),
            shelf: Arc::clone(shelf),
            filter: self.filter.clone(),
            look,
        };
    }
}

/// The episodes that came last.
fn newest(ui: &mut egui::Ui, cx: &mut Cx<'_>, shelf: &Shelf) {
    if shelf.new.is_empty() {
        return;
    }
    plain_heading(ui, "Recently added", "");
    ui.add_space(12.0);
    let size = vec2(300.0, cards::episode_height(300.0));
    row(ui, "new", shelf.new.len(), size, |ui, i, rect| {
        cards::batch_card(ui, cx, &shelf.new[i], rect);
    });
    ui.add_space(36.0);
}

/// The kind of anime, their order, and covers or rows.
fn look_menu(ui: &mut egui::Ui, shelf: &Shelf, look: &mut ShelfLook) {
    const SORTS: [(Sort, &str); 5] = [
        (Sort::Added, "Recently added"),
        (Sort::Title, "Title"),
        (Sort::Unwatched, "Most unwatched"),
        (Sort::Episodes, "Most episodes"),
        (Sort::Size, "Largest on disk"),
    ];
    let formats = shelf.formats(look);
    let format = shelf.format(look);
    let opener = Button::icon(Icon::SlidersHorizontal, "Type, sort and view");
    let opener = opener.look(Look::Word).rounded(ROUNDER).show(ui);
    if format.is_some() {
        let theme = Theme::of(ui.ctx());
        let line = Stroke::new(1.0, theme.text);
        let rect = opener.rect;
        let y = rect.bottom() - 0.5;
        ui.painter().hline(rect.x_range(), y, line);
    }
    menu(&opener).show(|ui| {
        let choice =
            |ui: &mut egui::Ui, is_on, label: &str| Item::new(label).ticked(is_on).show(ui);
        if formats.len() > 1 || format.is_some() {
            menu_label(ui, "Type");
            let all: usize = formats.iter().map(|(_, count)| count).sum();
            let options = formats.iter().map(|(f, count)| (Some(*f), *count));
            for (option, count) in std::iter::once((None, all)).chain(options) {
                let name = option.map_or("All types", format_name);
                let item = Item::new(name).ticked(format == option);
                if item.note(&count.to_string()).show(ui) {
                    look.format = option;
                }
            }
            menu_line(ui);
        }
        menu_label(ui, "Sort by");
        for (sort, name) in SORTS {
            if choice(ui, look.sort == sort, name) {
                look.sort = sort;
            }
        }
        menu_line(ui);
        menu_label(ui, "View");
        let views = [
            (false, Icon::LayoutGrid, "Grid"),
            (true, Icon::List, "List"),
        ];
        for (is_list, symbol, name) in views {
            let item = Item::new(name).with(symbol).on(look.is_list == is_list);
            if item.show(ui) {
                look.is_list = is_list;
            }
        }
    });
}

fn format_name(format: Format) -> &'static str {
    match format {
        Format::Series => "TV series",
        Format::Movie => "Movies",
        Format::Extra => "OVAs, ONAs & specials",
    }
}
