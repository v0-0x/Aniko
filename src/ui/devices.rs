//! The other computers and TVs: what pages show of them, and what Home says
//! about them.

use std::rc::Rc;
use std::time::Duration;

use egui::Ui;
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::Theme;
use super::widgets::{Look, button, list_row, name_and_facts, paint_icon, rows};
use crate::backend::NoticeKind;
use crate::share::{Device, Note, Question};

/// How often they're looked at again, in seconds.
const AGAIN: f64 = 1.0;

/// The devices, looked at again while they're shown.
#[derive(Default)]
pub struct Around {
    devices: Rc<Vec<Device>>,
    /// What Home says about some of them.
    notes: Rc<Vec<(Device, Note)>>,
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
            self.notes = Rc::new(cx.backend.sharing.notes(cx.backend, &self.devices));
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

/// Those that are asleep, new, or on another version.
pub fn notes(ui: &mut Ui, cx: &Cx<'_>, around: &mut Around) {
    around.devices(ui, cx);
    let notes = Rc::clone(&around.notes);
    if notes.is_empty() {
        return;
    }
    rows(ui, |ui| {
        for (device, note) in notes.iter() {
            ui.push_id(&device.id, |ui| {
                if show_note(ui, cx, device, note) {
                    around.look_again();
                }
            });
        }
    });
    ui.add_space(14.0);
}

/// Says whether anything was answered.
fn show_note(ui: &mut Ui, cx: &Cx<'_>, device: &Device, note: &Note) -> bool {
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
            let said = if button(ui, Look::Word, Some(Icon::Check), yes).clicked() {
                Some(true)
            } else if button(ui, Look::Word, None, "Not now").clicked() {
                Some(false)
            } else {
                None
            };
            if let Some(is_yes) = said {
                answer(cx, device, *question, is_yes);
                is_answered = true;
            }
        }
        Note::Differs(_) => {
            if button(ui, Look::Word, None, "OK").clicked() {
                let is_put_away = cx.backend.sharing.put_note_away(cx.backend, &device.id);
                cx.backend.report(is_put_away);
                is_answered = true;
            }
        }
    });
    let theme = Theme::of(ui.ctx());
    let at = rect.left_center() + egui::vec2(9.0, 0.0);
    paint_icon(ui.painter(), at, symbol_of(note, device), 18.0, theme.muted);
    let (title, text) = note.text(device);
    let words = rect.with_min_x(rect.left() + 34.0);
    name_and_facts(ui, words, &title, &text, theme.muted);
    is_answered
}

fn symbol_of(note: &Note, device: &Device) -> Icon {
    match note {
        Note::Asleep => Icon::Moon,
        Note::Asks(_) if device.platform == "android" => Icon::Tv,
        Note::Asks(_) => Icon::MonitorSmartphone,
        Note::Differs(_) => Icon::CircleArrowUp,
    }
}

fn answer(cx: &Cx<'_>, device: &Device, question: Question, is_yes: bool) {
    let id = device.id.clone();
    cx.backend.attempt(move |b| {
        if let Some(done) = b.sharing.answer(b, &id, question, is_yes)? {
            b.notify(NoticeKind::Success, done);
        }
        Ok(())
    });
}
