//! The anime there are files of.

mod rows;

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use egui::{Popup, Sense, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anilist::{MediaId, MediaKind};
use crate::backend::NoticeKind;
use crate::library::Source;
use crate::shelf::{Format, List, Shelf, ShelfLook, Sort};
use crate::ui::cards;
use crate::ui::cx::{Action, Cx, Page, Route, ToolsTab};
use crate::ui::folder_choice::choose_library;
use crate::ui::theme;
use crate::ui::widgets::{
    Look, button, choices, empty, grid, heading, icon_button, line, loading, menu_choice,
    menu_label, muted, page_title_with, progress_line, row, rows as in_rows, tabs, text_field,
};
use crate::util::format::{count, file_size};
use crate::util::process;

/// Where it's remembered how the library is shown.
const LOOK: &str = "library-look";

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
            let Some(mine) = cx.mine else {
                return loading(ui);
            };
            self.choose_source(ui, cx);
            let shelf = self.of_source(cx, &mine.shelf);
            if has_folder || !shelf.anime.is_empty() {
                self.summary(ui, cx, &shelf);
            }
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
    ui.vertical_centered(|ui| {
        ui.add_space(72.0);
        heading_word(ui, "Scanning your library…");
        muted(ui, message);
        ui.add_space(8.0);
        let (rect, _) = ui.allocate_exact_size(vec2(420.0, 4.0), Sense::hover());
        let share = done as f32 / total.max(1) as f32;
        progress_line(ui.painter(), rect, share);
        ui.add_space(8.0);
        muted(ui, "A big first scan can take a few minutes.");
    });
}

fn heading_word(ui: &mut egui::Ui, text: &str) {
    ui.label(egui::RichText::new(text).font(theme::bold(15.0)));
}

fn nothing(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let library = &cx.settings.library;
    if library.off {
        let text = "Turn it on under Settings › Library to see your files here.";
        return empty(ui, Icon::HardDrive, "Your library is off", text);
    }
    let Some(folder) = library.folders.first() else {
        let text = "Choose the folder your anime is in, and it's found and matched by itself.";
        empty(ui, Icon::FolderPlus, "No library folder yet", text);
        ui.vertical_centered(|ui| {
            if button(ui, Look::Filled, Some(Icon::FolderOpen), "Choose a folder").clicked() {
                choose_library(cx);
            }
        });
        return;
    };
    let text = format!(
        "Download episodes, or copy videos to {}, then scan.",
        folder.display()
    );
    empty(ui, Icon::HardDrive, "No anime here yet", &text);
}

impl LibraryPage {
    fn head(&self, ui: &mut egui::Ui, cx: &mut Cx<'_>, has_folder: bool) {
        page_title_with(ui, "Library", |ui| {
            if has_folder {
                let is_scanning = cx.backend.scan_progress().is_some();
                let label = if is_scanning { "Scanning…" } else { "Scan" };
                let scan = button(ui, Look::Word, Some(Icon::FolderSync), label);
                if scan.on_hover_text("Look for new files").clicked() && !is_scanning {
                    cx.backend.scan(false);
                }
                if button(ui, Look::Word, Some(Icon::Wrench), "Library tools").clicked() {
                    cx.open(Route::LibraryTools(ToolsTab::Folders));
                }
            }
            if !cx.backend.sharing.takers().is_empty()
                && icon_button(ui, Icon::Upload, "Send files to another computer").clicked()
            {
                let to = match &self.source {
                    Source::Host(id) => Some(id.clone()),
                    _ => None,
                };
                cx.actions.push(Action::Upload(to));
            }
            if has_folder
                && let Some(folder) = cx.settings.library.folders.first()
                && icon_button(ui, Icon::FolderOpen, "Open the library's folder").clicked()
            {
                open(cx, folder);
            }
        });
    }

