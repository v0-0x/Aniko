//! The order to watch an anime's franchise in, which can be changed.

use std::sync::Arc;

use egui::{Rect, pos2, vec2};
use lucide_icons::Icon;

use crate::anilist::{MediaId, MediaKind, Status};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::Fetch;
use crate::ui::cards::format_name;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, choices, dialog, empty, icon_button, line, list_row, loading, muted,
    name_and_facts, paint_picture, rows, text_field,
};
use crate::util::format::count;
use crate::util::process::open_folder;
use crate::watch_order::{self, Edit, Entry, Part, WatchOrder};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum View {
    #[default]
    Story,
    Release,
    Movies,
}

#[derive(Default)]
pub struct OrderTab {
    is_started: bool,
    found: Fetch<WatchOrder>,
    view: View,
    /// The story's order while it's being changed.
    edit: Option<Edit>,
    /// What's wrong with it, while that's being told.
    report: Option<String>,
    shows_extras: bool,
}

/// What's done to a row while the order is changed.
#[derive(Clone, Copy)]
enum Change {
    Swap(usize, usize),
    Hide(MediaId),
}

impl OrderTab {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, id: MediaId) {
        if !self.is_started {
            self.is_started = true;
            self.find(cx, id, false);
        }
        self.found.poll();
        let Some(order) = self.found.get().cloned() else {
            return match self.found.error() {
                Some(e) => {
                    let title = "Couldn't find the watch order";
                    empty(ui, Icon::CloudOff, title, &e.to_string());
                    ui.vertical_centered(|ui| {
                        if button(ui, Look::Word, Some(Icon::RefreshCw), "Try again").clicked() {
                            self.find(cx, id, true);
                        }
                    });
                }
                None => loading(ui),
            };
        };
        if order.story.len() < 2 && order.extras.is_empty() {
            let text = "AniList links no other anime to this one.";
            return empty(ui, Icon::ListOrdered, "It stands alone", text);
        }
        if let Some(edit) = self.edit.take() {
            self.editor(ui, cx, id, &order, edit);
            return;
        }
        self.controls(ui, cx, id, &order);
        entries(ui, cx, id, &order, self.view);
        if order.is_partial {
            muted(ui, "Only part of this franchise is shown.");
        }
        self.extras(ui, cx, id, &order);
    }

    fn find(&mut self, cx: &Cx<'_>, id: MediaId, refresh: bool) {
        let find = move |b: &Arc<Backend>| watch_order::find(b, id, refresh);
        self.found.start(cx.backend.run(find));
    }

    fn controls(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, id: MediaId, order: &WatchOrder) {
        line(ui, |ui| {
            let mut views = vec![(View::Story, "Story"), (View::Release, "Release")];
            if movies(order).next().is_some() {
                views.push((View::Movies, "Movies"));
            }
            choices(ui, &mut self.view, &views);
            if self.view == View::Story
                && button(ui, Look::Word, Some(Icon::Pencil), "Change…").clicked()
            {
                let hidden = order.story.iter().filter(|e| e.is_hidden);
                self.edit = Some(Edit {
                    order: order.story.iter().map(|e| e.media.id).collect(),
                    hidden: hidden.map(|e| e.media.id).collect(),
                });
            }
            if self.found.is_loading() {
                ui.spinner();
            } else if icon_button(ui, Icon::RefreshCw, "Ask AniList again").clicked() {
                self.find(cx, id, true);
            }
        });
        ui.add_space(4.0);
    }

    fn extras(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, id: MediaId, order: &WatchOrder) {
        if order.extras.is_empty() {
            return;
        }
        ui.add_space(12.0);
        let verb = if self.shows_extras { "Hide" } else { "Show" };
        let label = format!(
            "{verb} spin-offs and other versions ({})",
            order.extras.len()
        );
        if button(ui, Look::Word, None, &label).clicked() {
            self.shows_extras = !self.shows_extras;
        }
        if self.shows_extras {
            rows(ui, |ui| {
                for entry in &order.extras {
                    row(ui, cx, entry, None, id, |_| {});
                }
            });
        }
    }

    fn editor(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        id: MediaId,
        order: &WatchOrder,
        mut edit: Edit,
    ) {
        muted(ui, "Move anime up or down and hide what you'd skip.");
        ui.add_space(4.0);
        let mut change = None;
        rows(ui, |ui| {
            for (index, media_id) in edit.order.iter().enumerate() {
                let Some(found) = order.story.iter().find(|e| e.media.id == *media_id) else {
                    continue;
                };
                let entry = Entry {
                    is_hidden: edit.hidden.contains(media_id),
                    ..found.clone()
                };
                let is_last = index + 1 == edit.order.len();
                row(ui, cx, &entry, Some(index + 1), id, |ui| {
                    let (symbol, label) = if entry.is_hidden {
                        (Icon::Eye, "Show it")
                    } else {
                        (Icon::EyeOff, "Hide it")
                    };
                    if icon_button(ui, symbol, label).clicked() {
                        change = Some(Change::Hide(*media_id));
                    }
                    let mut step = |is_enabled, symbol, label, with| {
                        let add = |ui: &mut egui::Ui| icon_button(ui, symbol, label).clicked();
                        if ui.add_enabled_ui(is_enabled, add).inner {
                            change = Some(Change::Swap(index, with));
                        }
                    };
                    step(!is_last, Icon::ArrowDown, "Move down", index + 1);
                    let above = index.saturating_sub(1);
                    step(index > 0, Icon::ArrowUp, "Move up", above);
                });
            }
        });
        match change {
            Some(Change::Swap(a, b)) => edit.order.swap(a, b),
            Some(Change::Hide(id)) => match edit.hidden.iter().position(|x| *x == id) {
                Some(at) => _ = edit.hidden.remove(at),
                None => edit.hidden.push(id),
            },
            None => {}
        }
        ui.add_space(10.0);
        let mut done = false;
        let mut save = |edit: Option<&Edit>| match order.save_edit(&cx.backend.db, edit) {
            Ok(()) => done = true,
            Err(e) => cx.backend.notify(NoticeKind::Error, e.0),
        };
        let mut is_canceled = false;
        line(ui, |ui| {
            if button(ui, Look::Filled, Some(Icon::Check), "Save").clicked() {
                save(Some(&edit));
            }
            if order.is_edited
                && button(ui, Look::Word, Some(Icon::Undo2), "Back to Sabiko's order").clicked()
            {
                save(None);
            }
            is_canceled = button(ui, Look::Word, None, "Cancel").clicked();
            if button(ui, Look::Word, Some(Icon::Flag), "Report a wrong order…").clicked() {
                self.report = Some(String::new());
            }
        });
        self.report_dialog(ui, cx, id, &edit);
        if done {
            self.find(cx, id, false);
        } else if !is_canceled {
            self.edit = Some(edit);
        }
    }

    /// Asks what's wrong, and keeps that with both orders in a file.
    fn report_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>, id: MediaId, edit: &Edit) {
        let Some(note) = &mut self.report else {
            return;
        };
        let mut is_done = false;
        let title = "Report a wrong order";
        let shown = dialog(ui.ctx(), "report order", title, 460.0, |ui| {
            muted(
                ui,
                "Saves a file with the order Sabiko found and yours, to attach to a bug report.",
            );
            ui.add_space(6.0);
            let field = text_field(ui, note, "What's wrong with it? (optional)", f32::INFINITY);
            if ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            ui.add_space(12.0);
            line(ui, |ui| {
                if button(ui, Look::Filled, Some(Icon::Check), "Save the file").clicked() {
                    let (edit, note) = (edit.clone(), note.clone());
                    cx.backend.attempt(move |b| {
                        let folder = watch_order::save_report(b, id, &edit, &note)?;
                        b.offer("Report saved", "Open folder", move |b| {
                            b.report(open_folder(&folder));
                        });
                        Ok(())
                    });
                    is_done = true;
                }
                is_done |= button(ui, Look::Word, None, "Cancel").clicked();
            });
        });
        if is_done || shown.should_close() {
            self.report = None;
        }
    }
}

