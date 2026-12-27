//! A manga's chapters, and those that are being downloaded.

use egui::{Color32, CursorIcon, Pos2, Rect, Response, Sense, Vec2, pos2, vec2};
use lucide_icons::Icon;

use super::Act;
use crate::manga::{self, Job, Start, State, Volume};
use crate::providers::Chapter;
use crate::ui::pages::manga_reader::chapter_name;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Hint, Item, card, card_rows, context_menu, fit_text, inside, menu_item, menu_line, paint_icon,
    paint_in_line, paint_spinner,
};
use crate::util::format::count;

/// What the page is made from.
pub struct View<'a> {
    pub provider: &'a str,
    pub chapters: &'a [Chapter],
    pub here: &'a [Volume],
    pub jobs: Vec<Job>,
    pub progress: i32,
}

impl View<'_> {
    pub fn is_read(&self, chapter: &Chapter) -> bool {
        manga::number(&chapter.chapter).is_some_and(|n| n <= f64::from(self.progress))
    }

    pub fn file(&self, chapter: &Chapter) -> Option<&Volume> {
        self.here.iter().find(|v| v.is(chapter, self.provider))
    }

    fn read(&self, chapter: &Chapter) -> Act {
        Act::Read(Start::Chapter {
            provider: self.provider.to_owned(),
            id: chapter.id.clone(),
        })
    }

    /// Those of the provider, the last one first.
    pub fn chapters(&self, ui: &mut egui::Ui, act: &mut Option<Act>) {
        let count = self.chapters.len();
        card_rows(ui, 66.0, count, |ui, index| {
            self.chapter_row(ui, &self.chapters[count - 1 - index], act);
        });
    }

    fn chapter_row(&self, ui: &mut egui::Ui, chapter: &Chapter, act: &mut Option<Act>) {
        let theme = Theme::of(ui.ctx());
        let is_read = self.is_read(chapter);
        let mut facts = Vec::new();
        if !chapter.title.trim().is_empty() && !chapter.chapter.is_empty() {
            facts.push(format!("Ch {}", chapter.chapter));
        }
        facts.push(chapter.scanlator.clone());
        facts.push(chapter.language.to_uppercase());
        facts.push(chapter.updated_at.clone());
        if is_read {
            ui.set_opacity(0.5);
            facts.push("Read".to_owned());
        }
        facts.retain(|fact| !fact.is_empty());

        let file = self.file(chapter);
        let is_it = |job: &&Job| job.is(job.media_id, self.provider, chapter);
        let job = self.jobs.iter().find(is_it);
        let is_coming = job.is_some_and(Job::is_active);
        let end = ui.max_rect().right_center() - vec2(4.0, 0.0);
        let row = row_ground(ui, 4.0 + SIDE);
        let left = match (file, job) {
            (Some(file), _) => {
                let label = match &file.host {
                    Some(host) => format!("On {}", host.name),
                    None => "Downloaded".to_owned(),
                };
                let mark = Mark::Icon(Icon::HardDrive);
                let rect = note(ui, end, mark, &label, theme.good());
                let hint = format!("Downloaded: {}", count(file.pages, "page"));
                ui.interact(rect, row.id.with("downloaded"), Sense::hover())
                    .hint(hint);
                rect.left()
            }
            (None, Some(job)) if is_coming => {
                let text = progress_text(&job.state);
                note(ui, end, Mark::Spinner, &text, theme.muted).left()
            }
            _ => {
                if download_button(ui, end, chapter, job) {
                    *act = Some(Act::Download(chapter.clone()));
                }
                end.x - SIDE
            }
        };
        let words = row.rect.with_max_x(left - 16.0);
        paint_words(ui, words, chapter, &facts.join(" · "), 2.0);

        context_menu(&row).show(|ui| {
            if menu_item(ui, Icon::BookOpen, "Read") {
                *act = Some(self.read(chapter));
            }
            if let Some(file) = file {
                delete_item(ui, chapter, file, act);
            } else if !is_coming && menu_item(ui, Icon::Download, "Download") {
                *act = Some(Act::Download(chapter.clone()));
            }
        });
        if row.clicked() {
            *act = Some(self.read(chapter));
        }
    }

    /// Those that are here, when there are no others.
    pub fn downloaded(&self, ui: &mut egui::Ui, act: &mut Option<Act>) {
        let count = self.chapters.len();
        card_rows(ui, 64.0, count, |ui, index| {
            self.file_row(ui, &self.chapters[count - 1 - index], act);
        });
    }

    fn file_row(&self, ui: &mut egui::Ui, chapter: &Chapter, act: &mut Option<Act>) {
        let theme = Theme::of(ui.ctx());
        let is_it = |file: &&Volume| match chapter.chapter.as_str() {
            "" => chapter.id == file.path.to_string_lossy() || file.chapter.id == chapter.id,
            number => file.chapter.chapter == number,
        };
        let file = self.here.iter().find(is_it);
        let is_read = self.is_read(chapter);
        if is_read {
            ui.set_opacity(0.5);
        }
        let own = file.filter(|file| file.host.is_none());
        let end = ui.max_rect().right_center();
        let end_width = if own.is_some() { SIDE } else { 0.0 };
        let row = row_ground(ui, end_width);
        if let Some(file) = own {
            let rect = Rect::from_center_size(end - vec2(SIDE / 2.0, 0.0), Vec2::splat(SIDE));
            let label = format!("Delete {}", lower_name(chapter));
            if plain_icon(ui, rect, Icon::Trash2, &label, failure_color(theme)) {
                *act = Some(Act::Delete(chapter.clone(), file.path.clone()));
            }
        }
        let (word, color) = if is_read {
            ("Read".to_owned(), theme.good())
        } else {
            (format!("Ch {}", chapter.chapter), theme.muted)
        };
        let at = pos2(end.x - end_width - 4.0, end.y);
        let word = note(ui, at, Mark::None, &word, color);
        let words = row.rect.with_max_x(word.left() - 16.0);
        let facts = file.map_or(String::new(), |file| {
            let size = file.size as f64 / 1_048_576.0;
            let mut facts = format!("{} · {size:.1} MB", count(file.pages, "page"));
            if let Some(host) = &file.host {
                facts += &format!(" · on {}", host.name);
            }
            facts
        });
        paint_words(ui, words, chapter, &facts, 0.0);

        context_menu(&row).show(|ui| {
            if menu_item(ui, Icon::BookOpen, "Read") {
                *act = Some(self.read(chapter));
            }
            if let Some(file) = own {
                delete_item(ui, chapter, file, act);
            }
        });
        if row.clicked() {
            *act = Some(self.read(chapter));
        }
    }

    /// Those that are being downloaded, and those that failed.
    pub fn waiting(&self, ui: &mut egui::Ui, act: &mut Option<Act>) {
        const MOST: usize = 6;
        const STEP: f32 = 26.0;
        let theme = Theme::of(ui.ctx());
        let more = self.jobs.len().saturating_sub(MOST);
        let lines = self.jobs.len().min(MOST) + usize::from(more > 0);
        let rect = card(ui, 54.0 + STEP * lines as f32).shrink(17.0);
        let (at, font) = (rect.min, theme::medium(12.0));
        let painter = ui.painter();
        paint_in_line(painter, at, 18.0, "Downloading", font, theme.muted, 200.0);
        let line_at = |index: usize| at + vec2(0.0, 26.0 + STEP * index as f32);
        for (index, job) in self.jobs.iter().take(MOST).enumerate() {
            let line = Rect::from_min_size(line_at(index), vec2(rect.width(), 20.0));
            inside(ui, ("job", index), line, |ui| job_line(ui, job, act));
        }
        if more > 0 {
            let text = format!("and {more} more");
            let font = theme::sans(14.0);
            let painter = ui.painter();
            let at = line_at(MOST);
            paint_in_line(painter, at, 20.0, &text, font, theme.muted, rect.width());
        }
    }
}

