//! A manga's page: what it is, and its chapters.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{ComboBox, CursorIcon, Popup, Rect, Sense, vec2};
use lucide_icons::Icon;

use super::manga_reader::chapter_name;
use super::media_head::{Head, over_art};
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::{Fetch, Task};
use crate::manga::{self, Found, Job, LOCAL, Match, Place, Position, Start, State, Volume};
use crate::providers::{Chapter, FoundManga};
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::plugins;
use crate::ui::theme::{BAD, RADIUS, Theme};
use crate::ui::widgets::{
    Look, button, choices, dialog, empty, heading, icon_button, line, list_row, loading, menu_item,
    muted, name_and_facts, paint_filling, rows, text_field,
};
use crate::util::format::{count, file_size};

pub struct MangaEntryPage {
    id: MediaId,
    is_started: bool,
    media: Fetch<Arc<Media>>,
    head: Head,
    /// Where its chapters are from, and what's there.
    provider: Option<String>,
    found: Fetch<Found>,
    /// The chapters in the folder, and the revision they're from.
    here: Fetch<Vec<Volume>>,
    revision: u64,
    position: Option<Position>,
    dialog: Option<Dialog>,
    saving: Option<Task<bool>>,
}

enum Dialog {
    Download(Which, String, String),
    Match(Matching),
    Delete(Chapter, PathBuf),
}

/// Which chapters to download.
#[derive(Clone, Copy, PartialEq)]
enum Which {
    Unread,
    All,
    Range,
}

struct Matching {
    text: String,
    found: Fetch<Vec<FoundManga>>,
}

impl MangaEntryPage {
    pub fn new(id: MediaId) -> Self {
        Self {
            id,
            is_started: false,
            media: Fetch::default(),
            head: Head::default(),
            provider: None,
            found: Fetch::default(),
            here: Fetch::default(),
            revision: 0,
            position: None,
            dialog: None,
            saving: None,
        }
    }

    fn start(&mut self, cx: &Cx<'_>, refresh: bool) {
        let (backend, id) = (cx.backend, self.id);
        let known = backend.anilist.known_details(id);
        if let Some(known) = known.or_else(|| backend.anilist.known_media(id)) {
            self.media.set(known);
        }
        self.media
            .start(backend.run(move |b| b.anilist.details(id, refresh)));
        self.provider = manga::provider_for(backend, id);
        self.find_chapters(cx, refresh);
    }

    fn find_chapters(&mut self, cx: &Cx<'_>, refresh: bool) {
        let (Some(provider), id) = (self.provider.clone(), self.id) else {
            return;
        };
        let find = move |b: &Arc<Backend>| manga::chapters(b, &provider, &*b.media(id)?, refresh);
        self.found.start(cx.backend.run(find));
    }

    fn update(&mut self, cx: &Cx<'_>) {
        if !self.is_started {
            self.is_started = true;
            self.start(cx, false);
        }
        self.media.poll();
        self.found.poll();
        self.here.poll();
        if self.saving.as_ref().and_then(Task::take).is_some() {
            self.saving = None;
            self.find_chapters(cx, false);
        }
        let revision = cx.backend.revision();
        if self.revision != revision {
            self.revision = revision;
            let id = self.id;
            self.position = manga::position(&cx.backend.db, id);
            let list = move |b: &Arc<Backend>| Ok(manga::volumes(b, id));
            self.here.start(cx.backend.run(list));
        }
    }
}

/// What the page is made from.
struct View<'a> {
    provider: &'a str,
    chapters: &'a [Chapter],
    here: &'a [Volume],
    jobs: Vec<Job>,
    progress: i32,
}

