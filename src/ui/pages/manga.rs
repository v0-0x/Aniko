//! The manga on the user's lists, and those that were downloaded.

use egui::{Rect, Sense, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anilist::{MediaKind, Status};
use crate::images;
use crate::jobs::Fetch;
use crate::manga::{self, Shelf};
use crate::ui::cards;
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, empty, grid, line, loading, muted, page_title_with, paint_icon, paint_line,
    paint_picture, tabs,
};
use crate::util::format::count;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    List(Status),
    Downloaded,
}

#[derive(Default)]
pub struct MangaPage {
    /// The first list that isn't empty, until one is chosen.
    tab: Option<Tab>,
    /// Those that were downloaded, and the revision they're from.
    shelves: Fetch<Vec<Shelf>>,
    revision: u64,
}

impl Page for MangaPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.shelves.poll();
        let revision = cx.backend.revision();
        if self.revision != revision {
            self.revision = revision;
            let list = cx.backend.run(|b| manga::shelves(b));
            self.shelves.start(list);
        }
        content(ui, |ui| {
            let Some(mine) = cx.mine else {
                return loading(ui);
            };
            let count = |status: &Status| mine.manga.get(status).map_or(0, Vec::len);
            let first = Status::ALL.into_iter().find(|s| count(s) > 0);
            let has_shelves = self.shelves.get().is_some_and(|s| !s.is_empty());
            let first = match first {
                None if has_shelves => Tab::Downloaded,
                first => Tab::List(first.unwrap_or(Status::Current)),
            };
            let mut tab = self.tab.unwrap_or(first);
            let shown = match tab {
                Tab::List(status) => mine.manga.get(&status).map_or(&[][..], Vec::as_slice),
                Tab::Downloaded => &[],
            };
            page_title_with(ui, "Manga", |ui| {
                if button(ui, Look::Word, Some(Icon::Search), "Find manga").clicked() {
                    cx.open(Route::SearchManga);
                }
                let dice = shown.len() > 1
                    && button(ui, Look::Word, Some(Icon::Dices), "Surprise me").clicked();
                if dice {
                    let at = ui.input(|i| i.time.to_bits()) as usize;
                    cx.open_media(&shown[at % shown.len()].media);
                }
            });
            self.no_provider(ui, cx);
            ui.add_space(8.0);
            let lists =
                Status::ALL.map(|s| (Tab::List(s), s.label(MediaKind::Manga), Some(count(&s))));
            let downloaded = self.shelves.get().map(Vec::len);
            let downloaded = (Tab::Downloaded, "Downloaded", downloaded);
            let options: Vec<_> = lists.into_iter().chain([downloaded]).collect();
            tabs(ui, &mut tab, &options);
            if tab != self.tab.unwrap_or(first) {
                self.tab = Some(tab);
            }
            ui.add_space(16.0);
            if tab == Tab::Downloaded {
                return self.downloaded(ui, cx);
            }
            if shown.is_empty() {
                let text = "Add manga to your list from its page.";
                return empty(ui, Icon::BookOpen, "Nothing here", text);
            }
            let height = cards::poster_height;
            let width = cards::poster_width(&cx.settings.ui);
            grid(ui, shown.len(), width, height, |ui, i, rect| {
                cards::my_poster(ui, cx, &shown[i], rect);
            });
        });
    }
}

impl MangaPage {
    fn no_provider(&self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        if !cx.backend.extensions.manga_providers().is_empty() {
            return;
        }
        line(ui, |ui| {
            muted(
                ui,
                "Chapters come from extensions, and none is installed yet.",
            );
            let symbol = Some(Icon::Puzzle);
            if button(ui, Look::Filled, symbol, "Find one").clicked() {
                cx.open(Route::Extensions);
            }
        });
    }

    fn downloaded(&self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        let folder = manga::library(&cx.settings.manga).dir;
        let Some(shelves) = self.shelves.get() else {
            return match self.shelves.error() {
                Some(e) => {
                    let title = "Couldn't read the manga folder";
                    empty(ui, Icon::FolderX, title, &e.to_string());
                }
                None => loading(ui),
            };
        };
        if shelves.is_empty() {
            let folder = folder.display();
            let text = format!("Download chapters from a manga's page. They're kept in {folder}.");
            return empty(ui, Icon::Download, "No downloaded manga", &text);
        }
        muted(ui, format!("In {}", folder.display()));
        ui.add_space(8.0);
        let height = cards::poster_height;
        let width = cards::poster_width(&cx.settings.ui);
        grid(ui, shelves.len(), width, height, |ui, i, rect| {
            shelf_card(ui, cx, &shelves[i], rect);
        });
    }
}

fn shelf_card(ui: &mut egui::Ui, cx: &mut Cx<'_>, shelf: &Shelf, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let series = &shelf.series;
    let id = ui.scope_id().with(series.anilist_id);
    let response = ui.interact(rect, id, Sense::click());
    let lift = ui
        .ctx()
        .animate_bool_with_time(id.with("lift"), response.hovered(), 0.18);
    let picture = rect.with_max_y(rect.top() + rect.width() * 1.5);
    let picture = picture.translate(vec2(0.0, -4.0 * lift));
    let painter = ui.painter();
    painter.rect_filled(picture, theme::RADIUS, theme.surface);
    let center = picture.center();
    paint_icon(painter, center, Icon::BookOpen, 28.0, theme.faint);
    if let Some(cover) = &shelf.cover {
        let url = images::file_url(cover);
        paint_picture(ui, cx.images, &url, picture, theme::RADIUS, 1.0);
    }
    let at = egui::pos2(rect.left() + 1.0, rect.top() + rect.width() * 1.5 + 9.0);
    let (font, width) = (theme::medium(13.0), rect.width());
    paint_line(painter, at, &series.title, font, theme.text, width);
    let mut facts = count(shelf.count, "chapter");
    if !shelf.latest.is_empty() {
        facts += &format!(" · up to {}", shelf.latest);
    }
    if let Some(host) = &shelf.host {
        facts += &format!(" · on {}", host.name);
    }
    let at = at + vec2(0.0, 19.0);
    paint_line(painter, at, &facts, theme::sans(12.0), theme.faint, width);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        cx.open(Route::MangaEntry(series.anilist_id));
    }
}