/// Those of the story, then those of spin-offs and other versions.
fn movies(order: &WatchOrder) -> impl Iterator<Item = &Entry> {
    let story = order.story.iter().filter(|e| !e.is_hidden);
    story.chain(&order.extras).filter(|e| e.media.is_movie())
}

fn entries(ui: &mut egui::Ui, cx: &mut Cx<'_>, id: MediaId, order: &WatchOrder, view: View) {
    let all: Vec<&Entry> = match view {
        View::Story => order.story.iter().collect(),
        View::Release => order.release.iter().collect(),
        View::Movies => movies(order).collect(),
    };
    let shown: Vec<&Entry> = all.iter().copied().filter(|e| !e.is_hidden).collect();
    let mut text = match view {
        View::Story if order.is_edited => "Your own order.",
        View::Story => "As the story goes.",
        View::Release => "As they came out.",
        View::Movies => "The movies, as the story goes.",
    }
    .to_owned();
    let hidden = all.len() - shown.len();
    if hidden > 0 {
        text += &format!(" {hidden} hidden.");
    }
    let is_guess = |e: &&Entry| e.is_unsure;
    if view == View::Story && !order.is_edited && shown.iter().any(is_guess) {
        text += " Part of it is a guess: change it if it's wrong.";
    }
    muted(ui, text);
    ui.add_space(4.0);
    rows(ui, |ui| {
        for (index, entry) in shown.iter().enumerate() {
            row(ui, cx, entry, Some(index + 1), id, |_| {});
        }
    });
}