impl View<'_> {
    fn is_read(&self, chapter: &Chapter) -> bool {
        manga::number(&chapter.chapter).is_some_and(|n| n <= f64::from(self.progress))
    }

    fn file(&self, chapter: &Chapter) -> Option<&Volume> {
        self.here.iter().find(|v| v.is(chapter, self.provider))
    }

    /// The chapters that aren't here yet, of those asked for.
    fn missing(&self, which: Which, from: &str, to: &str) -> Vec<Chapter> {
        let (from, to) = (manga::number(from), manga::number(to));
        let is_asked_for = |chapter: &Chapter| {
            let number = manga::number(&chapter.chapter);
            match which {
                Which::Unread => number.is_some_and(|n| n > f64::from(self.progress)),
                Which::All => true,
                Which::Range => number.is_some_and(|n| {
                    from.is_none_or(|from| n >= from) && to.is_none_or(|to| n <= to)
                }),
            }
        };
        let missing = |c: &&Chapter| is_asked_for(c) && self.file(c).is_none();
        self.chapters.iter().filter(missing).cloned().collect()
    }
}

/// What's asked for on the page.
enum Act {
    Read(Start),
    Download(Vec<Chapter>),
    Cancel(Job),
    Delete(Chapter, PathBuf),
    /// Ask the provider again.
    Refresh,
}

impl Page for MangaEntryPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        let Some(media) = self.media.get().cloned() else {
            ui.add_space(200.0);
            return match self.media.error() {
                Some(e) => {
                    let title = "Couldn't load this manga";
                    empty(ui, Icon::CloudOff, title, &e.to_string());
                }
                None => loading(ui),
            };
        };
        let entry = cx.backend.anilist.entry(self.id);
        let provider = self.provider.clone().unwrap_or_default();
        let found = self.found.get().cloned().unwrap_or_default();
        let here = self.here.get().cloned().unwrap_or_default();
        let jobs = cx.backend.manga_downloads.jobs();
        let mut view = View {
            provider: &provider,
            chapters: &found.chapters,
            here: &here,
            jobs: jobs.into_iter().filter(|j| j.media_id == self.id).collect(),
            progress: entry.as_ref().map_or(0, |e| e.progress),
        };
        // Offline, or without a provider: what's downloaded.
        let local = manga::local_chapters(&here);
        let is_local = view.chapters.is_empty() && !self.found.is_loading();
        if is_local {
            (view.provider, view.chapters) = (LOCAL, &local);
        }

        let mut act = None;
        over_art(ui, cx, &media, |ui, cx| {
            let position = self.position.as_ref();
            let next = manga::go_on_at(view.chapters, view.provider, position, view.progress);
            let read = |ui: &mut egui::Ui, _: &mut Cx<'_>| {
                if let Some(at) = next
                    && read_button(ui, &view, at)
                {
                    act = Some(Act::Read(Start::GoOn));
                }
            };
            let more = |ui: &mut egui::Ui| menu_item(ui, Icon::RefreshCw, "Refresh details");
            let refresh = self.head.show(ui, cx, &media, entry.as_ref(), read, more);
            if refresh {
                self.start(cx, true);
            }
            ui.add_space(24.0);
            self.tools(ui, cx, &found, &here, is_local);
            waiting(ui, &view, &mut act);
            self.chapters(ui, cx, &view, is_local, &mut act);
            plugins::slot(ui, cx, "manga-entry-screen-bottom");
        });
        self.show_dialog(ui.ctx(), cx, &media, &view, &mut act);
        match act {
            Some(Act::Read(start)) => cx.open(Route::MangaReader(self.id, start)),
            Some(Act::Download(chapters)) => {
                manga::download(cx.backend, self.id, view.provider, chapters);
            }
            Some(Act::Cancel(job)) => cx.backend.manga_downloads.remove(&job),
            Some(Act::Delete(chapter, path)) => {
                self.dialog = Some(Dialog::Delete(chapter, path));
            }
            Some(Act::Refresh) => self.find_chapters(cx, true),
            None => {}
        }
    }
}