    /// Everyone's files, or only those of one computer.
    fn choose_source(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        let hosts = cx.backend.sharing.hosts();
        if hosts.is_empty() {
            self.source = Source::All;
            return;
        }
        let mut options = vec![(Source::All, "Every library")];
        if !cx.settings.library.off {
            options.push((Source::Here, "This computer"));
        }
        let shared = hosts.iter();
        options.extend(shared.map(|h| (Source::Host(h.id.clone()), h.name.as_str())));
        if !options.iter().any(|(source, _)| *source == self.source) {
            self.source = Source::All;
        }
        choices(ui, &mut self.source, &options);
        ui.add_space(8.0);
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

    /// How much there is, and what still needs a hand.
    fn summary(&self, ui: &mut egui::Ui, cx: &mut Cx<'_>, shelf: &Shelf) {
        line(ui, |ui| {
            if !shelf.anime.is_empty() {
                let episodes = count(shelf.episodes(), "episode");
                let size = file_size(shelf.size());
                muted(
                    ui,
                    format!("{} anime · {episodes} · {size}", shelf.anime.len()),
                );
            }
            if matches!(self.source, Source::Host(_)) {
                return;
            }
            let unmatched = cx.backend.files().unmatched.len();
            if unmatched > 0 {
                let label = count(unmatched, "unmatched file");
                if button(ui, Look::Word, Some(Icon::FolderSearch), &label).clicked() {
                    cx.open(Route::LibraryTools(ToolsTab::Unmatched));
                }
            }
        });
        ui.add_space(12.0);
    }

    fn anime(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, shelf: &Arc<Shelf>) {
        if self.filter.is_empty() {
            newest(ui, cx, shelf);
        }
        let saved = || cx.backend.db.get_kv(LOOK).unwrap_or_default();
        let before = self.look.get_or_insert_with(saved).clone();
        let mut look = before.clone();
        self.lists(ui, shelf, &mut look);
        line(ui, |ui| {
            text_field(ui, &mut self.filter, "Filter by title", 280.0);
            ui.add_space(8.0);
            look_menu(ui, shelf, &mut look);
        });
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
            let text = "Try another list or title.";
            return empty(ui, Icon::ListFilter, "Nothing here", text);
        }
        if self.shown.look.is_list {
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

    /// Which of the lists is shown.
    fn lists(&self, ui: &mut egui::Ui, shelf: &Shelf, look: &mut ShelfLook) {
        let lists = shelf.lists(look);
        let all = lists.iter().map(|(_, count)| count).sum();
        let mut options = vec![(None, "All", Some(all))];
        options.extend(lists.into_iter().map(|(list, count)| {
            let name = match list {
                List::On(status) => status.label(MediaKind::Anime),
                List::None => "Not on my list",
            };
            (Some(list), name, Some(count))
        }));
        let mut chosen = shelf.list(look);
        let before = chosen;
        tabs(ui, &mut chosen, &options);
        if chosen != before {
            look.list = chosen;
        }
        ui.add_space(6.0);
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
    heading(ui, "Recently added", None);
    let size = vec2(300.0, cards::episode_height(300.0));
    let picture = size.x * 9.0 / 16.0;
    row(ui, "new", shelf.new.len(), size, picture, |ui, i, rect| {
        cards::batch_card(ui, cx, &shelf.new[i], rect);
    });
    ui.add_space(30.0);
}

/// The kind of anime, their order, and covers or rows.
fn look_menu(ui: &mut egui::Ui, shelf: &Shelf, look: &mut ShelfLook) {
    const SORTS: [(Sort, &str); 5] = [
        (Sort::Added, "Recently added"),
        (Sort::Title, "Title"),
        (Sort::Unwatched, "Most unwatched"),
        (Sort::Episodes, "Most episodes"),
        (Sort::Size, "Largest on the disk"),
    ];
    let formats = shelf.formats(look);
    let format = shelf.format(look);
    if formats.len() > 1 || format.is_some() {
        let name = format.map_or("All kinds", format_name);
        let menu = button(ui, Look::Word, Some(Icon::ChevronDown), name);
        Popup::menu(&menu).show(|ui| {
            let all: usize = formats.iter().map(|(_, count)| count).sum();
            if menu_choice(ui, format.is_none(), &format!("All kinds  {all}")) {
                look.format = None;
            }
            for (option, count) in &formats {
                let label = format!("{}  {count}", format_name(*option));
                if menu_choice(ui, format == Some(*option), &label) {
                    look.format = Some(*option);
                }
            }
        });
    }
    let chosen = SORTS.iter().find(|(sort, _)| *sort == look.sort);
    let name = chosen.map_or("Sort", |(_, name)| name);
    let menu = button(ui, Look::Word, Some(Icon::ArrowUpDown), name);
    Popup::menu(&menu).show(|ui| {
        menu_label(ui, "Sort by");
        for (sort, name) in SORTS {
            if menu_choice(ui, look.sort == sort, name) {
                look.sort = sort;
            }
        }
    });
    let (symbol, name) = match look.is_list {
        true => (Icon::LayoutGrid, "Show covers"),
        false => (Icon::List, "Show rows with what's on the disk"),
    };
    if icon_button(ui, symbol, name).clicked() {
        look.is_list = !look.is_list;
    }
}

fn format_name(format: Format) -> &'static str {
    match format {
        Format::Series => "Series",
        Format::Movie => "Movies",
        Format::Extra => "OVAs, ONAs and specials",
    }
}
