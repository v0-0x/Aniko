//! What's asked on a manga's page: which chapters to download, which of a
//! provider's manga it is, and whether to delete a file.

use std::path::PathBuf;
use std::sync::Arc;

use egui::{Align, CursorIcon, Layout, Rect, Sense, vec2};
use lucide_icons::Icon;

use super::MangaEntryPage;
use super::chapters::View;
use crate::anilist::Media;
use crate::backend::{Backend, NoticeKind};
use crate::jobs::Fetch;
use crate::manga::{self, Match};
use crate::providers::{Chapter, FoundManga};
use crate::ui::cx::Cx;
use crate::ui::pages::manga_reader::chapter_name;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Look, button, dialog, dialog_buttons, dialog_note, dialog_question, dialog_scrolled,
    icon_field, paint_filling, paint_in_line, radio, text_field, words,
};
use crate::util::format::count;

/// How wide what's in them is.
const WIDTH: f32 = 510.0;

pub enum Dialog {
    Download(Which, String, String),
    Match(Matching),
    Delete(Chapter, PathBuf),
}

/// Which chapters to download.
#[derive(Clone, Copy, PartialEq)]
pub enum Which {
    Unread,
    All,
    Range,
}

pub struct Matching {
    text: String,
    found: Fetch<Vec<FoundManga>>,
}

impl Dialog {
    pub fn download() -> Self {
        Self::Download(Which::Unread, String::new(), String::new())
    }

    /// Looks for the manga of this name.
    pub fn matching(name: &str) -> Self {
        Self::Match(Matching {
            text: name.to_owned(),
            found: Fetch::default(),
        })
    }
}

impl View<'_> {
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

impl MangaEntryPage {
    pub fn show_dialog(
        &mut self,
        ui: &egui::Context,
        cx: &mut Cx<'_>,
        media: &Media,
        view: &View<'_>,
    ) {
        let Some(mut open) = self.dialog.take() else {
            return;
        };
        let mut is_done = false;
        let response = match &mut open {
            Dialog::Download(which, from, to) => {
                dialog(ui, "download chapters", "Download chapters", WIDTH, |ui| {
                    is_done = pick_chapters(ui, cx, media, view, (which, from, to));
                })
            }
            Dialog::Match(matching) => {
                matching.found.poll();
                let mut chosen = None;
                let title = "Pick the right manga";
                let response = dialog(ui, "match manga", title, WIDTH, |ui| {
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
                dialog(ui, "delete chapter", &title, 440.0, |ui| {
                    dialog_question(ui, "Only its file here is deleted.");
                    dialog_buttons(ui, |ui| {
                        if button(ui, Look::Filled, None, "Delete").clicked() {
                            let (id, path) = (media.id, path.clone());
                            cx.backend.attempt(move |b| {
                                let deleted = manga::library(&b.settings().manga).delete(id, &path);
                                b.changed();
                                deleted
                            });
                            is_done = true;
                        }
                        is_done |= button(ui, Look::Quiet, None, "Cancel").clicked();
                    });
                })
            }
        };
        if !response.should_close() && !is_done {
            self.dialog = Some(open);
        }
    }
}

/// Which chapters to download, and downloading them. Says whether that's
/// answered.
fn pick_chapters(
    ui: &mut egui::Ui,
    cx: &Cx<'_>,
    media: &Media,
    view: &View<'_>,
    (which, from, to): (&mut Which, &mut String, &mut String),
) -> bool {
    let about = "Chapters are saved as .cbz files and read here without the provider.";
    dialog_note(ui, about);
    let unread = view.chapters.iter().filter(|c| !view.is_read(c)).count();
    let options = [
        (Which::Unread, format!("Unread chapters ({unread})")),
        (
            Which::All,
            format!("All chapters ({})", view.chapters.len()),
        ),
        (Which::Range, "Chapters from… to…".to_owned()),
    ];
    for (option, label) in options {
        if radio(ui, *which == option, &label) {
            *which = option;
        }
    }
    if *which == Which::Range {
        ui.horizontal(|ui| {
            ui.add_space(24.0);
            text_field(ui, from, "From", 96.0);
            let color = Theme::of(ui.ctx()).muted;
            words(ui, "to", theme::sans(16.0), color, 24.0);
            text_field(ui, to, "To", 96.0);
        });
    }
    let chapters = view.missing(*which, from, to);
    let label = format!("Download {}", count(chapters.len(), "chapter"));
    let mut is_done = false;
    dialog_buttons(ui, |ui| {
        let add =
            |ui: &mut egui::Ui| button(ui, Look::Filled, Some(Icon::Download), &label).clicked();
        if ui.add_enabled_ui(!chapters.is_empty(), add).inner {
            let text = match manga::download(cx.backend, media.id, view.provider, chapters) {
                0 => "Those chapters are there already".to_owned(),
                n => format!("Downloading {} to this device", count(n, "chapter")),
            };
            cx.backend.notify(NoticeKind::Success, text);
            is_done = true;
        }
        is_done |= button(ui, Look::Quiet, None, "Cancel").clicked();
    });
    is_done
}

/// One of a provider's manga. Says whether it was chosen.
fn found_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, manga: &FoundManga) -> bool {
    const EDGE: f32 = 8.0;
    const GAP: f32 = 12.0;
    let theme = Theme::of(ui.ctx());
    let has_picture = !manga.image.is_empty();
    let inner = if has_picture { 56.0 } else { 24.0 };
    let size = vec2(ui.available_width(), inner + 2.0 * EDGE);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.painter()
        .rect_filled(rect, 10.0, theme.ink(0.06 * hover));
    let mut at = rect.left_center() + vec2(EDGE, -12.0);
    if has_picture {
        let cover = Rect::from_min_size(rect.min + vec2(EDGE, EDGE), vec2(40.0, 56.0));
        let headers = Some(&manga.image_headers);
        let picture = cx
            .images
            .get_from(ui.ctx(), &manga.image, headers, cover.width());
        if let Some(picture) = picture {
            paint_filling(ui, &picture, cover, 4.0, 1.0);
        }
        at.x = cover.right() + GAP;
    }
    let painter = ui.painter();
    let width = rect.right() - at.x - 60.0;
    let name = &manga.title;
    let name = paint_in_line(
        painter,
        at,
        24.0,
        name,
        theme::medium(16.0),
        theme.text,
        width,
    );
    if manga.year > 0 {
        let at = at + vec2(name.width() + GAP, 2.0);
        let (year, font) = (manga.year.to_string(), theme::sans(14.0));
        paint_in_line(painter, at, 20.0, &year, font, theme.faint, 48.0);
    }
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
    let size = vec2(ui.available_width(), 36.0);
    ui.allocate_ui_with_layout(size, Layout::right_to_left(Align::Center), |ui| {
        let search = Button::new("Search").look(Look::Filled);
        is_asked |= search
            .loading(matching.found.is_loading())
            .show(ui)
            .clicked();
        let width = ui.available_width();
        icon_field(ui, Icon::Search, &mut matching.text, "", width);
    });
    if is_asked && !matching.found.is_loading() {
        let (provider, text) = (provider?.to_owned(), matching.text.clone());
        let search = move |b: &Arc<Backend>| manga::search(b, &provider, &text);
        matching.found.start(cx.backend.run(search));
    }
    ui.add_space(8.0);
    let mut chosen = None;
    dialog_scrolled(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 4.0;
        if let Some(e) = matching.found.error() {
            let color = Theme::of(ui.ctx()).bad();
            words(ui, e.to_string(), theme::sans(14.0), color, 20.0);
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
