//! The manga on the user's lists, and those that were downloaded.

use egui::{Rect, RichText, Role, Sense, WidgetInfo, vec2};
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
    Button, Look, Size, below_empty, button, chips, empty, focus_line, grid, grid_apart, icon,
    inside, loading, page_head, paint_icon, paint_in_line, paint_picture, step,
};
use crate::util::format::count;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    List(Status),
    Downloaded,
}

impl Default for Tab {
    fn default() -> Self {
        Self::List(Status::Current)
    }
}

#[derive(Default)]
pub struct MangaPage {
    tab: Tab,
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
            let list = cx.backend.run(|b| {
                let mut shelves = manga::shelves(b)?;
                shelves.sort_by_cached_key(|s| host_id(s).map(str::to_owned));
                Ok(shelves)
            });
            self.shelves.start(list);
        }
        content(ui, |ui| {
            let mine = cx.mine;
            let list = |status: &Status| {
                let list = mine.and_then(|mine| mine.manga.get(status));
                list.map_or(&[][..], Vec::as_slice)
            };
            let shown = match &self.tab {
                Tab::List(status) => list(status),
                Tab::Downloaded => &[],
            };
            page_head(ui, "Manga", (None, ""), |ui| {
                if find_button().show(ui).clicked() {
                    cx.open(Route::SearchManga);
                }
                let dice = shown.len() > 1
                    && button(ui, Look::Word, Some(Icon::Dices), "Surprise me").clicked();
                if dice {
                    let at = ui.input(|i| i.time.to_bits()) as usize;
                    cx.open_media(&shown[at % shown.len()].media);
                }
            });
            if cx.backend.extensions.manga_providers().is_empty() {
                no_provider(ui, cx);
            }
            let lists = Status::ALL.map(|s| {
                let name = s.label(MediaKind::Manga);
                (Tab::List(s), name, Some(list(&s).len()))
            });
            let downloaded = (Tab::Downloaded, "Downloaded", None);
            let options: Vec<_> = lists.into_iter().chain([downloaded]).collect();
            chips(ui, &mut self.tab, &options);
            ui.add_space(24.0);
            if self.tab == Tab::Downloaded {
                return self.downloaded(ui, cx);
            }
            let height = cards::poster_height;
            let width = cards::poster_width(&cx.settings.ui);
            if mine.is_none() {
                grid(ui, 12, width, height, |ui, _, rect| {
                    cards::waiting_poster(ui, rect);
                });
            } else if shown.is_empty() {
                let text = "Add manga to your list from its page.";
                empty(ui, Icon::BookOpen, "Nothing here", text);
                if below_empty(ui, find_button()) {
                    cx.open(Route::SearchManga);
                }
            }
            grid(ui, shown.len(), width, height, |ui, i, rect| {
                cards::my_poster(ui, cx, &shown[i], rect);
            });
        });
    }
}

fn find_button() -> Button<'static> {
    Button::new("Find manga").with(Icon::Search)
}

/// Says that there's nothing to read chapters from, and where to get it.
fn no_provider(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 50.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    for y in [rect.top() + 0.5, rect.bottom() - 0.5] {
        painter.hline(rect.x_range(), y, theme.line());
    }
    let middle = rect.left_center();
    paint_icon(
        painter,
        middle + vec2(8.0, 0.0),
        Icon::Puzzle,
        16.0,
        theme.muted,
    );
    let at = middle + vec2(28.0, -10.0);
    let text = "No manga provider installed";
    let font = theme::sans(14.0);
    paint_in_line(
        painter,
        at,
        20.0,
        text,
        font,
        theme.muted,
        rect.width() - 160.0,
    );
    inside(ui, "marketplace", rect.shrink2(vec2(0.0, 9.0)), |ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Min), |ui| {
            let button = Button::new("Marketplace").look(Look::Filled);
            if button.size(Size::Small).show(ui).clicked() {
                cx.open(Route::Marketplace);
            }
        });
    });
    ui.add_space(24.0);
}

impl MangaPage {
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
            let text = format!(
                "Download chapters from a manga's page. They're kept in {folder} or on your server."
            );
            return empty(ui, Icon::Download, "No downloaded manga", &text);
        }
        // Those of a computer are together.
        for (index, some) in shelves
            .chunk_by(|a, b| host_id(a) == host_id(b))
            .enumerate()
        {
            if index > 0 {
                ui.add_space(24.0);
            }
            let theme = Theme::of(ui.ctx());
            let words = |text: String| RichText::new(text).size(14.0).color(theme.muted);
            match some.first().and_then(|shelf| shelf.host.as_ref()) {
                None => {
                    let text = format!("On this device · {}", folder.display());
                    ui.label(words(text));
                }
                Some(host) => {
                    ui.horizontal(|ui| {
                        ui.label(icon(Icon::HardDrive, 16.0).color(theme.muted));
                        ui.label(words(format!("On {}", host.name)));
                    });
                }
            }
            ui.add_space(8.0);
            let gap = egui::Vec2::splat(20.0);
            let height = |width: f32| width * 1.5 + 44.0;
            ui.push_id(index, |ui| {
                grid_apart(ui, some.len(), 150.0, gap, height, |ui, i, rect| {
                    shelf_card(ui, cx, &some[i], rect);
                });
            });
        }
    }
}

fn host_id(shelf: &Shelf) -> Option<&str> {
    shelf.host.as_ref().map(|host| &*host.id)
}

fn shelf_card(ui: &mut egui::Ui, cx: &mut Cx<'_>, shelf: &Shelf, rect: Rect) {
    const RADIUS: u8 = 8;
    let theme = Theme::of(ui.ctx());
    let series = &shelf.series;
    let id = ui.scope_id().with(series.anilist_id);
    let response = ui.interact(rect, id, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, &series.title));
    focus_line(ui.painter(), &response);
    step(&response);
    let picture = rect.with_max_y(rect.top() + rect.width() * 1.5);
    let painter = ui.painter();
    painter.rect_filled(picture, RADIUS, theme.surface);
    if let Some(cover) = &shelf.cover {
        let url = images::file_url(cover);
        paint_picture(ui, cx.images, &url, picture, RADIUS, 1.0);
    } else {
        let center = picture.center();
        paint_icon(painter, center, Icon::BookOpen, 32.0, theme.muted);
    }
    let at = picture.left_bottom() + vec2(0.0, 8.0);
    let (font, width) = (theme::medium(14.0), rect.width());
    paint_in_line(painter, at, 20.0, &series.title, font, theme.text, width);
    let mut facts = count(shelf.count, "chapter");
    if !shelf.latest.is_empty() {
        facts += &format!(" · up to {}", shelf.latest);
    }
    let at = at + vec2(0.0, 20.0);
    paint_in_line(
        painter,
        at,
        16.0,
        &facts,
        theme::sans(12.0),
        theme.muted,
        width,
    );
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() {
        cx.open(Route::MangaEntry(series.anilist_id));
    }
}