fn read_button(ui: &mut egui::Ui, view: &View<'_>, at: Place) -> bool {
    let chapter = &view.chapters[at.chapter];
    let is_started = view.progress > 0 || at != Place::default();
    let verb = if is_started { "Continue" } else { "Start" };
    let mut label = match chapter.chapter.as_str() {
        "" => format!("{verb} · {}", chapter_name(chapter)),
        number => format!("{verb} · Ch {number}"),
    };
    if at.page > 0 {
        label += &format!(" · p. {}", at.page + 1);
    }
    let is_clicked = button(ui, Look::OnArt, Some(Icon::BookOpen), &label).clicked();
    ui.add_space(4.0);
    is_clicked
}

impl MangaEntryPage {
    /// The provider, downloading, and what there is.
    fn tools(
        &mut self,
        ui: &mut egui::Ui,
        cx: &Cx<'_>,
        found: &Found,
        here: &[Volume],
        is_local: bool,
    ) {
        let providers = cx.backend.extensions.manga_providers();
        line(ui, |ui| {
            let mut provider = self.provider.clone().unwrap_or_default();
            if !providers.is_empty() {
                let name = providers.iter().find(|p| p.id() == provider);
                ComboBox::from_id_salt("provider")
                    .selected_text(name.map_or("", |p| p.name()))
                    .width(200.0)
                    .show_ui(ui, |ui| {
                        for p in &providers {
                            ui.selectable_value(&mut provider, p.id().to_owned(), p.name());
                        }
                    });
            }
            if self.provider.as_ref().is_some_and(|p| *p != provider) {
                let saved = manga::choose_provider(&cx.backend.db, self.id, &provider);
                if let Err(e) = saved {
                    cx.backend.notify(NoticeKind::Error, e.0);
                }
                self.provider = Some(provider);
                self.found = Fetch::default();
                self.find_chapters(cx, false);
            }
            if !is_local && !found.chapters.is_empty() {
                let symbol = Some(Icon::Download);
                if button(ui, Look::Word, symbol, "Download").clicked() {
                    let which = Which::Unread;
                    self.dialog = Some(Dialog::Download(which, String::new(), String::new()));
                }
            }
            if !providers.is_empty() {
                let more = icon_button(ui, Icon::Ellipsis, "More");
                Popup::menu(&more).show(|ui| {
                    if menu_item(ui, Icon::RefreshCw, "Refresh chapters") {
                        self.find_chapters(cx, true);
                    }
                    if menu_item(ui, Icon::WandSparkles, "Change match") {
                        let text = self.media.get().map(|m| cx.title(m).to_owned());
                        self.dialog = Some(Dialog::Match(Matching {
                            text: text.unwrap_or_default(),
                            found: Fetch::default(),
                        }));
                    }
                });
            }
            let mut facts = Vec::new();
            let on_others = here.iter().filter(|file| file.host.is_some()).count();
            for (n, what) in [
                (here.len() - on_others, "downloaded"),
                (on_others, "on other computers"),
            ] {
                if n > 0 {
                    facts.push(format!("{n} {what}"));
                }
            }
            facts.extend(found.matched.iter().map(|m| format!("Matched {}", m.title)));
            muted(ui, facts.join(" · "));
            if self.found.is_loading() && self.found.get().is_some() {
                ui.spinner();
            }
        });
        ui.add_space(10.0);
    }

