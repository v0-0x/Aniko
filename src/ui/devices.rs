//! The other computers and TVs: what pages show of them, and what Home says
//! about them.

use std::cmp::Ordering;
use std::rc::Rc;
use std::time::Duration;

use egui::{Frame, Margin, Ui};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::Theme;
use super::widgets::{Look, button, list_row, name_and_facts, paint_icon, rows};
use crate::backend::NoticeKind;
use crate::share::{Device, Question, VERSION};

/// How often they're looked at again, in seconds.
const AGAIN: f64 = 1.0;

/// The notes on Home that were put away, as `id@version`.
const PUT_AWAY: &str = "share:notes-put-away";

/// The devices, looked at again while they're shown.
#[derive(Default)]
pub struct Around {
    devices: Rc<Vec<Device>>,
    /// When they're to be looked at again.
    again: f64,
}

impl Around {
    pub fn devices(&mut self, ui: &Ui, cx: &Cx<'_>) -> Rc<Vec<Device>> {
        if !cx.settings.sharing.enabled {
            return Rc::default();
        }
        let now = ui.input(|i| i.time);
        if now >= self.again {
            self.again = now + AGAIN;
            self.devices = Rc::new(cx.backend.sharing.devices(cx.backend));
        }
        let left = Duration::from_secs_f64((self.again - now).max(0.0));
        ui.ctx().request_repaint_after(left);
        Rc::clone(&self.devices)
    }

    /// Something was decided about one of them.
    pub fn look_again(&mut self) {
        self.again = 0.0;
    }
}

/// Wakes a computer up.
pub fn wake(cx: &Cx<'_>, device: &Device) {
    let (id, name) = (device.id.clone(), device.name.clone());
    cx.backend.attempt(move |b| {
        b.sharing.wake(b, &id)?;
        b.notify(NoticeKind::Info, format!("Waking {name}…"));
        Ok(())
    });
}

/// What Home says about a device.
enum Note {
    Asleep,
    Asks(Question),
    /// It runs another version than this one.
    Differs(Ordering),
}

impl Note {
    fn of(device: &Device, put_away: &[String], has_library: bool) -> Option<Self> {
        if device.is_asleep {
            return Some(Self::Asleep);
        }
        match device.question() {
            Some(Question::Share) if !has_library => None,
            Some(question) => Some(Self::Asks(question)),
            None => {
                let is_paired = device.is_allowed || device.shares;
                let age = device.age.filter(|age| age.is_ne() && is_paired)?;
                (!put_away.contains(&mark(device))).then_some(Self::Differs(age))
            }
        }
    }

    fn text(&self, device: &Device) -> (String, String) {
        let Device { name, version, .. } = device;
        let here = VERSION.trim_end_matches("-sabiko");
        match self {
            Self::Asleep if device.is_waking => (
                format!("Waking {name}…"),
                "Its library shows up when it answers.".to_owned(),
            ),
            Self::Asleep => (
                format!("{name} is asleep or off"),
                if device.can_wake {
                    "Wake it to see its library.".to_owned()
                } else {
                    "To wake it from here, turn on Wake-on-LAN in its BIOS.".to_owned()
                },
            ),
            Self::Asks(Question::Share) => (
                format!("Share this library with {name}?"),
                "It can then play this computer's anime.".to_owned(),
            ),
            Self::Asks(Question::Use) => (
                format!("Use {name}'s library?"),
                "It offers its anime to this computer. Say yes only if it's one of yours."
                    .to_owned(),
            ),
            Self::Differs(Ordering::Less) => (
                format!("{name} runs an older Sabiko"),
                format!("{version} there, {here} here. Update it on {name}."),
            ),
            Self::Differs(_) => (
                format!("{name} runs a newer Sabiko"),
                format!("{version} there, {here} here. Update this one in Settings › Updates."),
            ),
        }
    }

    fn icon(&self, device: &Device) -> Icon {
        match self {
            Self::Asleep => Icon::Moon,
            Self::Asks(_) if device.platform == "android" => Icon::Tv,
            Self::Asks(_) => Icon::MonitorSmartphone,
            Self::Differs(_) => Icon::CircleArrowUp,
        }
    }
}

