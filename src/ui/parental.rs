//! Parental controls: setting them for another device, and lifting those that
//! are on here.

use std::sync::Arc;

use egui::{
    Align, Color32, Context, CursorIcon, Frame, Key, Layout, Rect, Role, Sense, Ui, Vec2,
    WidgetInfo, pos2, vec2,
};
use lucide_icons::Icon;

use super::cx::Cx;
use super::dialogs::Dialog;
use super::media_picker::{MediaPicker, Picked};
use super::theme::{self, Theme};
use super::widgets::{
    Button, Look, Size, dialog, dialog_buttons, dialog_note, dialog_scrolled_at, empty, focus_line,
    icon_tab, inside, key_field, line, loading, paint_icon, paint_line, paint_picture,
    progress_line, secret_field, switch, tab, words,
};
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::{Fetch, Task};
use crate::share::{Controls, GENRES, Known, Pin, Rules, Watched};
use crate::util::format::ago;

const WIDTH: f32 = 590.0;
/// Between two parts of the rules.
const APART: f32 = 20.0;

// --- those on this computer ---------------------------------------------------------

/// Says what's kept away here and who set it, and takes the PIN.
#[derive(Default)]
pub struct ParentalHere {
    pin: String,
    lifting: Option<Task<bool>>,
}

impl ParentalHere {
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx<'_>, controls: &Controls) {
        if self.lifting.as_ref().and_then(Task::take).is_some() {
            self.lifting = None;
            self.pin.clear();
        }
        let ground = theme::rgb(0x10_b9_81).gamma_multiply(0.06);
        let frame = Frame::new().fill(ground);
        let frame = frame.inner_margin(egui::Margin::symmetric(0, 14));
        frame.show(ui, |ui| {
            ui.set_width(ui.available_width());
            self.about(ui, cx, controls);
        });
    }

    fn about(&mut self, ui: &mut Ui, cx: &Cx<'_>, controls: &Controls) {
        let theme = Theme::of(ui.ctx());
        ui.spacing_mut().item_spacing.y = 12.0;
        let names = controls.from.join(" and ");
        let size = vec2(ui.available_width(), 20.0);
        let (row, _) = ui.allocate_exact_size(size, Sense::hover());
        let at = row.left_center() + vec2(8.0, 0.0);
        paint_icon(ui.painter(), at, Icon::ShieldCheck, 16.0, theme.good());
        let title = format!("Parental controls are on, set by {names}");
        let at = row.left_center() + vec2(24.0, -9.0);
        let font = theme::medium(14.0);
        paint_line(ui.painter(), at, &title, font, theme.text, size.x - 24.0);
        let what = controls.rules.in_words();
        let text = format!("{what}. Change them on {names}. Library sharing stays on meanwhile.");
        words(ui, text, theme::sans(12.0), theme.faint, 16.0);
        if controls.has_pin {
            self.pin(ui, cx);
        }
    }

    fn pin(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        line(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let field = secret_field(ui, &mut self.pin, "PIN", 160.0);
            let is_entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let is_lifting = self.lifting.is_some();
            let can_lift = !self.pin.trim().is_empty() && !is_lifting;
            let button = Button::new("Lift with the PIN").size(Size::Small);
            let show = |ui: &mut Ui| button.loading(is_lifting).show(ui).clicked();
            let at_end = Layout::right_to_left(Align::Center);
            let is_clicked = ui
                .with_layout(at_end, |ui| ui.add_enabled_ui(can_lift, show).inner)
                .inner;
            if can_lift && (is_clicked || is_entered) {
                let pin = self.pin.clone();
                self.lifting = Some(cx.backend.attempt(move |b| {
                    b.sharing.lift_rules(b, &pin)?;
                    let text = "Parental controls lifted on this device";
                    b.notify(NoticeKind::Success, text);
                    Ok(())
                }));
            }
        });
    }
}