    fn chapters(
        &self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        view: &View<'_>,
        is_local: bool,
        act: &mut Option<Act>,
    ) {
        if view.chapters.is_empty() {
            if self.found.is_loading() || self.here.get().is_none() {
                return loading(ui);
            }
            if self.provider.is_none() {
                let text = "Chapters come from extensions.";
                empty(ui, Icon::Puzzle, "No manga provider installed", text);
                ui.vertical_centered(|ui| {
                    if button(ui, Look::Filled, Some(Icon::Puzzle), "Marketplace").clicked() {
                        cx.open(Route::Extensions);
                    }
                });
                return;
            }
            let (title, text) = match self.found.error() {
                Some(e) => ("Couldn't load chapters", e.to_string()),
                None => {
                    let text = "This provider doesn't have it, or has it by another name.";
                    ("No chapters found", text.to_owned())
                }
            };
            empty(ui, Icon::BookX, title, &text);
            ui.vertical_centered(|ui| {
                if button(ui, Look::Word, Some(Icon::RotateCw), "Try again").clicked() {
                    *act = Some(Act::Refresh);
                }
            });
            return;
        }
        let title = if is_local {
            "Downloaded chapters"
        } else {
            "Chapters"
        };
        heading(ui, title, Some(view.chapters.len()));
        // Only what's on the screen: some manga have a thousand.
        const HEIGHT: f32 = 62.0;
        let top = ui.cursor().top();
        let screen = ui.clip_rect();
        let row_at = |y: f32| ((y - top) / HEIGHT).max(0.0) as usize;
        let total = view.chapters.len();
        let first = row_at(screen.top()).min(total);
        let last = (row_at(screen.bottom()) + 1).min(total);
        rows(ui, |ui| {
            ui.add_space(first as f32 * HEIGHT);
            for index in first..last {
                let chapter = &view.chapters[total - 1 - index];
                ui.push_id(&chapter.id, |ui| {
                    chapter_row(ui, view, chapter, HEIGHT, act)
                });
            }
            ui.add_space((total - last) as f32 * HEIGHT);
        });
    }
}

/// Those that are being downloaded, and those that failed.
fn waiting(ui: &mut egui::Ui, view: &View<'_>, act: &mut Option<Act>) {
    if view.jobs.is_empty() {
        return;
    }
    heading(ui, "Downloading", Some(view.jobs.len()));
    let theme = Theme::of(ui.ctx());
    rows(ui, |ui| {
        for (index, job) in view.jobs.iter().take(6).enumerate() {
            ui.push_id(("job", index), |ui| {
                let (_, rect) = list_row(ui, 56.0, 90.0, |ui| {
                    if icon_button(ui, Icon::X, "Cancel").clicked() {
                        *act = Some(Act::Cancel(job.clone()));
                    }
                    let has_failed = !job.is_active();
                    if has_failed && icon_button(ui, Icon::RotateCw, "Try again").clicked() {
                        *act = Some(Act::Download(vec![job.chapter.clone()]));
                    }
                });
                let (text, color) = match &job.state {
                    State::Failed(why) => (format!("Didn't download: {why}"), BAD),
                    state => (progress_text(state), theme.muted),
                };
                name_and_facts(ui, rect, &chapter_name(&job.chapter), &text, color);
            });
        }
    });
    if view.jobs.len() > 6 {
        muted(ui, format!("and {} more", view.jobs.len() - 6));
    }
    ui.add_space(20.0);
}

fn progress_text(state: &State) -> String {
    match state {
        State::Waiting => "Waiting".to_owned(),
        State::Loading { of: 0, .. } => "Starting".to_owned(),
        State::Loading { page, of } => format!("{page} of {of} pages"),
        State::Failed(why) => why.clone(),
    }
}