/// How large the buttons at the end of a row are.
const SIDE: f32 = 40.0;

/// What a row is clicked on, all but this much at its end.
fn row_ground(ui: &mut egui::Ui, end: f32) -> Response {
    let rect = ui.max_rect();
    let rect = rect.with_max_x(rect.right() - end);
    let row = ui.interact(rect, ui.scope_id().with("row"), Sense::click());
    if row.hovered() {
        let ground = Theme::of(ui.ctx()).ink(0.03);
        ui.painter().rect_filled(rect, 0.0, ground);
    }
    row.on_hover_cursor(CursorIcon::PointingHand)
}

/// A chapter's name and a line about it, this far below.
fn paint_words(ui: &egui::Ui, rect: Rect, chapter: &Chapter, facts: &str, gap: f32) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    let at = rect.min + vec2(16.0, 12.0);
    let width = rect.right() - at.x;
    let name = chapter_name(chapter);
    paint_in_line(
        painter,
        at,
        24.0,
        &name,
        theme::medium(16.0),
        theme.text,
        width,
    );
    let at = at + vec2(0.0, 24.0 + gap);
    paint_in_line(
        painter,
        at,
        16.0,
        facts,
        theme::sans(12.0),
        theme.faint,
        width,
    );
}

/// What's before a few words.
enum Mark {
    None,
    Icon(Icon),
    Spinner,
}

/// A few small words at the end of a row. Gives where they are.
fn note(ui: &egui::Ui, end: Pos2, mark: Mark, text: &str, color: Color32) -> Rect {
    const EDGE: f32 = 12.0;
    const ICON: f32 = 14.0;
    let painter = ui.painter();
    let font = match mark {
        Mark::None => theme::medium(12.0),
        _ => theme::sans(12.0),
    };
    let words = fit_text(painter, text, font, color, 260.0, 1);
    let gap = match mark {
        Mark::None => -ICON,
        Mark::Icon(_) => 4.0,
        Mark::Spinner => 6.0,
    };
    let size = vec2(ICON + gap + words.size().x, 16.0);
    let rect = Rect::from_center_size(end - vec2(EDGE + size.x / 2.0, 0.0), size);
    let center = rect.left_center() + vec2(ICON / 2.0, 0.0);
    match mark {
        Mark::None => {}
        Mark::Icon(symbol) => paint_icon(painter, center, symbol, ICON, color),
        Mark::Spinner => {
            let space = Rect::from_center_size(center, Vec2::splat(ICON));
            paint_spinner(painter, space, color);
        }
    }
    let at = rect.right_center() - vec2(words.size().x, words.size().y / 2.0);
    painter.galley(at, words, color);
    rect
}

