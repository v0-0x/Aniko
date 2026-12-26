//! A newer Aniko: what's new in it, and installing it.

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    Align, Align2, Color32, Id, Label, Layout, Rect, RichText, Sense, Stroke, StrokeKind, Ui,
    UiBuilder, Vec2, vec2,
};
use lucide_icons::Icon;

use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{
    Button, Look, Size, line, paint_fine_icon, paint_spinner, progress_line, scrolled_at,
};
use crate::backend::NoticeKind;
use crate::updates::{self, Stage, Status, Version};
use crate::util::format::count;

/// Between what's in the panel and its sides.
const SIDE: f32 = 20.0;
const TOP: f32 = 16.0;

/// A version's name, and that it's a beta.
pub fn name_of(version: &Version) -> String {
    let name = version.name();
    if version.is_beta && !name.is_empty() {
        format!("{name} (beta)")
    } else {
        name.to_owned()
    }
}

/// What a panel says of an update, with its buttons.
struct Words {
    title: String,
    /// In lines.
    text: String,
    symbol: Option<(Icon, Color32)>,
}

/// What there's to say on Home, if anything is.
pub fn banner(ui: &mut Ui, cx: &Cx<'_>) {
    let status = cx.backend.updates.status();
    let id = Id::unique("offered update");
    let mut offer: Offer = ui.data(|d| d.get_temp(id)).unwrap_or_default();
    if offer.show(ui, cx, &status, true) {
        ui.add_space(24.0);
    }
    ui.data_mut(|d| d.insert_temp(id, offer));
}

/// A panel about a newer version.
#[derive(Clone, Default)]
pub struct Offer {
    /// What's new in it shows.
    is_open: bool,
    /// What the programs printed shows.
    shows_log: bool,
}