/// An anime of the franchise: what it is, and where the user is with it.
fn row(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    entry: &Entry,
    number: Option<usize>,
    current: MediaId,
    add_buttons: impl FnOnce(&mut egui::Ui),
) {
    let theme = Theme::of(ui.ctx());
    let media = &entry.media;
    let is_current = media.id == current;
    let state = state(cx, media.id, media.length());
    let (response, rect) = list_row(ui, 76.0, 260.0, |ui| {
        ui.push_id(media.id, add_buttons);
        ui.add_space(8.0);
        muted(ui, state);
    });
    let strength = if entry.is_hidden { 0.4 } else { 1.0 };
    let painter = ui.painter();
    if let Some(number) = number {
        let at = pos2(rect.left() + 20.0, rect.center().y);
        painter.text(
            at,
            egui::Align2::RIGHT_CENTER,
            number.to_string(),
            theme::sans(13.0),
            theme.faint,
        );
    }
    let cover = Rect::from_min_size(rect.min + vec2(36.0, 9.0), vec2(40.0, 58.0));
    painter.rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, strength);
    let mut facts = vec![format_name(&media.format)];
    let year = media.year().map_or("TBA".to_owned(), |y| y.to_string());
    facts.push(year);
    let episodes = media.length().filter(|_| !media.is_movie());
    facts.extend(episodes.map(|n| count(n as usize, "episode")));
    let part = match entry.part {
        Part::Story => "",
        Part::SideStory => "Side story",
        Part::Recap => "Recap, skippable",
        Part::SpinOff => "Spin-off",
        Part::Alternative => "Another version",
    };
    facts.push(part.to_owned());
    if entry.is_by_date {
        facts.push("Placed by its release date".to_owned());
    }
    if entry.is_unsure {
        facts.push("Not sure where it goes".to_owned());
    }
    if is_current {
        facts.push("You're here".to_owned());
    }
    facts.retain(|fact| !fact.is_empty());
    let color = if is_current {
        theme.accent
    } else {
        theme.muted
    };
    let text = rect.with_min_x(cover.right() + 16.0);
    let color = color.gamma_multiply(strength);
    name_and_facts(ui, text, cx.title(media), &facts.join(" · "), color);
    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
    if response.clicked() && !is_current {
        cx.open(Route::Anime(media.id));
    }
}

/// Where the user is with an anime.
fn state(cx: &Cx<'_>, id: MediaId, length: Option<i32>) -> String {
    let mut parts = Vec::new();
    if let Some(entry) = cx.backend.anilist.list().find(id) {
        parts.push(match (entry.status, length) {
            (Status::Completed, _) => "Watched".to_owned(),
            (status, Some(length)) if status.is_watching() => {
                format!("Watching · {}/{length}", entry.progress)
            }
            (status, _) => status.label(MediaKind::Anime).to_owned(),
        });
    }
    if !cx.backend.files().files(id).is_empty() {
        parts.push("In your library".to_owned());
    }
    parts.join(" · ")
}
