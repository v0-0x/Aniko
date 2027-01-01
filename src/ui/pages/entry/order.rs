//! The order to watch an anime's franchise in, which can be changed.

use std::sync::Arc;

use egui::{Rect, RichText, Sense, pos2, vec2};
use lucide_icons::Icon;

use crate::anilist::{MediaId, MediaKind, Status};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::Fetch;
use crate::ui::cards::format_name;
use crate::ui::cx::{Cx, Route};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Look, Size, at_end, button, chips, dialog, dialog_buttons, dialog_note, framed_rows,
    icon, muted, note_word, paint_ending, paint_icon, paint_middle, paint_picture, paint_waiting,
    text_field, underlined_link, word_link, words,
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
pub struct Order {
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

/// How far its parts are from each other.
const GAP: f32 = 16.0;

/// How high an anime's row is, with the line below it.
const ROW: f32 = 77.0;

impl Order {
    /// Shows it `above` below what's before it, if there's anything to put in
    /// order.
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, id: MediaId, above: f32) {
        if !self.is_started {
            self.is_started = true;
            self.find(cx, id, false);
        }
        self.found.poll();
        let theme = Theme::of(ui.ctx());
        let Some(order) = self.found.get().cloned() else {
            ui.add_space(above);
            let Some(e) = self.found.error() else {
                let size = vec2(ui.available_width(), 160.0);
                let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                return paint_waiting(ui, rect, 10);
            };
            let text = format!("Couldn't find the watch order: {e}");
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                ui.label(icon(Icon::TriangleAlert, 16.0).color(theme.warning()));
                muted(ui, text);
                let again = Button::new("Try again").look(Look::Quiet);
                if again.size(Size::Small).show(ui).clicked() {
                    self.find(cx, id, true);
                }
            });
            return;
        };
        if order.story.len() < 2 && order.extras.is_empty() {
            return;
        }
        ui.add_space(above);
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            self.head(ui, cx, id, &order);
            ui.add_space(GAP);
            let edit = self.edit.take();
            let is_editing = edit.is_some();
            match edit {
                Some(edit) => self.editor(ui, cx, id, &order, edit),
                None => entries(ui, cx, id, &order, self.view),
            }
            if order.is_partial {
                let text = "Only part of this franchise is shown.";
                ui.add_space(GAP);
                words(ui, text, theme::sans(12.0), theme.faint, 16.0);
            }
            if !is_editing {
                self.extras(ui, cx, id, &order);
            }
        });
    }

    fn find(&mut self, cx: &Cx<'_>, id: MediaId, refresh: bool) {
        let find = move |b: &Arc<Backend>| watch_order::find(b, id, refresh);
        self.found.start(cx.backend.run(find));
    }

    /// What it is, and which one is shown.
    fn head(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, id: MediaId, order: &WatchOrder) {
        let theme = Theme::of(ui.ctx());
        let size = vec2(ui.available_width(), 32.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let center = rect.left_center() + vec2(10.0, 0.0);
        let painter = ui.painter();
        paint_icon(
            painter,
            center,
            Icon::ListOrdered,
            20.0,
            theme.accent_word(),
        );
        let at = center + vec2(20.0, 0.0);
        let (font, all) = (theme::bold(18.0), rect.width());
        let title = paint_middle(painter, at, "Watch order", font, theme.text, all);
        let at = at + vec2(title.width() + 10.0, 0.5);
        let font = theme::medium(12.0);
        paint_middle(painter, at, "Experimental", font, theme.warning(), all);
        if self.edit.is_some() {
            return;
        }
        at_end(ui, rect, |ui| {
            let again = Button::icon(Icon::RefreshCw, "Ask AniList again").size(Size::Small);
            if again.loading(self.found.is_loading()).show(ui).clicked() {
                self.find(cx, id, true);
            }
            if self.view == View::Story {
                let edit = Button::new("Edit").look(Look::Quiet).with(Icon::Pencil);
                if edit.size(Size::Small).show(ui).clicked() {
                    let hidden = order.story.iter().filter(|e| e.is_hidden);
                    self.edit = Some(Edit {
                        order: order.story.iter().map(|e| e.media.id).collect(),
                        hidden: hidden.map(|e| e.media.id).collect(),
                    });
                }
            }
            let mut views = vec![
                (View::Story, "Story", None),
                (View::Release, "Release", None),
            ];
            let movies = movies(order).count();
            if movies > 0 {
                views.push((View::Movies, "Movies", Some(movies)));
            }
            chips(ui, &mut self.view, &views);
        });
    }

    fn extras(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, id: MediaId, order: &WatchOrder) {
        if order.extras.is_empty() {
            return;
        }
        ui.add_space(GAP);
        let verb = if self.shows_extras { "Hide" } else { "Show" };
        let label = format!(
            "{verb} spin-offs and other versions ({})",
            order.extras.len()
        );
        let muted = Theme::of(ui.ctx()).muted;
        if word_link(ui, &label, theme::sans(14.0), muted).clicked() {
            self.shows_extras = !self.shows_extras;
        }
        if self.shows_extras {
            ui.add_space(12.0);
            framed_rows(ui, ROW, order.extras.len(), |ui, index| {
                row(ui, cx, &order.extras[index], None, id, |_| {});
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
        let about = "Move anime up or down and hide what you'd skip. Saved on this device.";
        let theme = Theme::of(ui.ctx());
        words(ui, about, theme::sans(14.0), theme.muted, 20.0);
        ui.add_space(GAP);
        let mut change = None;
        framed_rows(ui, ROW, edit.order.len(), |ui, index| {
            let media_id = edit.order[index];
            let Some(found) = order.story.iter().find(|e| e.media.id == media_id) else {
                return;
            };
            let entry = Entry {
                is_hidden: edit.hidden.contains(&media_id),
                ..found.clone()
            };
            let is_last = index + 1 == edit.order.len();
            row(ui, cx, &entry, Some(index + 1), id, |ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                let small = |ui: &mut egui::Ui, symbol, label| {
                    let button = Button::icon(symbol, label).size(Size::Small);
                    button.show(ui).clicked()
                };
                let (symbol, label) = if entry.is_hidden {
                    (Icon::Eye, "Show it")
                } else {
                    (Icon::EyeOff, "Hide it")
                };
                if small(ui, symbol, label) {
                    change = Some(Change::Hide(media_id));
                }
                let mut step = |is_enabled, symbol, label, with| {
                    let add = |ui: &mut egui::Ui| small(ui, symbol, label);
                    if ui.add_enabled_ui(is_enabled, add).inner {
                        change = Some(Change::Swap(index, with));
                    }
                };
                step(!is_last, Icon::ArrowDown, "Move down", index + 1);
                let above = index.saturating_sub(1);
                step(index > 0, Icon::ArrowUp, "Move up", above);
                ui.add_space(4.0);
            });
        });
        match change {
            Some(Change::Swap(a, b)) => edit.order.swap(a, b),
            Some(Change::Hide(id)) => match edit.hidden.iter().position(|x| *x == id) {
                Some(at) => _ = edit.hidden.remove(at),
                None => edit.hidden.push(id),
            },
            None => {}
        }
        ui.add_space(GAP);
        let mut done = false;
        let mut save = |edit: Option<&Edit>| match order.save_edit(&cx.backend.db, edit) {
            Ok(()) => done = true,
            Err(e) => cx.backend.notify(NoticeKind::Error, e.0),
        };
        let mut is_canceled = false;
        ui.horizontal_wrapped(|ui| {
            let small = |ui: &mut egui::Ui, look, symbol: Option<Icon>, label| {
                let button = Button::new(label).look(look).with(symbol);
                button.size(Size::Small).show(ui).clicked()
            };
            if small(ui, Look::Filled, Some(Icon::Check), "Save") {
                save(Some(&edit));
            }
            is_canceled = small(ui, Look::Quiet, None, "Cancel");
            let back = "Back to Aniko's order";
            if order.is_edited && small(ui, Look::Quiet, Some(Icon::Undo2), back) {
                save(None);
            }
            if small(ui, Look::Quiet, Some(Icon::Flag), "Report wrong order") {
                self.report = Some(String::new());
            }
        });
        ui.add_space(GAP);
        let note = "Report wrong order saves a file to attach to a bug report.";
        words(ui, note, theme::sans(12.0), theme.muted, 16.0);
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
        let title = "Report wrong order";
        let shown = dialog(ui.ctx(), "report order", title, 460.0, |ui| {
            let about = "Saves a file with both orders, to attach to a bug report.";
            dialog_note(ui, about);
            let field = text_field(ui, note, "What's wrong with it? (optional)", f32::INFINITY);
            if ui.memory(|m| m.focused().is_none()) {
                field.request_focus();
            }
            dialog_buttons(ui, |ui| {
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
    let theme = Theme::of(ui.ctx());
    let all: Vec<&Entry> = match view {
        View::Story => order.story.iter().collect(),
        View::Release => order.release.iter().collect(),
        View::Movies => movies(order).collect(),
    };
    let shown: Vec<&Entry> = all.iter().copied().filter(|e| !e.is_hidden).collect();
    let mut text = match view {
        View::Story if order.is_edited => "Your order, saved on this device.".to_owned(),
        View::Story => "Story order.".to_owned(),
        View::Release => "Release order.".to_owned(),
        View::Movies => about_movies(order),
    };
    let hidden = all.len() - shown.len();
    if hidden > 0 {
        text += &format!(" {hidden} hidden.");
    }
    words(ui, text, theme::sans(14.0), theme.muted, 20.0);
    ui.add_space(GAP);
    let is_guess = |e: &&Entry| e.is_unsure;
    if view == View::Story && !order.is_edited && shown.iter().any(is_guess) {
        let size = vec2(ui.available_width(), 20.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let (painter, color) = (ui.painter(), theme.warning());
        let center = rect.left_center() + vec2(8.0, 0.0);
        paint_icon(painter, center, Icon::TriangleAlert, 16.0, color);
        let text = "Part of this order is a guess. Edit it if it's wrong.";
        let (at, font) = (center + vec2(16.0, 0.0), theme::sans(14.0));
        paint_middle(painter, at, text, font, color, rect.width() - 24.0);
        ui.add_space(GAP);
    }
    let of_story = match view {
        View::Movies => shown.iter().filter(|e| is_of_story(e)).count(),
        _ => shown.len(),
    };
    framed_rows(ui, ROW, shown.len(), |ui, index| {
        let number = (index < of_story).then_some(index + 1);
        let entry = shown[index];
        let is_known = order.is_edited || view == View::Release;
        if is_known && (entry.is_unsure || entry.is_by_date) {
            let entry = Entry {
                is_unsure: false,
                is_by_date: false,
                ..entry.clone()
            };
            return row(ui, cx, &entry, number, id, |_| {});
        }
        row(ui, cx, entry, number, id, |_| {});
    });
}

fn is_of_story(entry: &Entry) -> bool {
    !matches!(entry.part, Part::SpinOff | Part::Alternative)
}

/// Which movies these are, and in what order.
fn about_movies(order: &WatchOrder) -> String {
    let of_story = movies(order).filter(|e| is_of_story(e)).count();
    let others = movies(order).count() - of_story;
    let which = match of_story {
        1 => "The movie".to_owned(),
        n => format!("The {n} movies"),
    };
    let whose = if order.is_edited { "your" } else { "story" };
    let rest = match others {
        0 => String::new(),
        1 => ", then one from spin-offs and other versions".to_owned(),
        n => format!(", then {n} from spin-offs and other versions"),
    };
    format!("{which} of the story, in {whose} order{rest}.")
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
    let strength = if entry.is_hidden { 0.45 } else { 1.0 };
    let rect = ui.max_rect();
    let state = state(cx, media.id, media.length());
    let end = at_end(ui, rect.shrink2(vec2(12.0, 0.0)), |ui| {
        ui.push_id(media.id, add_buttons);
        if !state.is_empty() {
            let state = RichText::new(state).size(12.0).color(theme.muted);
            ui.label(state);
        }
    });
    let painter = ui.painter();
    if is_current {
        let mark = rect.with_max_x(rect.left() + 2.0);
        painter.rect_filled(mark, 0.0, theme.text);
    }
    let middle = rect.center().y - 0.5;
    let mut left = rect.left() + 12.0;
    if let Some(number) = number {
        let at = pos2(left + 24.0, middle);
        let number = number.to_string();
        let color = theme.faint.gamma_multiply(strength);
        paint_ending(painter, at, &number, theme::sans(14.0), color);
        left += 36.0;
    }
    let cover = Rect::from_min_size(pos2(left, middle - 28.0), vec2(40.0, 56.0));
    painter.rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, strength);
    let at = pos2(cover.right() + 12.0, middle - 9.0);
    let width = end - 12.0 - at.x;
    let color = theme.text.gamma_multiply(strength);
    let font = theme::medium(14.0);
    let title = paint_middle(ui.painter(), at, cx.title(media), font, color, width);
    if underlined_link(ui, "title", title, color) && !is_current {
        cx.open(Route::Anime(media.id));
    }
    let builder = egui::UiBuilder::new()
        .max_rect(Rect::from_min_size(at + vec2(0.0, 11.0), vec2(width, 16.0)))
        .layout(egui::Layout::left_to_right(egui::Align::Center));
    let mut line = ui.new_child(builder);
    line.set_opacity(strength);
    about(&mut line, entry, is_current);
}

/// What an anime is, and what there is to say about its place.
fn about(ui: &mut egui::Ui, entry: &Entry, is_current: bool) {
    let theme = Theme::of(ui.ctx());
    let media = &entry.media;
    let mut facts = vec![format_name(&media.format)];
    let year = media.year().map_or("TBA".to_owned(), |y| y.to_string());
    facts.push(year);
    let episodes = media.length().filter(|_| !media.is_movie());
    facts.extend(episodes.map(|n| count(n as usize, "episode")));
    facts.retain(|fact| !fact.is_empty());
    let facts = RichText::new(facts.join(" · "));
    ui.label(facts.size(12.0).color(theme.muted));
    if is_current {
        note_word(ui, "You're here", theme.accent_word());
    }
    if !entry.part.name().is_empty() {
        note_word(ui, entry.part.name(), theme.muted);
    }
    let mut mark = |symbol, text: &str, color| {
        ui.spacing_mut().item_spacing.x = 4.0;
        ui.label(icon(symbol, 14.0).color(color));
        ui.label(RichText::new(text).size(12.0).color(color));
        ui.add_space(4.0);
    };
    if entry.is_unsure {
        mark(Icon::TriangleAlert, "order unsure", theme.warning());
    }
    if entry.is_by_date {
        mark(Icon::CalendarClock, "by release date", theme.faint);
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
