//! The files in the user's folders, by anime, and those nothing was found for.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{RichText, ScrollArea, Sense, pos2, vec2};
use lucide_icons::Icon;

use super::content;
use super::lists::matching;
use crate::anilist::{Media, MediaPage, SearchParams};
use crate::jobs::Fetch;
use crate::library::{Host, Index, LocalFile};
use crate::ui::cards::{self, format_name};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, choices, dialog, empty, grid, heading, line, loading, muted, page_title,
    paint_line, paint_picture, text_field,
};
use crate::util::format::count;

#[derive(Default)]
pub struct LibraryPage {
    filter: String,
    /// Whose files are shown: everyone's without one.
    source: Source,
    matching: Option<MatchDialog>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Source {
    #[default]
    All,
    Here,
    /// The id of a computer that shares its library.
    Host(String),
}

impl Page for LibraryPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        content(ui, |ui| {
            page_title(ui, "Library");
            let Some(mine) = cx.mine else {
                return loading(ui);
            };
            let files = cx.backend.files();
            let hosts = hosts(&files);
            if cx.settings.library.folders.is_empty() && hosts.is_empty() {
                return no_folder(ui, cx);
            }
            line(ui, |ui| {
                text_field(ui, &mut self.filter, "Filter by title", 280.0);
                ui.add_space(8.0);
                if button(ui, Look::Word, Some(Icon::FolderSync), "Refresh").clicked() {
                    cx.backend.scan(false);
                }
                let again = button(
                    ui,
                    Look::Word,
                    Some(Icon::RefreshCw),
                    "Match everything again",
                );
                if again
                    .on_hover_text("What you matched by hand stays")
                    .clicked()
                {
                    cx.backend.scan(true);
                }
                if button(ui, Look::Word, Some(Icon::BrushCleaning), "Clean up").clicked() {
                    cx.open(Route::Cleanup);
                }
            });
            ui.add_space(16.0);
            self.choose_source(ui, hosts);
            self.unmatched(ui, cx);

            let mut cards = matching(&mine.library, &self.filter);
            if self.source != Source::All {
                let is_from = |file: &LocalFile| match (&self.source, &file.host) {
                    (Source::Host(id), Some(host)) => *id == host.id,
                    (Source::Here, None) => true,
                    _ => false,
                };
                cards.retain(|card| files.files(card.media.id).iter().any(is_from));
            }
            if cards.is_empty() && cx.backend.scan_progress().is_none() {
                empty(
                    ui,
                    Icon::HardDrive,
                    "No anime here",
                    "Add video files to your folders, then refresh.",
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
        if let Some(dialog) = &mut self.matching
            && dialog.show(ui, cx)
        {
            self.matching = None;
        }
    }
}

fn no_folder(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let text = "Choose the folder your anime is in, and it's found and matched by itself.";
    empty(ui, Icon::FolderPlus, "No library folder yet", text);
    ui.vertical_centered(|ui| {
        if button(ui, Look::Filled, None, "Choose a folder").clicked() {
            cx.open(Route::Settings);
        }
    });
}

/// Those who share the library's files that aren't here.
fn hosts(files: &Index) -> Vec<Arc<Host>> {
    let mut hosts: Vec<_> = files.all().filter_map(|f| f.host.clone()).collect();
    hosts.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    hosts.dedup();
    hosts
}

impl LibraryPage {
    fn choose_source(&mut self, ui: &mut egui::Ui, hosts: Vec<Arc<Host>>) {
        if hosts.is_empty() {
            self.source = Source::All;
            return;
        }
        let mut options = vec![
            (Source::All, "Every library"),
            (Source::Here, "This computer"),
        ];
        let shared = hosts.iter();
        options.extend(shared.map(|h| (Source::Host(h.id.clone()), h.name.as_str())));
        if !options.iter().any(|(source, _)| *source == self.source) {
            self.source = Source::All;
        }
        choices(ui, &mut self.source, &options);
        ui.add_space(12.0);
    }

    /// The folders with files that aren't matched to an anime.
    fn unmatched(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        let files = cx.backend.files();
        if files.unmatched.is_empty() {
            return;
        }
        let mut folders: BTreeMap<PathBuf, Vec<PathBuf>> = BTreeMap::new();
        for file in &files.unmatched {
            folders
                .entry(file.dir())
                .or_default()
                .push(file.path.clone());
        }
        heading(ui, "Not recognised", Some(files.unmatched.len()));
        for (folder, paths) in folders {
            line(ui, |ui| {
                let name = folder.file_name().unwrap_or(folder.as_os_str());
                ui.label(RichText::new(name.to_string_lossy()).font(theme::medium(14.0)))
                    .on_hover_text(folder.to_string_lossy());
                muted(ui, count(paths.len(), "file"));
                if button(ui, Look::Word, Some(Icon::Link2), "Match").clicked() {
                    self.matching = Some(MatchDialog::new(&files.unmatched, paths.clone()));
                }
                if button(ui, Look::Word, Some(Icon::EyeOff), "Ignore").clicked() {
                    cx.backend.ignore_files(paths);
                }
            });
        }
        ui.add_space(26.0);
    }
}

/// Choosing the anime some files are of.
struct MatchDialog {
    paths: Vec<PathBuf>,
    text: String,
    searched: Option<String>,
    search: Fetch<MediaPage>,
}

impl MatchDialog {
    fn new(files: &[LocalFile], paths: Vec<PathBuf>) -> Self {
        let first = files.iter().find(|f| paths.contains(&f.path));
        Self {
            paths,
            text: first.map_or(String::new(), |f| f.parsed.title.clone()),
            searched: None,
            search: Fetch::default(),
        }
    }

    /// Says whether it's done.
    fn show(&mut self, ui: &egui::Ui, cx: &mut Cx<'_>) -> bool {
        self.search.poll();
        let mut chosen = None;
        let title = format!("Match {}", count(self.paths.len(), "file"));
        let shown = dialog(ui.ctx(), "match", &title, 460.0, |ui| {
            let field = text_field(ui, &mut self.text, "Search anime", f32::INFINITY);
            if self.searched.is_none() {
                field.request_focus();
            }
            // The title in the file names is searched for right away.
            if field.lost_focus() || self.searched.is_none() {
                self.search_if_new(cx);
            }
            ui.add_space(8.0);
            ScrollArea::vertical().max_height(380.0).show(ui, |ui| {
                ui.set_min_height(380.0);
                if let Some(error) = self.search.error() {
                    muted(ui, error.to_string());
                }
                if self.search.is_loading() {
                    return loading(ui);
                }
                let found = self.search.get().map_or(&[][..], |page| &page.media);
                if found.is_empty() && self.search.get().is_some() {
                    muted(ui, "Nothing found. Try another of its names.");
                }
                for media in found {
                    if result(ui, cx, media) {
                        chosen = Some(media.id);
                    }
                }
            });
        });
        if let Some(id) = chosen {
            cx.backend.match_files(std::mem::take(&mut self.paths), id);
        }
        chosen.is_some() || shown.should_close()
    }

    fn search_if_new(&mut self, cx: &Cx<'_>) {
        let text = self.text.trim().to_owned();
        if self.searched.as_ref() == Some(&text) {
            return;
        }
        self.searched = Some(text.clone());
        if text.is_empty() {
            return;
        }
        let params = SearchParams {
            search: Some(text),
            sort: vec!["SEARCH_MATCH".into()],
            page: 1,
            per_page: 12,
            ..SearchParams::default()
        };
        self.search
            .start(cx.backend.run(move |b| b.anilist.search(&params)));
    }
}

/// One of the anime found. Says whether it was chosen.
fn result(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) -> bool {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 62.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.painter()
        .rect_filled(rect, theme::RADIUS, theme.ink(0.08 * hover));
    let cover = rect.shrink(5.0).with_max_x(rect.left() + 5.0 + 52.0 / 1.5);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
    let at = pos2(cover.right() + 12.0, rect.top() + 12.0);
    let width = rect.right() - at.x - 8.0;
    let title = cx.title(media);
    paint_line(
        ui.painter(),
        at,
        title,
        theme::medium(14.0),
        theme.text,
        width,
    );
    let mut detail = format_name(&media.format);
    if let Some(year) = media.year() {
        detail += &format!(" · {year}");
    }
    if let Some(episodes) = media.episodes {
        detail += &format!(" · {}", count(episodes.max(0) as usize, "episode"));
    }
    let at = at + vec2(0.0, 20.0);
    paint_line(
        ui.painter(),
        at,
        &detail,
        theme::sans(12.5),
        theme.muted,
        width,
    );
    response
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}
