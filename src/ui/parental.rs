//! Parental controls: setting them for another device, and lifting those that
//! are on here.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Context, Key, Rect, RichText, ScrollArea, Ui, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::dialogs::Dialog;
use super::media_picker::{MediaPicker, Picked};
use super::theme::{self, Theme};
use super::widgets::{
    Look, button, dialog, empty, heading, icon_button, line, list_row, loading, muted,
    name_and_facts, paint_line, progress_line, rows, secret_field, switch, tabs,
};
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::{Fetch, Task};
use crate::share::{Controls, GENRES, Pin, Rules, Watched, watched_by};
use crate::util::Result;
use crate::util::format::ago;

const WIDTH: f32 = 600.0;

/// How much of what a device watched is shown.
const MOST_WATCHED: i64 = 200;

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
        let names = controls.from.join(" and ");
        let title = format!("Parental controls are on, set by {names}");
        ui.label(RichText::new(title).font(theme::medium(15.0)));
        muted(
            ui,
            format!(
                "{}. Change them on {names}. Library sharing stays on meanwhile.",
                kept_away(&controls.rules)
            ),
        );
        if controls.has_pin {
            line(ui, |ui| {
                let field = secret_field(ui, &mut self.pin, "PIN", 140.0);
                let is_entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let can_lift = !self.pin.trim().is_empty() && self.lifting.is_none();
                let show = |ui: &mut Ui| button(ui, Look::Word, None, "Lift with the PIN");
                let is_clicked = ui.add_enabled_ui(can_lift, show).inner.clicked();
                if can_lift && (is_clicked || is_entered) {
                    let pin = self.pin.clone();
                    self.lifting = Some(cx.backend.attempt(move |b| {
                        b.sharing.lift_rules(b, &pin)?;
                        let text = "Parental controls lifted on this computer";
                        b.notify(NoticeKind::Success, text);
                        Ok(())
                    }));
                }
            });
        }
        ui.add_space(20.0);
    }
}

/// What rules keep away, in a sentence without its end.
fn kept_away(rules: &Rules) -> String {
    let mut parts = Vec::new();
    if rules.only_allowed {
        parts.push("Only some anime are allowed".to_owned());
    } else {
        if rules.no_adult {
            parts.push("18+ anime are blocked".to_owned());
        }
        if !rules.genres.is_empty() {
            parts.push(format!("Blocked genres: {}", rules.genres.join(", ")));
        }
    }
    if !rules.blocked.is_empty() {
        parts.push(format!("{} anime blocked", rules.blocked.len()));
    }
    parts.join(" · ")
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

/// What's known of the anime of the lists, and what the device watched.
struct Known {
    media: HashMap<MediaId, Arc<Media>>,
    watched: Vec<Watched>,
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
        let ids: Vec<_> = rules
            .allowed
            .iter()
            .chain(&rules.blocked)
            .copied()
            .collect();
        known.start(backend.run(move |b| look_up(b, &device, ids)));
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
        let mut is_done = false;
        let shown = dialog(ui, "parental controls", &title, WIDTH, |ui| {
            muted(
                ui,
                "What it may watch. The rest is hidden and won't play, also away from home.",
            );
            let watched = self.known.get().map(|known| known.watched.len());
            let options = [
                (Tab::Rules, "What it may watch", None),
                (Tab::Watched, "What it watched", watched.filter(|n| *n > 0)),
            ];
            tabs(ui, &mut self.tab, &options);
            ui.add_space(12.0);
            let height = (ui.ctx().content_rect().height() - 330.0).clamp(200.0, 520.0);
            let tab = self.tab;
            ScrollArea::vertical()
                .id_salt(tab == Tab::Rules)
                .max_height(height)
                .show(ui, |ui| {
                    // The scroll bar is over what's behind it.
                    ui.set_max_width(ui.available_width() - 14.0);
                    match tab {
                        Tab::Rules => self.rules(ui, cx),
                        Tab::Watched => self.watched(ui, cx),
                    }
                });
            ui.add_space(12.0);
            line(ui, |ui| {
                if self.tab == Tab::Rules {
                    ui.add_enabled_ui(self.saving.is_none(), |ui| {
                        if button(ui, Look::Filled, None, "Save").clicked() {
                            self.save(cx, false);
                        }
                        if self.was_on && button(ui, Look::Word, None, "Turn off").clicked() {
                            self.save(cx, true);
                        }
                    });
                }
                is_done = button(ui, Look::Word, None, "Close").clicked();
            });
        });
        !is_done && !shown.should_close()
    }
}

impl ParentalDialog {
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