fn chapter_row(
    ui: &mut egui::Ui,
    view: &View<'_>,
    chapter: &Chapter,
    height: f32,
    act: &mut Option<Act>,
) {
    let theme = Theme::of(ui.ctx());
    let file = view.file(chapter);
    let is_here = |job: &&Job| job.is(job.media_id, view.provider, chapter);
    let job = view.jobs.iter().find(is_here);
    let is_read = view.is_read(chapter);
    if is_read {
        ui.set_opacity(0.55);
    }
    let read = || {
        Act::Read(Start::Chapter {
            provider: view.provider.to_owned(),
            id: chapter.id.clone(),
        })
    };
    let (row, rect) = list_row(ui, height, 150.0, |ui| match (file, job) {
        (
            Some(Volume {
                host: Some(host),
                pages,
                ..
            }),
            _,
        ) => {
            muted(ui, format!("On {}", host.name)).on_hover_text(count(*pages, "page"));
        }
        (Some(file), _) => {
            if icon_button(ui, Icon::Trash2, "Delete the file").clicked() {
                *act = Some(Act::Delete(chapter.clone(), file.path.clone()));
            }
            ui.add_space(6.0);
            muted(ui, "Downloaded").on_hover_text(count(file.pages, "page"));
        }
        (None, Some(job)) if job.is_active() => {
            muted(ui, progress_text(&job.state));
        }
        _ => {
            if icon_button(ui, Icon::Download, "Download").clicked() {
                *act = Some(Act::Download(vec![chapter.clone()]));
            }
        }
    });
    let mut facts = Vec::new();
    if !chapter.title.trim().is_empty() && !chapter.chapter.is_empty() {
        facts.push(format!("Ch {}", chapter.chapter));
    }
    facts.push(chapter.scanlator.clone());
    facts.push(chapter.language.to_uppercase());
    facts.push(chapter.updated_at.clone());
    if let Some(file) = file {
        facts.push(count(file.pages, "page"));
        facts.push(file_size(file.size as i64));
    }
    if is_read {
        facts.push("Read".to_owned());
    }
    facts.retain(|fact| !fact.is_empty());
    let facts = facts.join(" · ");
    name_and_facts(ui, rect, &chapter_name(chapter), &facts, theme.muted);
    Popup::context_menu(&row).show(|ui| {
        if menu_item(ui, Icon::BookOpen, "Read") {
            *act = Some(read());
        }
        match file {
            Some(file) if file.host.is_some() => {}
            Some(file) => {
                if menu_item(ui, Icon::Trash2, "Delete the file…") {
                    *act = Some(Act::Delete(chapter.clone(), file.path.clone()));
                }
            }
            None => {
                if menu_item(ui, Icon::Download, "Download") {
                    *act = Some(Act::Download(vec![chapter.clone()]));
                }
            }
        }
    });
    let row = row.on_hover_cursor(egui::CursorIcon::PointingHand);
    if row.clicked() {
        *act = Some(read());
    }
}

// --- dialogs ----------------------------------------------------------------------------

impl MangaEntryPage {
    fn show_dialog(
        &mut self,
        ui: &egui::Context,
        cx: &mut Cx<'_>,
        media: &Media,
        view: &View<'_>,
        act: &mut Option<Act>,
    ) {
        let Some(mut open) = self.dialog.take() else {
            return;
        };
        let mut is_done = false;
        let response = match &mut open {
            Dialog::Download(which, from, to) => {
                dialog(ui, "download chapters", "Download chapters", 480.0, |ui| {
                    muted(
                        ui,
                        "Kept as .cbz files, and read here without the provider.",
                    );
                    ui.add_space(8.0);
                    let options = [
                        (Which::Unread, "Unread"),
                        (Which::All, "All"),
                        (Which::Range, "From… to…"),
                    ];
                    choices(ui, which, &options);
                    if *which == Which::Range {
                        line(ui, |ui| {
                            text_field(ui, from, "First", 90.0);
                            muted(ui, "to");
                            text_field(ui, to, "Last", 90.0);
                        });
                    }
                    ui.add_space(12.0);
                    let chapters = view.missing(*which, from, to);
                    let label = format!("Download {}", count(chapters.len(), "chapter"));
                    let add = |ui: &mut egui::Ui| {
                        button(ui, Look::Filled, Some(Icon::Download), &label).clicked()
                    };
                    if ui.add_enabled_ui(!chapters.is_empty(), add).inner {
                        *act = Some(Act::Download(chapters));
                        is_done = true;
                    }
                })
            }
            Dialog::Match(matching) => {
                matching.found.poll();
                let mut chosen = None;
                let response = dialog(ui, "match manga", "Pick the right manga", 520.0, |ui| {
                    chosen = pick_match(ui, cx, matching, self.provider.as_deref());
                });
                if let (Some(chosen), Some(provider)) = (chosen, self.provider.clone()) {
                    let id = media.id;
                    let save = move |b: &Arc<Backend>| {
                        manga::save_match(&b.db, &provider, id, &chosen)?;
                        b.db.forget_cached(&manga::chapters_key(&provider, id))
                    };
                    self.found = Fetch::default();
                    self.saving = Some(cx.backend.attempt(save));
                    is_done = true;
                }
                response
            }
            Dialog::Delete(chapter, path) => {
                let title = format!("Delete {}?", chapter_name(chapter));
                dialog(ui, "delete chapter", &title, 420.0, |ui| {
                    muted(ui, "Only its file here is deleted.");
                    ui.add_space(10.0);
                    line(ui, |ui| {
                        if button(ui, Look::Filled, Some(Icon::Trash2), "Delete").clicked() {
                            let (id, path) = (media.id, path.clone());
                            cx.backend.attempt(move |b| {
                                let deleted = manga::library(&b.settings().manga).delete(id, &path);
                                b.changed();
                                deleted
                            });
                            is_done = true;
                        }
                        is_done |= button(ui, Look::Word, None, "Keep it").clicked();
                    });
                })
            }
        };
        if !response.should_close() && !is_done {
            self.dialog = Some(open);
        }
    }
}

