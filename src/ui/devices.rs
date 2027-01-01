//! The other computers and TVs: what pages show of them, and what Home says
//! about them.

use std::rc::Rc;
use std::time::Duration;

use egui::text::TextFormat;
use egui::{Rect, Sense, Ui, pos2, vec2};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{Button, Look, Note as Panel, Size, inside, paint_fine_icon, paragraph_of};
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
    // One that's asleep is only a line: it'll be there again.
    let (asleep, others): (Vec<_>, Vec<_>) =
        notes.iter().partition(|(_, note)| *note == Note::Asleep);
    for (device, note) in asleep {
        ui.push_id(&device.id, |ui| asleep_line(ui, cx, device, note));
    }
    for (index, (device, note)) in others.into_iter().enumerate() {
        ui.add_space(if index == 0 { 24.0 } else { 12.0 });
        let is_answered = ui.push_id(&device.id, |ui| show_note(ui, cx, device, note));
        if is_answered.inner {
            around.look_again();
        }
    }
}

fn asleep_line(ui: &mut Ui, cx: &Cx<'_>, device: &Device, note: &Note) {
    const HEIGHT: f32 = 53.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), HEIGHT);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let painter = ui.painter();
    painter.hline(rect.x_range(), rect.bottom() - 0.5, theme.line());
    // What's above the line.
    let rect = rect.with_max_y(rect.bottom() - 2.0);
    let middle = rect.center().y;
    let at = pos2(rect.left() + 8.0, middle);
    paint_fine_icon(painter, at, Icon::Moon, 16.0, theme.muted);
    let mut end = rect.right();
    if device.can_wake {
        let label = format!("Wake {}", device.name);
        let layout = egui::Layout::right_to_left(egui::Align::Center);
        let builder = egui::UiBuilder::new().max_rect(rect).layout(layout);
        let mut at_end = ui.new_child(builder);
        let button = Button::new(&label).size(Size::Small);
        if button.loading(device.is_waking).show(&mut at_end).clicked() {
            wake(cx, device);
        }
        end = at_end.min_rect().left();
    }
    let (title, text) = note.text(device);
    let text = format!(" · {text}");
    let words = Rect::from_min_max(
        pos2(rect.left() + 28.0, middle - 10.0),
        pos2(end - 12.0, middle + 10.0),
    );
    inside(ui, "words", words, |ui| {
        let title_format = TextFormat::simple(theme::medium(13.0), theme.text);
        let text_format = TextFormat::simple(theme::sans(13.0), theme.muted);
        paragraph_of(
            ui,
            [(title.as_str(), title_format), (&text, text_format)],
            19.5,
            1,
        );
    });
}

/// Says whether anything was answered.
fn show_note(ui: &mut Ui, cx: &Cx<'_>, device: &Device, note: &Note) -> bool {
    let mut is_answered = false;
    let button = |ui: &mut Ui, look, label: &str| {
        let button = Button::new(label).look(look).size(Size::Small);
        button.show(ui).clicked()
    };
    let buttons = |ui: &mut Ui| match note {
        Note::Asks(question) => {
            let yes = match question {
                Question::Share => "Share my library",
                Question::Use => "Use it",
                Question::Own => "It's mine",
            };
            let no = match question {
                Question::Own => "No",
                _ => "Not now",
            };
            let is_yes = button(ui, Look::Filled, yes);
            if is_yes || button(ui, Look::Quiet, no) {
                answer(cx, device, *question, is_yes);
                is_answered = true;
            }
        }
        Note::Differs(_) | Note::Asleep => {
            if button(ui, Look::Quiet, "OK") {
                let is_put_away = cx.backend.sharing.put_note_away(cx.backend, &device.id);
                cx.backend.report(is_put_away);
                is_answered = true;
            }
        }
    };
    let (title, text) = note.text(device);
    let color = Theme::of(ui.ctx()).muted;
    let panel = Panel::new(symbol_of(note, device), color, &title).text(&text);
    panel.show(ui, buttons, None);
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