impl Offer {
    /// Shows the panel, if there's a newer version. On Home it can be put off.
    /// Says whether it shows.
    pub fn show(&mut self, ui: &mut Ui, cx: &Cx<'_>, status: &Status, is_on_home: bool) -> bool {
        let Some(latest) = &status.latest else {
            return false;
        };
        if !status.is_available && status.stage == Stage::Idle {
            return false;
        }
        if is_on_home && !status.is_installing() && updates::is_put_off(cx.backend, latest) {
            return false;
        }
        let theme = Theme::of(ui.ctx());
        let top = ui.cursor().top();
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(0.0);
            self.head(ui, cx, status, latest, is_on_home);
            self.more(ui, cx, status);
        });
        let card = Rect::from_x_y_ranges(ui.max_rect().x_range(), top..=ui.cursor().top());
        let painter = ui.painter();
        painter.rect_stroke(card, 12.0, theme.line(), StrokeKind::Inside);
        true
    }

    fn head(
        &mut self,
        ui: &mut Ui,
        cx: &Cx<'_>,
        status: &Status,
        latest: &Version,
        is_on_home: bool,
    ) {
        let theme = Theme::of(ui.ctx());
        let how = updates::can_install();
        let words = words_of(theme, status, latest, how.as_ref().err());
        // How wide the buttons are, is known from the last time.
        let id = ui.scope_id().with("buttons");
        let known = ui.data(|d| d.get_temp::<f32>(id)).unwrap_or(200.0);
        let whole = ui.available_rect_before_wrap();
        let left = SIDE + 20.0 + 16.0;
        let is_narrow = whole.width() - left - known - SIDE - 16.0 < 160.0;
        let taken = if is_narrow { 0.0 } else { known + 16.0 };
        let text = head_text(ui, &words, whole.width() - left - SIDE - taken);
        let text_height = text.size().y;
        let height = if is_narrow {
            text_height + 12.0 + 32.0
        } else {
            text_height.max(32.0)
        };
        let size = vec2(whole.width(), height + 2.0 * TOP);
        let (place, _) = ui.allocate_exact_size(size, Sense::hover());
        let inner = place.shrink2(vec2(SIDE, TOP));
        let row = if is_narrow {
            inner.with_max_y(inner.top() + text_height)
        } else {
            inner
        };
        let at = row.left_center() + vec2(10.0, 0.0);
        match words.symbol {
            Some((symbol, color)) => {
                paint_fine_icon(ui.painter(), at, symbol, 20.0, color);
            }
            None => {
                let space = Rect::from_center_size(at, Vec2::splat(20.0));
                paint_spinner(ui.painter(), space, theme.text);
            }
        }
        let words_at = Align2::LEFT_CENTER.anchor_size(row.left_center(), text.size());
        let words_at = words_at.min + vec2(left - SIDE, 0.0);
        ui.painter().galley(words_at, text, theme.text);

        let buttons = inner.with_min_y(inner.bottom() - 32.0);
        let buttons = if is_narrow { buttons } else { inner };
        let builder = UiBuilder::new().id_salt("buttons").max_rect(buttons);
        let builder = builder.layout(Layout::right_to_left(Align::Center));
        let mut beside = ui.new_child(builder);
        beside.spacing_mut().item_spacing.x = 8.0;
        if is_on_home && !status.is_installing() {
            let later = Button::new("Later").look(Look::Quiet).size(Size::Small);
            if later.show(&mut beside).clicked() {
                updates::put_off(cx.backend, latest);
            }
        }
        self.main_button(&mut beside, cx, status, how.is_ok());
        let used = beside.min_rect().width();
        if (used - known).abs() > 0.5 {
            ui.data_mut(|d| d.insert_temp(id, used));
            ui.ctx().request_discard("the update's buttons are wider");
        }
    }

    /// The one that goes on with it, and one for what's new.
    fn main_button(&mut self, ui: &mut Ui, cx: &Cx<'_>, status: &Status, can_install: bool) {
        let (symbol, label) = match status.stage {
            Stage::Idle => (Icon::Download, "Update"),
            Stage::Failed => (Icon::RotateCcw, "Retry"),
            Stage::Ready => (Icon::RefreshCw, "Restart Aniko"),
            Stage::Downloading | Stage::Installing => return,
        };
        let button = Button::new(label).look(Look::Filled).size(Size::Small);
        let is_ready = status.stage == Stage::Ready;
        if (is_ready || can_install) && button.with(symbol).show(ui).clicked() {
            if is_ready {
                cx.backend.restart();
            } else {
                cx.backend.attempt(updates::install);
            }
        }
        let has_news = !status.changes.is_empty() || !status.note.is_empty();
        if status.stage == Stage::Idle && has_news {
            let symbol = if self.is_open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            };
            let news = Button::new("What's new").size(Size::Small).with(symbol);
            if news.show(ui).clicked() {
                self.is_open = !self.is_open;
            }
        }
    }

    /// What's below a line: how far it is, what to type, what's new.
    fn more(&mut self, ui: &mut Ui, cx: &Cx<'_>, status: &Status) {
        if status.is_installing() {
            below_line(ui, |ui| working(ui, status));
        } else if status.stage == Stage::Idle && self.is_open {
            below_line(ui, |ui| changes(ui, status));
        }
        if !status.command.is_empty() {
            below_line(ui, |ui| command(ui, cx, &status.command));
        }
        if status.stage == Stage::Failed && !status.log.is_empty() {
            below_line(ui, |ui| self.output(ui, &status.log));
        }
    }

    fn output(&mut self, ui: &mut Ui, log: &[String]) {
        let symbol = if self.shows_log {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let output = Button::new("Output").look(Look::Quiet).size(Size::Tiny);
        if output.with(symbol).show(ui).clicked() {
            self.shows_log = !self.shows_log;
        }
        if !self.shows_log {
            return;
        }
        ui.add_space(8.0);
        let theme = Theme::of(ui.ctx());
        let frame = egui::Frame::new().stroke(theme.line()).corner_radius(2);
        frame.inner_margin(12).show(ui, |ui| {
            scrolled_at(200.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                let text = RichText::new(log.join("\n")).font(theme::mono(12.0));
                let text = text.line_height(Some(19.5)).color(theme.ink(0.8));
                ui.add(Label::new(text).selectable(true));
            });
        });
    }
}