fn failure_color(theme: Theme) -> Color32 {
    theme.word(0xb9_1c_1c, 0xff_a2_a2)
}

/// Has a chapter downloaded, again if that failed. Says whether to.
fn download_button(ui: &mut egui::Ui, end: Pos2, chapter: &Chapter, job: Option<&Job>) -> bool {
    let theme = Theme::of(ui.ctx());
    let rect = Rect::from_center_size(end - vec2(SIDE / 2.0, 0.0), Vec2::splat(SIDE));
    if ui.rect_contains_pointer(rect) {
        ui.painter().rect_filled(rect, 8.0, theme.ink(0.06));
    }
    if let Some(State::Failed(why)) = job.map(|job| &job.state) {
        let failure = format!("Didn't download: {why}");
        return icon_at(
            ui,
            rect,
            Icon::RotateCw,
            &failure,
            [failure_color(theme); 2],
        );
    }
    let label = format!("Download {}", lower_name(chapter));
    plain_icon(ui, rect, Icon::Download, &label, theme.text)
}

/// A chapter in the middle of a sentence.
fn lower_name(chapter: &Chapter) -> String {
    match chapter.chapter.as_str() {
        "" => chapter_name(chapter),
        number => format!("chapter {number}"),
    }
}

fn delete_item(ui: &mut egui::Ui, chapter: &Chapter, file: &Volume, act: &mut Option<Act>) {
    if file.host.is_some() {
        return;
    }
    menu_line(ui);
    let label = format!("Delete {}", lower_name(chapter));
    if Item::new(&label).with(Icon::Trash2).danger().show(ui) {
        *act = Some(Act::Delete(chapter.clone(), file.path.clone()));
    }
}

fn job_line(ui: &mut egui::Ui, job: &Job, act: &mut Option<Act>) {
    let theme = Theme::of(ui.ctx());
    let line = ui.max_rect();
    let name = match job.chapter.chapter.as_str() {
        "" => chapter_name(&job.chapter),
        number => format!("Ch {number}"),
    };
    let button_at = |nth: f32| {
        let center = line.right_center() - vec2(8.0 + 28.0 * nth, 0.0);
        Rect::from_center_size(center, Vec2::splat(16.0))
    };
    let (text, color, buttons) = match &job.state {
        State::Failed(why) => {
            if plain_icon(ui, button_at(0.0), Icon::X, "Forget it", theme.text) {
                *act = Some(Act::Cancel(job.clone()));
            }
            if plain_icon(ui, button_at(1.0), Icon::RotateCw, "Try again", theme.text) {
                *act = Some(Act::Download(job.chapter.clone()));
            }
            (format!("Didn't download: {why}"), failure_color(theme), 2.0)
        }
        state => {
            if plain_icon(ui, button_at(0.0), Icon::X, "Cancel", theme.text) {
                *act = Some(Act::Cancel(job.clone()));
            }
            (progress_text(state), theme.text, 1.0)
        }
    };
    let painter = ui.painter();
    let font = theme::sans(14.0);
    let (at, width) = (line.min, 96.0);
    paint_in_line(painter, at, 20.0, &name, font.clone(), theme.muted, width);
    let at = at + vec2(width + 12.0, 0.0);
    let width = line.right() - 28.0 * buttons - at.x;
    paint_in_line(painter, at, 20.0, &text, font, color, width);
}

/// An icon to click on, without a ground, in the color `lit` under the
/// pointer.
fn plain_icon(ui: &mut egui::Ui, rect: Rect, symbol: Icon, label: &str, lit: Color32) -> bool {
    let muted = Theme::of(ui.ctx()).muted;
    icon_at(ui, rect, symbol, label, [muted, lit])
}

fn icon_at(
    ui: &mut egui::Ui,
    rect: Rect,
    symbol: Icon,
    label: &str,
    [color, lit]: [Color32; 2],
) -> bool {
    let response = ui.interact(rect, ui.scope_id().with(label), Sense::click());
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let color = if response.hovered() { lit } else { color };
    paint_icon(ui.painter(), rect.center(), symbol, 16.0, color);
    let response = response.hint(label);
    response.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

fn progress_text(state: &State) -> String {
    match state {
        State::Waiting => "Waiting".to_owned(),
        State::Loading { of: 0, .. } => "Starting".to_owned(),
        State::Loading { page, of } => format!("{page}/{of}"),
        State::Failed(why) => why.clone(),
    }
}