/// One of a provider's manga. Says whether it was chosen.
fn found_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, manga: &FoundManga) -> bool {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 72.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if response.hovered() {
        ui.painter().rect_filled(rect, RADIUS, theme.ink(0.08));
    }
    let cover = Rect::from_min_size(rect.min + vec2(6.0, 5.0), vec2(43.0, 62.0));
    ui.painter().rect_filled(cover, 4.0, theme.ink(0.06));
    let headers = Some(&manga.image_headers);
    let picture = cx
        .images
        .get_from(ui.ctx(), &manga.image, headers, cover.width());
    if let Some(picture) = picture {
        paint_filling(ui, &picture, cover, 4.0, 1.0);
    }
    let year = (manga.year > 0).then(|| manga.year.to_string());
    let other = manga.synonyms.iter().find(|name| **name != manga.title);
    let facts: Vec<_> = year.iter().chain(other).map(String::as_str).collect();
    let words = rect.with_min_x(cover.right() + 12.0);
    let color = theme.text;
    name_and_facts(ui, words, &manga.title, &facts.join(" · "), color);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// A search of the provider's manga. Gives the one that was chosen.
fn pick_match(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    matching: &mut Matching,
    provider: Option<&str>,
) -> Option<Match> {
    let is_entered = ui.input(|i| i.key_pressed(egui::Key::Enter));
    let mut is_asked = matching.found.is_idle() || is_entered;
    line(ui, |ui| {
        text_field(ui, &mut matching.text, "A title", 360.0);
        is_asked |= button(ui, Look::Word, Some(Icon::Search), "Search").clicked();
    });
    if is_asked && !matching.found.is_loading() {
        let (provider, text) = (provider?.to_owned(), matching.text.clone());
        let search = move |b: &Arc<Backend>| manga::search(b, &provider, &text);
        matching.found.start(cx.backend.run(search));
    }
    ui.add_space(8.0);
    let mut chosen = None;
    let area = egui::ScrollArea::vertical().max_height(360.0);
    area.show(ui, |ui| {
        if matching.found.is_loading() {
            ui.spinner();
        } else if let Some(e) = matching.found.error() {
            muted(ui, e.to_string());
        }
        for manga in matching.found.get().into_iter().flatten() {
            if found_row(ui, cx, manga) {
                chosen = Some(Match {
                    id: manga.id.clone(),
                    title: manga.title.clone(),
                    score: 1.0,
                });
            }
        }
    });
    chosen
}