fn words_of(theme: Theme, status: &Status, latest: &Version, why_not: Option<&String>) -> Words {
    let name = name_of(latest);
    let has_command = !status.command.is_empty();
    let (title, symbol) = match status.stage {
        Stage::Idle => (
            format!("Aniko {name} is available"),
            Some((Icon::CircleArrowUp, theme.text)),
        ),
        Stage::Ready if has_command => (
            format!("Aniko {name} is ready to install"),
            Some((Icon::Download, theme.text)),
        ),
        Stage::Ready => (
            format!("Aniko {name} is installed"),
            Some((Icon::Check, theme.good())),
        ),
        Stage::Failed => (
            "Aniko couldn't be updated".to_owned(),
            Some((Icon::TriangleAlert, theme.bad())),
        ),
        Stage::Downloading | Stage::Installing => (format!("Updating to Aniko {name}"), None),
    };
    let text = if status.stage == Stage::Idle {
        let changes = (status.change_count > 0).then(|| {
            let changes = count(status.change_count, "change");
            format!("{changes} since your version")
        });
        let lines: Vec<_> = changes.into_iter().chain(why_not.cloned()).collect();
        lines.join("\n")
    } else {
        status.message.clone()
    };
    Words {
        title,
        text,
        symbol,
    }
}

fn head_text(ui: &Ui, words: &Words, width: f32) -> std::sync::Arc<egui::Galley> {
    let theme = Theme::of(ui.ctx());
    let line = |font, color, height| TextFormat {
        line_height: Some(height),
        ..TextFormat::simple(font, color)
    };
    let mut job = LayoutJob::default();
    let title = line(theme::medium(16.0), theme.text, 24.0);
    job.append(&words.title, 0.0, title);
    if !words.text.is_empty() {
        let text = line(theme::sans(14.0), theme.muted, 20.0);
        job.append(&format!("\n{}", words.text), 0.0, text);
    }
    job.wrap = TextWrapping::wrap_at_width(width);
    ui.painter().layout_job(job)
}

fn below_line(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    let theme = Theme::of(ui.ctx());
    let width = ui.max_rect().x_range();
    let y = ui.cursor().top() + 0.5;
    ui.painter().hline(width, y, theme.line());
    ui.add_space(1.0);
    let margin = egui::Margin::symmetric(SIDE as i8, TOP as i8);
    egui::Frame::new().inner_margin(margin).show(ui, |ui| {
        ui.set_width(ui.available_width());
        add(ui);
    });
}

fn working(ui: &mut Ui, status: &Status) {
    let size = vec2(ui.available_width(), 4.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    progress_line(ui.painter(), rect, status.progress.unwrap_or_default());
    if let Some(last) = status.log.last() {
        ui.add_space(8.0);
        let color = Theme::of(ui.ctx()).faint;
        let last = RichText::new(last).font(theme::mono(12.0)).color(color);
        ui.add(Label::new(last).truncate());
    }
}

/// To run in a terminal, with a button to copy it.
fn command(ui: &mut Ui, cx: &Cx<'_>, command: &str) {
    let top = ui.cursor().top();
    ui.add_space(6.0);
    line(ui, |ui| {
        let width = ui.available_width() - 84.0;
        ui.allocate_ui(vec2(width, 28.0), |ui| {
            ui.set_width(width);
            let command = RichText::new(command).font(theme::mono(12.0));
            ui.add(Label::new(command).truncate());
        });
        let copy = Button::new("Copy").look(Look::Quiet).size(Size::Tiny);
        if copy.with(Icon::Copy).show(ui).clicked() {
            ui.copy_text(command.to_owned());
            cx.backend.notify(NoticeKind::Success, "Command copied");
        }
    });
    ui.add_space(6.0);
    let y = ui.cursor().top().max(top) + 0.5;
    let line = Stroke::new(1.0, Theme::of(ui.ctx()).strong);
    ui.painter().hline(ui.max_rect().x_range(), y, line);
    ui.add_space(1.0);
}

fn changes(ui: &mut Ui, status: &Status) {
    let theme = Theme::of(ui.ctx());
    let words = |ui: &mut Ui, text: &str, size: f32, color| {
        let text = RichText::new(text).size(size).color(color);
        ui.add(Label::new(text.line_height(Some(20.0))).wrap());
    };
    if !status.note.is_empty() {
        words(ui, &status.note, 14.0, theme.muted);
        ui.add_space(8.0);
    }
    for (index, change) in status.changes.iter().enumerate() {
        if index > 0 {
            ui.add_space(6.0);
        }
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            words(ui, "•", 14.0, theme.faint);
            words(ui, change, 14.0, theme.text);
        });
    }
    let left = status.change_count.saturating_sub(status.changes.len());
    if left > 0 {
        ui.add_space(8.0);
        let more = format!("and {}", count(left, "more change"));
        words(ui, &more, 12.0, theme.faint);
    }
}