    fn rules(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let rules = &mut self.rules;
        choice(
            ui,
            "Block 18+ anime",
            "Hides and blocks adult anime and manga, Hentai, Ecchi, and anything AniList tags as sexual content.",
            &mut rules.no_adult,
        );
        about(ui, "Blocked genres", "Anime with any of these are blocked.");
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(2.0, 2.0);
            // Hentai is 18+, which has its own switch.
            for genre in GENRES.into_iter().filter(|genre| *genre != "Hentai") {
                let goes_along = rules.no_adult && genre == "Ecchi";
                let at = rules.genres.iter().position(|g| g == genre);
                let is_on = goes_along || at.is_some();
                let look = if is_on { Look::Chosen } else { Look::Word };
                if button(ui, look, None, genre).clicked() && !goes_along {
                    match at {
                        Some(at) => {
                            rules.genres.remove(at);
                        }
                        None => rules.genres.push(genre.to_owned()),
                    }
                }
            }
        });
        ui.add_space(18.0);
        choice(
            ui,
            "Only these anime",
            "Nothing else plays. Genres and 18+ are ignored.",
            &mut rules.only_allowed,
        );
        if rules.only_allowed {
            self.list(ui, cx, List::Allowed);
        }
        about(
            ui,
            "Always blocked",
            "These anime, whatever else is allowed.",
        );
        self.list(ui, cx, List::Blocked);
        self.pin(ui);
    }

    fn list(&mut self, ui: &mut Ui, cx: &Cx<'_>, list: List) {
        let (ids, label) = match list {
            List::Allowed => (&mut self.rules.allowed, "Allow an anime"),
            List::Blocked => (&mut self.rules.blocked, "Block an anime"),
        };
        let known = self.known.get();
        rows(ui, |ui| {
            ids.retain(|id| {
                let mut stays = true;
                let (_, rect) = list_row(ui, 40.0, 40.0, |ui| {
                    stays = !icon_button(ui, Icon::X, "Take it off").clicked();
                });
                let media = known.and_then(|known| known.media.get(id).cloned());
                let media = media.or_else(|| cx.backend.anilist.known_media(*id));
                let name = match &media {
                    Some(media) => cx.title(media).to_owned(),
                    None => format!("Anime {id}"),
                };
                let width = rect.width();
                let at = rect.left_center() - vec2(0.0, 9.0);
                let color = Theme::of(ui.ctx()).text;
                let font = theme::medium(14.0);
                paint_line(ui.painter(), at, &name, font, color, width);
                stays
            });
        });
        ui.add_space(4.0);
        if button(ui, Look::Word, Some(Icon::Plus), label).clicked() {
            self.picking = Some((list, MediaPicker::new("")));
        }
        ui.add_space(18.0);
    }

    fn pin(&mut self, ui: &mut Ui) {
        about(
            ui,
            "PIN on the device",
            "Lifts the controls there, in its Settings › Devices. This computer sets them again while it's reachable.",
        );
        line(ui, |ui| {
            let hint = if self.had_pin {
                "A new PIN (or leave it)"
            } else {
                "4 to 12 digits (optional)"
            };
            ui.add_enabled_ui(!self.removes_pin, |ui| {
                secret_field(ui, &mut self.pin, hint, 220.0);
            });
            if self.had_pin {
                let label = if self.removes_pin {
                    "Keep the PIN"
                } else {
                    "Remove the PIN"
                };
                if button(ui, Look::Word, None, label).clicked() {
                    self.removes_pin = !self.removes_pin;
                    self.pin.clear();
                }
            }
        });
        ui.add_space(6.0);
    }

    fn watched(&self, ui: &mut Ui, cx: &Cx<'_>) {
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
        rows(ui, |ui| {
            for watched in &known.watched {
                watched_row(ui, cx, watched, known.media.get(&watched.media_id));
            }
        });
    }
}

fn watched_row(ui: &mut Ui, cx: &Cx<'_>, watched: &Watched, media: Option<&Arc<Media>>) {
    let theme = Theme::of(ui.ctx());
    let (_, rect) = list_row(ui, 64.0, 0.0, |_| {});
    let title = match media {
        Some(media) if media.is_adult => format!("{} · 18+", cx.title(media)),
        Some(media) => cx.title(media).to_owned(),
        None => format!("Anime {}", watched.media_id),
    };
    let from = match watched.source.as_str() {
        "local" => "From a library",
        "torrent" => "Torrent",
        _ => "Streamed",
    };
    let facts = format!("Episode {} · {} · {from}", watched.episode, ago(watched.at));
    name_and_facts(ui, rect, &title, &facts, theme.muted);
    if watched.duration > 0.0 {
        let share = (watched.position / watched.duration).clamp(0.0, 1.0) as f32;
        let at = rect.left_bottom() - vec2(0.0, 8.0);
        let bar = Rect::from_min_size(at, vec2(rect.width() * 0.5, 3.0));
        progress_line(ui.painter(), bar, share);
    }
}

fn look_up(b: &Backend, device: &str, mut ids: Vec<MediaId>) -> Result<Known> {
    let watched = watched_by(&b.db, device, MOST_WATCHED)?;
    ids.extend(watched.iter().map(|w| w.media_id));
    ids.sort_unstable();
    ids.dedup();
    Ok(Known {
        media: b.anilist.media_batch(&ids),
        watched,
    })
}

/// A heading of a part, and what it does.
fn about(ui: &mut Ui, name: &str, help: &str) {
    heading(ui, name, None);
    muted(ui, help);
}

fn choice(ui: &mut Ui, name: &str, help: &str, is_on: &mut bool) {
    ui.horizontal(|ui| {
        let width = ui.available_width() - 70.0;
        ui.vertical(|ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(RichText::new(name).font(theme::medium(14.0)));
            muted(ui, help);
        });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            switch(ui, is_on);
        });
    });
    ui.add_space(16.0);
}