// --- another device's ---------------------------------------------------------------

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Rules,
    Watched,
}

/// Which list an anime is picked for.
#[derive(Clone, Copy)]
enum List {
    Allowed,
    Blocked,
}

pub struct ParentalDialog {
    id: String,
    name: String,
    was_on: bool,
    had_pin: bool,
    rules: Rules,
    /// A new PIN; the one there is stays without one.
    pin: String,
    removes_pin: bool,
    tab: Tab,
    known: Fetch<Known>,
    picking: Option<(List, MediaPicker)>,
    saving: Option<Task<bool>>,
}

impl ParentalDialog {
    pub fn new(backend: &Arc<Backend>, id: String, name: String) -> Self {
        let rules = backend.sharing.rules_of(&id);
        let mut known = Fetch::default();
        let device = id.clone();
        known.start(backend.run(move |b| b.sharing.look_up(b, &device)));
        Self {
            id,
            name,
            was_on: rules.is_active(),
            had_pin: !rules.pin.is_empty(),
            rules,
            pin: String::new(),
            removes_pin: false,
            tab: Tab::Rules,
            known,
            picking: None,
            saving: None,
        }
    }
}

impl Dialog for ParentalDialog {
    fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        self.known.poll();
        if let Some(is_saved) = self.saving.as_ref().and_then(Task::take) {
            self.saving = None;
            if is_saved {
                return false;
            }
        }
        if let Some((list, picker)) = &mut self.picking {
            let title = match list {
                List::Allowed => "Allow an anime",
                List::Blocked => "Block an anime",
            };
            let picked = picker.show(ui, cx, title);
            let list = *list;
            if let Some(picked) = picked {
                self.picking = None;
                if let Picked::Media(media) = picked {
                    self.pick(list, media.id);
                }
            }
            return true;
        }
        let title = format!("Parental controls · {}", self.name);
        let shown = dialog(ui, "parental controls", &title, WIDTH, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            dialog_note(
                ui,
                "What it may watch. The rest is hidden and won't play, also away from home.",
            );
            ui.add_space(-4.0);
            self.tabs(ui);
            ui.add_space(17.0);
            let window = ui.ctx().content_rect().height();
            let height = (window * 0.6).min(window - 300.0).max(120.0);
            dialog_scrolled_at(ui, height, |ui| {
                ui.set_max_width(ui.available_width() - 4.0);
                match self.tab {
                    Tab::Rules => self.rules(ui, cx),
                    Tab::Watched => self.watched(ui, cx),
                }
            });
            if self.tab == Tab::Rules {
                self.buttons(ui, cx);
            }
        });
        !shown.should_close()
    }
}