fn mark(device: &Device) -> String {
    format!("{}@{}", device.id, device.version)
}

/// Those that are asleep, new, or on another version.
pub fn notes(ui: &mut Ui, cx: &Cx<'_>, around: &mut Around) {
    let devices = around.devices(ui, cx);
    if devices.is_empty() {
        return;
    }
    let put_away: Vec<String> = cx.backend.db.get_kv(PUT_AWAY).unwrap_or_default();
    let library = &cx.settings.library;
    let has_library = !library.off && !library.folders.is_empty();
    let notes: Vec<_> = devices
        .iter()
        .filter_map(|d| Some((d, Note::of(d, &put_away, has_library)?)))
        .collect();
    if notes.is_empty() {
        return;
    }
    let theme = Theme::of(ui.ctx());
    Frame::new()
        .fill(theme.surface)
        .corner_radius(10.0)
        .inner_margin(Margin::symmetric(20, 6))
        .show(ui, |ui| {
            rows(ui, |ui| {
                for (device, note) in &notes {
                    ui.push_id(&device.id, |ui| {
                        if show_note(ui, cx, device, note, &put_away) {
                            around.look_again();
                        }
                    });
                }
            });
        });
    ui.add_space(14.0);
}

/// Says whether anything was answered.
fn show_note(ui: &mut Ui, cx: &Cx<'_>, device: &Device, note: &Note, put_away: &[String]) -> bool {
    let mut is_answered = false;
    let (_, rect) = list_row(ui, 62.0, 260.0, |ui| match note {
        Note::Asleep if device.can_wake && !device.is_waking => {
            if button(ui, Look::Word, None, "Wake it").clicked() {
                wake(cx, device);
                is_answered = true;
            }
        }
        Note::Asleep => {}
        Note::Asks(question) => {
            let yes = match question {
                Question::Share => "Share my library",
                Question::Use => "Use it",
            };
            let answer = if button(ui, Look::Filled, None, yes).clicked() {
                Some(true)
            } else if button(ui, Look::Word, None, "Not now").clicked() {
                Some(false)
            } else {
                None
            };
            if let Some(is_yes) = answer {
                self::answer(cx, device, *question, is_yes);
                is_answered = true;
            }
        }
        Note::Differs(_) => {
            if button(ui, Look::Word, None, "OK").clicked() {
                put_away_note(cx, device, put_away);
                is_answered = true;
            }
        }
    });
    let theme = Theme::of(ui.ctx());
    let at = rect.left_center() + egui::vec2(9.0, 0.0);
    paint_icon(ui.painter(), at, note.icon(device), 18.0, theme.muted);
    let (title, text) = note.text(device);
    let words = rect.with_min_x(rect.left() + 34.0);
    name_and_facts(ui, words, &title, &text, theme.muted);
    is_answered
}

fn answer(cx: &Cx<'_>, device: &Device, question: Question, is_yes: bool) {
    let (id, name) = (device.id.clone(), device.name.clone());
    cx.backend.attempt(move |b| {
        let sharing = &b.sharing;
        let done = match question {
            _ if !is_yes => return sharing.decline(b, &id),
            Question::Share => {
                sharing.grant(b, &id, crate::share::Grant::Library, true)?;
                format!("Sharing this library with {name}. More in Settings › Devices.")
            }
            Question::Use => {
                sharing.accept(b, &id)?;
                format!("Using {name}'s library. More in Settings › Devices.")
            }
        };
        b.notify(NoticeKind::Success, done);
        Ok(())
    });
}

fn put_away_note(cx: &Cx<'_>, device: &Device, put_away: &[String]) {
    let others = put_away
        .iter()
        .filter(|note| note.split('@').next() != Some(&device.id));
    let mut put_away: Vec<String> = others.cloned().collect();
    put_away.push(mark(device));
    if let Err(e) = cx.backend.db.set_kv(PUT_AWAY, &put_away) {
        cx.backend.notify(NoticeKind::Error, e.0);
    }
}
