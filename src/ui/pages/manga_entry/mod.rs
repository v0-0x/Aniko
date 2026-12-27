//! A manga's page: what it is, and its chapters.

mod chapters;
mod dialogs;

use std::path::PathBuf;
use std::sync::Arc;

use egui::vec2;
use lucide_icons::Icon;

use self::chapters::View;
use self::dialogs::Dialog;
use super::manga_reader::chapter_name;
use super::media_head::{Head, over_art};
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::{Fetch, Task};
use crate::manga::{self, Found, Job, LOCAL, Place, Position, Start, Volume};
use crate::providers::Chapter;
use crate::ui::cx::{Cx, Page, Route};
use crate::ui::plugins;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Look, PAGE_MARGIN, Size, below_empty, button, dropdown_of, empty, failed, group_name,
    line, menu, menu_item, paint_waiting, words,
};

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

/// What's asked for on the page.
pub enum Act {
    Read(Start),
    Download(Chapter),
    Cancel(Job),
    Delete(Chapter, PathBuf),
}

impl Page for MangaEntryPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        let Some(media) = self.media.get().cloned() else {
            return self.no_media(ui, cx);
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
            ui.add_space(16.0);
            if !view.jobs.is_empty() {
                view.waiting(ui, &mut act);
                ui.add_space(16.0);
            }
            if view.chapters.is_empty() {
                self.no_chapters(ui, cx);
            } else if is_local {
                group_name(ui, "Downloaded chapters");
                ui.add_space(20.0);
                view.downloaded(ui, &mut act);
            } else {
                view.chapters(ui, &mut act);
            }
            plugins::slot(ui, cx, "manga-entry-screen-bottom");
        });
        self.show_dialog(ui.ctx(), cx, &media, &view);
        match act {
            Some(Act::Read(start)) => cx.open(Route::MangaReader(self.id, start)),
            Some(Act::Download(chapter)) => {
                manga::download(cx.backend, self.id, view.provider, vec![chapter]);
            }
            Some(Act::Cancel(job)) => cx.backend.manga_downloads.remove(&job),
            Some(Act::Delete(chapter, path)) => {
                self.dialog = Some(Dialog::Delete(chapter, path));
            }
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
    let button = Button::new(&label).look(Look::OnArt).with(Icon::BookOpen);
    button.size(Size::Large).show(ui).clicked()
}

impl MangaEntryPage {
    /// The page while it isn't known what the manga is.
    fn no_media(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        if let Some(e) = self.media.error() {
            ui.add_space(104.0);
            let title = "Couldn't load this manga";
            if failed(ui, title, &e.to_string(), self.media.is_loading()) {
                self.start(cx, true);
            }
            return;
        }
        let area = ui.max_rect().shrink(PAGE_MARGIN);
        let area = area.translate(vec2(0.0, 64.0));
        paint_waiting(ui, area.with_max_y(area.top() + 384.0), 8);
    }

    /// The provider, downloading, and what there is.
    fn tools(
        &mut self,
        ui: &mut egui::Ui,
        cx: &Cx<'_>,
        found: &Found,
        here: &[Volume],
        is_local: bool,
    ) {
        line(ui, |ui| {
            self.providers(ui, cx);
            let has_some = !is_local && !found.chapters.is_empty();
            let download = |ui: &mut egui::Ui| {
                button(ui, Look::Word, Some(Icon::Download), "Download").clicked()
            };
            if ui.add_enabled_ui(has_some, download).inner {
                self.dialog = Some(Dialog::download());
            }
            let more = Button::icon(Icon::Ellipsis, "More").look(Look::Word);
            let more = more.loading(self.found.is_loading()).show(ui);
            menu(&more).show(|ui| {
                ui.add_enabled_ui(self.provider.is_some(), |ui| {
                    if menu_item(ui, Icon::RefreshCw, "Refresh chapters") {
                        self.find_chapters(cx, true);
                    }
                    if menu_item(ui, Icon::WandSparkles, "Change match") {
                        let title = self.media.get().map(|media| &media.title);
                        let name = title.map_or("", |title| match &*title.english {
                            "" => &title.romaji,
                            english => english,
                        });
                        self.dialog = Some(Dialog::matching(name));
                    }
                });
            });
            ui.add_space(4.0);
            let on_others = here.iter().filter(|file| file.host.is_some()).count();
            let counted = [
                (here.len() - on_others, "downloaded"),
                (on_others, "on other computers"),
            ];
            let counted = counted.iter().filter(|(n, _)| *n > 0);
            let mut facts: Vec<_> = counted.map(|(n, what)| format!("{n} {what}")).collect();
            facts.extend(found.matched.iter().map(|m| format!("Matched {}", m.title)));
            let color = Theme::of(ui.ctx()).muted;
            words(ui, facts.join(" · "), theme::sans(14.0), color, 20.0);
        });
    }

    /// Where the chapters are from, to choose from all there are.
    fn providers(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        const WIDTH: f32 = 240.0;
        let providers = cx.backend.extensions.manga_providers();
        let options = providers.iter().map(|p| (p.id().to_owned(), p.name()));
        let options: Vec<_> = options.collect();
        let mut provider = self.provider.clone().unwrap_or_default();
        let choose =
            |ui: &mut egui::Ui| dropdown_of(ui, "provider", WIDTH, &mut provider, &options);
        if ui.add_enabled_ui(!options.is_empty(), choose).inner {
            let saved = manga::choose_provider(&cx.backend.db, self.id, &provider);
            if let Err(e) = saved {
                cx.backend.notify(NoticeKind::Error, e.0);
            }
            self.provider = Some(provider);
            self.found = Fetch::default();
            self.find_chapters(cx, false);
        }
    }

    /// What there is instead of chapters.
    fn no_chapters(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        if self.found.is_loading() || self.here.get().is_none() {
            let size = vec2(ui.available_width(), 256.0);
            let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            return paint_waiting(ui, rect, 8);
        }
        if self.provider.is_none() {
            empty(ui, None, "No manga provider installed", "");
            if below_empty(ui, Button::new("Marketplace").look(Look::Filled)) {
                cx.open(Route::Marketplace);
            }
            return;
        }
        let (title, text) = match self.found.error() {
            Some(e) => ("Couldn't load chapters", e.to_string()),
            None => {
                let text = "This provider doesn't have it, or has it by another name.";
                ("No chapters found", text.to_owned())
            }
        };
        empty(ui, None, title, &text);
        if below_empty(ui, Button::new("Retry")) {
            self.find_chapters(cx, true);
        }
    }
}