impl ParentalDialog {
    fn tabs(&mut self, ui: &mut Ui) {
        let watched = self.known.get().map(|known| known.watched.len());
        let row = ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 24.0;
            let is_open = self.tab == Tab::Rules;
            if icon_tab(ui, is_open, Icon::ShieldCheck, "What it may watch") {
                self.tab = Tab::Rules;
            }
            let watched = watched.filter(|n| *n > 0);
            if tab(ui, !is_open, "What it watched", watched) {
                self.tab = Tab::Watched;
            }
        });
        let y = row.response.rect.bottom();
        let color = Theme::of(ui.ctx()).line();
        ui.painter().hline(ui.max_rect().x_range(), y, color);
    }

    fn buttons(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        dialog_buttons(ui, |ui| {
            let is_saving = self.saving.is_some();
            let save = Button::new("Save").look(Look::Filled).loading(is_saving);
            if save.show(ui).clicked() {
                self.save(cx, false);
            }
            let off = Button::new("Turn off").look(Look::Quiet);
            let show = |ui: &mut Ui| off.show(ui).clicked();
            if self.was_on && ui.add_enabled_ui(!is_saving, show).inner {
                self.save(cx, true);
            }
        });
    }

    fn pick(&mut self, list: List, id: MediaId) {
        let ids = match list {
            List::Allowed => &mut self.rules.allowed,
            List::Blocked => &mut self.rules.blocked,
        };
        if !ids.contains(&id) {
            ids.push(id);
        }
    }

    fn save(&mut self, cx: &Cx<'_>, is_off: bool) {
        let pin = match self.pin.trim() {
            _ if is_off || self.removes_pin => Pin::Remove,
            "" => Pin::Keep,
            pin => Pin::New(pin.to_owned()),
        };
        let rules = if is_off {
            Rules::default()
        } else {
            self.rules.clone()
        };
        let (id, name) = (self.id.clone(), self.name.clone());
        self.saving = Some(cx.backend.attempt(move |b| {
            let is_on = rules.is_active();
            b.sharing.set_rules(b, &id, rules, &pin)?;
            let what = if is_on { "saved" } else { "off" };
            let text = format!("Parental controls {what} for {name}");
            b.notify(NoticeKind::Success, text);
            Ok(())
        }));
    }

    fn rules(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let rules = &mut self.rules;
        choice(
            ui,
            "Block 18+ anime",
            "Hides and blocks adult anime and manga, Hentai, Ecchi, and anything AniList tags as sexual content.",
            &mut rules.no_adult,
        );
        ui.add_space(APART);
        about(ui, "Blocked genres", "Anime with any of these are blocked.");
        let usual = std::mem::replace(&mut ui.spacing_mut().interact_size.y, 28.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            // Hentai is 18+, which has its own switch.
            for genre in GENRES.into_iter().filter(|genre| *genre != "Hentai") {
                let goes_along = rules.no_adult && genre == "Ecchi";
                let at = rules.genres.iter().position(|g| g == genre);
                if genre_chip(ui, genre, at.is_some(), goes_along) {
                    match at {
                        Some(at) => {
                            rules.genres.remove(at);
                        }
                        None => rules.genres.push(genre.to_owned()),
                    }
                }
            }
        });
        ui.spacing_mut().interact_size.y = usual;
        ui.add_space(APART);
        choice(
            ui,
            "Only these anime",
            "Nothing else plays. Genres and 18+ are ignored.",
            &mut rules.only_allowed,
        );
        ui.add_space(APART);
        if rules.only_allowed {
            self.list(ui, cx, List::Allowed);
            ui.add_space(APART);
        }
        let help = "These anime, whatever else is allowed.";
        about(ui, "Always blocked", help);
        self.list(ui, cx, List::Blocked);
        ui.add_space(APART);
        self.pin(ui);
    }

    fn list(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, list: List) {
        let (ids, label) = match list {
            List::Allowed => (&mut self.rules.allowed, "Allow an anime"),
            List::Blocked => (&mut self.rules.blocked, "Block an anime"),
        };
        let known = self.known.get();
        ids.retain(|id| {
            let media = known.and_then(|known| known.media.get(id).cloned());
            let media = media.or_else(|| cx.backend.anilist.known_media(*id));
            let stays = ui.push_id(id, |ui| listed(ui, cx, *id, media.as_deref()));
            stays.inner
        });
        let add = Button::new(label).size(Size::Small).with(Icon::Plus);
        if add.show(ui).clicked() {
            self.picking = Some((list, MediaPicker::new("")));
        }
    }

    fn pin(&mut self, ui: &mut Ui) {
        let theme = Theme::of(ui.ctx());
        let top = ui.cursor().min;
        about(
            ui,
            "PIN on the device",
            "Lifts the controls on the device, in its Settings › Devices & network. This computer sets them again while it's reachable.",
        );
        if self.had_pin && !self.removes_pin {
            let at = top + vec2(126.0, 2.0);
            let font = theme::medium(12.0);
            paint_line(ui.painter(), at, "Set", font, theme.good(), 40.0);
        }
        line(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let hint = if self.had_pin {
                "A new PIN (or leave it)"
            } else {
                "4 to 12 digits (optional)"
            };
            let label = if self.removes_pin {
                "Keep the PIN"
            } else {
                "Remove the PIN"
            };
            let room = if self.had_pin { 130.0 } else { 0.0 };
            let width = ui.available_width() - room;
            ui.add_enabled_ui(!self.removes_pin, |ui| {
                key_field(ui, &mut self.pin, hint, width);
            });
            let button = Button::new(label).look(Look::Quiet).size(Size::Small);
            if self.had_pin && button.show(ui).clicked() {
                self.removes_pin = !self.removes_pin;
                self.pin.clear();
            }
        });
    }

    fn watched(&self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let Some(known) = self.known.get() else {
            return match self.known.error() {
                Some(e) => empty(ui, Icon::CloudOff, "Couldn't read it", &e.to_string()),
                None => loading(ui),
            };
        };
        if known.watched.is_empty() {
            let text = if self.was_on {
                "What it watches shows here."
            } else {
                "Turn parental controls on to see what it watches."
            };
            return empty(ui, Icon::ShieldCheck, "Nothing yet", text);
        }
        for (index, watched) in known.watched.iter().enumerate() {
            let top = ui.cursor().top();
            watched_row(ui, cx, watched, known.media.get(&watched.media_id));
            if index > 0 {
                let color = Theme::of(ui.ctx()).line();
                ui.painter().hline(ui.max_rect().x_range(), top, color);
            }
        }
    }
}

/// An anime of a list, as high as its cover. Says whether it stays in it.
fn listed(ui: &mut Ui, cx: &mut Cx<'_>, id: MediaId, media: Option<&Media>) -> bool {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 53.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    ui.add_space(6.0);
    let line = theme.line();
    ui.painter()
        .hline(rect.x_range(), rect.bottom() - 0.5, line);
    let cover = Rect::from_min_size(rect.min + vec2(0.0, 6.0), vec2(28.0, 40.0));
    ui.painter().rect_filled(cover, 4.0, theme.raised);
    if let Some(media) = media {
        paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
    }
    let name = match media {
        Some(media) => cx.title(media).to_owned(),
        None => format!("Anime {id}"),
    };
    let at = pos2(cover.right() + 12.0, cover.center().y - 9.0);
    let width = rect.right() - at.x - 40.0;
    let font = theme::sans(14.0);
    paint_line(ui.painter(), at, &name, font, theme.text, width);
    let corner = pos2(rect.right() - 28.0, cover.center().y - 14.0);
    let button = Rect::from_min_size(corner, Vec2::splat(28.0));
    inside(ui, "remove", button, |ui| {
        let label = format!("Remove {name}");
        let button = Button::icon(Icon::X, &label).size(Size::Tiny);
        !button.show(ui).clicked()
    })
}

/// A genre to block. One that goes along with 18+ can't be let through by
/// itself. Says whether it was clicked.
fn genre_chip(ui: &mut Ui, genre: &str, is_blocked: bool, goes_along: bool) -> bool {
    const PADDING: f32 = 10.0;
    let theme = Theme::of(ui.ctx());
    let is_on = is_blocked || goes_along;
    let lay_out = |text: &str, size| {
        let font = theme::medium(size);
        ui.painter()
            .layout_no_wrap(text.to_owned(), font, Color32::PLACEHOLDER)
    };
    let name = lay_out(genre, 13.0);
    let mark = goes_along.then(|| lay_out("18+", 11.0));
    let mark_width = mark.as_ref().map_or(0.0, |mark| mark.size().x + 4.0);
    let size = vec2(name.size().x + mark_width + 2.0 * PADDING, 28.0);
    let sense = if goes_along {
        Sense::hover()
    } else {
        Sense::click()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::selected(Role::CheckBox, !goes_along, is_on, genre));
    let is_lit = !goes_along && (response.hovered() || response.has_focus());
    let painter = ui.painter();
    if is_on || is_lit {
        let ground = theme.ink(if is_on { 0.11 } else { 0.08 });
        painter.rect_filled(rect, theme::RADIUS, ground);
    }
    let color = match (is_on, is_lit) {
        (true, _) => theme.bad(),
        (false, true) => theme.text,
        (false, false) => theme.muted,
    };
    let middle = rect.left_center() + vec2(PADDING, 0.0);
    if let Some(mark) = mark {
        let at = middle + vec2(name.size().x + 4.0, -mark.size().y / 2.0);
        painter.galley(at, mark, color.gamma_multiply(0.8));
    }
    painter.galley(middle - vec2(0.0, name.size().y / 2.0), name, color);
    focus_line(painter, &response);
    if goes_along {
        response.on_hover_text("Blocked with 18+");
        return false;
    }
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn watched_row(ui: &mut Ui, cx: &mut Cx<'_>, watched: &Watched, media: Option<&Arc<Media>>) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 77.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let cover = Rect::from_min_size(rect.min + vec2(0.0, 10.0), vec2(40.0, 56.0));
    ui.painter().rect_filled(cover, 4.0, theme.raised);
    if let Some(media) = media {
        paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
    }
    let title = match media {
        Some(media) => cx.title(media).to_owned(),
        None => format!("Anime {}", watched.media_id),
    };
    let painter = ui.painter();
    let has_progress = watched.duration > 0.0;
    let height = if has_progress { 49.0 } else { 39.0 };
    let words = cover.right_center() + vec2(12.0, -height / 2.0);
    let width = rect.right() - words.x;
    let is_adult = media.is_some_and(|media| media.is_adult);
    let room = if is_adult { width - 40.0 } else { width };
    let font = theme::medium(14.0);
    let name = paint_line(painter, words, &title, font, theme.text, room);
    if is_adult {
        let at = pos2(name.right() + 8.0, name.center().y - 7.5);
        paint_line(painter, at, "18+", theme::medium(12.0), theme.bad(), 40.0);
    }
    let facts = format!(
        "Episode {} · {} · {}",
        watched.episode,
        ago(watched.at),
        watched.how()
    );
    let at = words + vec2(0.0, 20.0);
    paint_line(painter, at, &facts, theme::sans(12.5), theme.muted, width);
    if has_progress {
        let share = (watched.position / watched.duration).clamp(0.0, 1.0) as f32;
        let bar = Rect::from_min_size(words + vec2(0.0, 45.0), vec2(width, 4.0));
        progress_line(painter, bar, share);
    }
}

/// What a part of the rules is about.
fn about(ui: &mut Ui, name: &str, help: &str) {
    let theme = Theme::of(ui.ctx());
    words(ui, name, theme::medium(14.0), theme.text, 20.0);
    ui.add_space(2.0);
    words(ui, help, theme::sans(12.5), theme.muted, 18.75);
    ui.add_space(8.0);
}

fn choice(ui: &mut Ui, name: &str, help: &str, is_on: &mut bool) {
    let theme = Theme::of(ui.ctx());
    let whole = ui.available_rect_before_wrap();
    let place = whole.with_max_x(whole.right() - 52.0);
    let height = inside(ui, name, place, |ui| {
        words(ui, name, theme::medium(14.0), theme.text, 20.0);
        ui.add_space(2.0);
        words(ui, help, theme::sans(12.5), theme.muted, 18.75);
        ui.min_rect().height()
    });
    let row = Rect::from_min_size(whole.min, vec2(whole.width(), height));
    ui.allocate_rect(row, Sense::hover());
    let at = pos2(row.right() - 36.0, row.center().y - 10.0);
    let space = Rect::from_min_size(at, vec2(36.0, 20.0));
    inside(ui, (name, "switch"), space, |ui| switch(ui, is_on));
}
