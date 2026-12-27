//! The top of an anime's or manga's page: what it is, over its art, and where
//! it is on the user's list.

use std::sync::Arc;

use egui::text::CCursorRange;
use egui::{RectAlign, RichText, Sense, StrokeKind, TextEdit, Vec2, vec2};
use lucide_icons::Icon;

use crate::anilist::{EntryUpdate, ListEntry, Media, MediaId, MediaKind, Status};
use crate::ui::cards::format_name;
use crate::ui::cx::{Cx, Route};
use crate::ui::library_menu::{has_own_files, open_folder};
use crate::ui::plugins;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    BAR_HEIGHT, Button, Hint, Item, Look, Size, backdrop, icon_button, menu, menu_choice,
    menu_item, menu_line, note_word, page_margin, paint_picture, paragraph, word_link,
};
use crate::util::format::{count, countdown, plain_text, sentence};

/// Lays a page out over the art of what it's about.
pub fn over_art<R>(
    ui: &mut egui::Ui,
    cx: &mut Cx<'_>,
    media: &Media,
    add: impl FnOnce(&mut egui::Ui, &mut Cx<'_>) -> R,
) -> R {
    let art = ui.max_rect().with_max_y(ui.max_rect().top() + 540.0);
    backdrop(ui, cx.images, media.banner(), art, 0.8);
    let margin = egui::Margin {
        left: page_margin(ui.ctx()) as i8,
        right: page_margin(ui.ctx()) as i8,
        top: BAR_HEIGHT as i8 + 63,
        bottom: 96,
    };
    let frame = egui::Frame::new().inner_margin(margin);
    let shown = frame.show(ui, |ui| {
        ui.add_space(1.0);
        add(ui, cx)
    });
    shown.inner
}

/// The cover, and how tall it makes the head at least.
const COVER: Vec2 = vec2(176.0, 264.0);

#[derive(Default)]
pub struct Head {
    /// All of the description is shown.
    is_expanded: bool,
    /// How tall the words beside the cover are: they end where it does.
    height: f32,
}

impl Head {
    /// `play` adds the button before those of the list, and `more` to the
    /// menu after them; it's what `more` gives that comes back.
    pub fn show(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        media: &Arc<Media>,
        entry: Option<&ListEntry>,
        play: impl FnOnce(&mut egui::Ui, &mut Cx<'_>),
        more: impl FnOnce(&mut egui::Ui) -> bool,
    ) -> bool {
        const GAP: f32 = 16.0;
        let theme = Theme::of(ui.ctx());
        let row = ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = 32.0;
            let (cover, _) = ui.allocate_exact_size(COVER, Sense::hover());
            ui.painter().rect_filled(cover, 8.0, theme.surface);
            paint_picture(ui, cx.images, media.cover(), cover, 8.0, 1.0);
            let line = (1.0, theme.ink(0.1));
            ui.painter()
                .rect_stroke(cover, 8.0, line, StrokeKind::Outside);
            let words = ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                ui.add_space((COVER.y - self.height).max(0.0));
                let top = ui.cursor().top();
                self.about(ui, cx, media);
                ui.add_space(GAP + 5.0);
                let buttons = ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                    play(ui, cx);
                    ui.spacing_mut().item_spacing.x = 4.0;
                    list_buttons(ui, cx, media, entry);
                    let is_asked = more_menu(ui, cx, media, more);
                    ui.spacing_mut().item_spacing.x = 10.0;
                    plugins::buttons(ui, cx, media);
                    is_asked
                });
                let height = ui.min_rect().bottom() - top;
                if (height - self.height).abs() > 0.5 {
                    self.height = height;
                    ui.ctx()
                        .request_discard("the words end where the cover does");
                }
                buttons.inner
            });
            words.inner
        });
        row.inner
    }

    /// The title and what it is.
    fn about(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) {
        const GAP: f32 = 16.0;
        let theme = Theme::of(ui.ctx());
        let title = cx.title(media).to_owned();
        let (font, all) = (theme::bold(44.0), usize::MAX);
        paragraph(ui, &title, font, theme.text, 48.0, all);
        let others = [&media.title.romaji, &media.title.english];
        if let Some(other) = others.into_iter().find(|t| !t.is_empty() && **t != title) {
            ui.add_space(8.0);
            paragraph(ui, other, theme::sans(16.0), theme.ink(0.6), 24.0, all);
        }
        ui.add_space(GAP);
        ui.spacing_mut().interact_size.y = 20.0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            facts(ui, media);
        });
        if !media.genres.is_empty() {
            ui.add_space(GAP);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                genres(ui, cx, media);
            });
        }
        self.description(ui, &plain_text(&media.description));
    }

    fn description(&mut self, ui: &mut egui::Ui, text: &str) {
        /// What's shorter has room on two lines.
        const LONG: usize = 180;
        if text.is_empty() {
            return;
        }
        let theme = Theme::of(ui.ctx());
        ui.add_space(16.0);
        let lines = if self.is_expanded { usize::MAX } else { 2 };
        ui.scope(|ui| {
            ui.set_max_width(ui.available_width().min(768.0));
            let font = theme::sans(15.0);
            paragraph(ui, text, font, theme.ink(0.7), 24.375, lines);
        });
        if text.chars().count() <= LONG {
            return;
        }
        let label = if self.is_expanded {
            "Show less"
        } else {
            "Read more"
        };
        ui.add_space(5.0);
        if word_link(ui, label, theme::medium(14.0), theme.ink(0.8)).clicked() {
            self.is_expanded = !self.is_expanded;
        }
        ui.add_space(2.0);
    }
}

/// The first genres, each a way to more of it.
fn genres(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    let (font, color) = (theme::sans(14.0), Theme::of(ui.ctx()).ink(0.55));
    for (index, genre) in media.genres.iter().take(3).enumerate() {
        if index > 0 {
            ui.label(RichText::new("·").color(color));
        }
        if word_link(ui, genre, font.clone(), color).clicked() {
            cx.open(Route::Genre(media.kind(), genre.clone()));
        }
    }
}

/// The list's status, progress and score.
fn list_buttons(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Arc<Media>, entry: Option<&ListEntry>) {
    let (symbol, label) = match entry {
        Some(entry) => (Icon::Check, entry.status.label(media.kind())),
        None => (Icon::Plus, "Add to list"),
    };
    let status = Button::new(label).with(symbol).then(Icon::ChevronDown);
    let status = if entry.is_some() {
        status.icon_color(Theme::of(ui.ctx()).accent_word())
    } else {
        status
    };
    let status = status.size(Size::Large).show(ui);
    menu(&status).align(RectAlign::BOTTOM_START).show(|ui| {
        for status in Status::ALL {
            let is_on = entry.is_some_and(|e| e.status == status);
            if menu_choice(ui, is_on, status.label(media.kind())) && !is_on {
                cx.backend.move_entry(media, Some(status));
            }
        }
        if entry.is_some() {
            menu_line(ui);
            let remove = Item::new("Remove from list").with(Icon::Trash2);
            if remove.danger().show(ui) {
                cx.backend.move_entry(media, None);
            }
        }
    });
    if entry.is_some() {
        progress_editor(ui, cx, media, entry);
    }
    score_editor(ui, cx, media, entry.map_or(0.0, |e| e.score));
}

fn more_menu(
    ui: &mut egui::Ui,
    cx: &Cx<'_>,
    media: &Media,
    more: impl FnOnce(&mut egui::Ui) -> bool,
) -> bool {
    let button = Button::icon(Icon::Ellipsis, "More").look(Look::Word);
    let button = button.size(Size::Large).wide(38.0).icon_size(20.0).show(ui);
    let menu = menu(&button).align(RectAlign::BOTTOM_START);
    let menu = menu.show(|ui| {
        let open = |ui: &egui::Ui, url| ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        if has_own_files(cx, media.id) && menu_item(ui, Icon::FolderOpen, "Open folder") {
            open_folder(cx, media.id);
        }
        if menu_item(ui, Icon::ExternalLink, "View on AniList") {
            open(ui, media.address());
        }
        if let Some(id) = media.id_mal
            && menu_item(ui, Icon::ExternalLink, "View on MyAnimeList")
        {
            let kind = media.kind().as_str().to_lowercase();
            open(ui, format!("https://myanimelist.net/{kind}/{id}"));
        }
        let is_asked = more(ui);
        plugins::menu_items(ui, cx, media);
        is_asked
    });
    menu.is_some_and(|menu| menu.inner)
}

/// What there's a number of.
fn unit(media: &Media) -> &'static str {
    match media.kind() {
        MediaKind::Anime => "episode",
        MediaKind::Manga => "chapter",
    }
}

pub fn set_progress(cx: &Cx<'_>, media_id: MediaId, progress: i32) {
    cx.backend.update_entry(EntryUpdate {
        media_id,
        progress: Some(progress.max(0)),
        ..EntryUpdate::default()
    });
}

/// The score, format, season and so on, in their colors.
fn facts(ui: &mut egui::Ui, media: &Media) {
    let theme = Theme::of(ui.ctx());
    let plain = theme.ink(0.75);
    let mut facts = Vec::new();
    if let Some(score) = media.mean_score.or(media.average_score) {
        let color = match score {
            80.. => theme.word(0x04_78_57, 0x34_d3_99),
            65..80 => theme.word(0x4d_7c_0f, 0xbe_f2_64),
            50..65 => theme.warning(),
            _ => theme.word(0xbe_12_3c, 0xfb_71_85),
        };
        facts.push((format!("{score}%"), theme::semibold(14.0), color));
    }
    let mut add = |text| facts.push((text, theme::sans(14.0), plain));
    add(format_name(&media.format));
    if let Some(year) = media.year() {
        let season = sentence(&media.season);
        add(format!("{season} {year}").trim().to_owned());
    }
    if media.total_episodes() > 0 {
        add(count(media.total_episodes() as usize, unit(media)));
    }
    if let Some(next) = &media.next_airing_episode {
        let left = countdown(next.airing_at - chrono::Utc::now().timestamp());
        let text = format!("Ep {} in {left}", next.episode);
        facts.push((text, theme::medium(14.0), theme.accent_word()));
    }
    facts.retain(|(fact, ..)| !fact.is_empty());
    for (index, (fact, font, color)) in facts.into_iter().enumerate() {
        if index > 0 {
            ui.label(RichText::new("·").color(theme.ink(0.25)));
        }
        ui.label(RichText::new(fact).font(font).color(color));
    }
    let is_manga = media.kind() == MediaKind::Manga;
    let status = match media.status.as_str() {
        "RELEASING" if is_manga => "Releasing".to_owned(),
        "RELEASING" => "Airing".to_owned(),
        "NOT_YET_RELEASED" => "Upcoming".to_owned(),
        other => sentence(other),
    };
    let color = match media.status.as_str() {
        "RELEASING" => theme.good(),
        _ => theme.muted,
    };
    ui.add_space(4.0);
    note_word(ui, &status, color);
}

/// The change that `progress` being typed or stepped to makes: watching it
/// starts there, and the last one completes it.
fn progress_change(media: &Media, entry: Option<&ListEntry>, progress: i32) -> EntryUpdate {
    let total = media.length().unwrap_or(0);
    let most = if total > 0 { total } else { i32::MAX };
    let progress = progress.clamp(0, most);
    let is_new = entry.is_none_or(|e| e.status == Status::Planning);
    EntryUpdate {
        media_id: media.id,
        progress: Some(progress),
        status: if total > 0 && progress == total {
            Some(Status::Completed)
        } else {
            is_new.then_some(Status::Current)
        },
        ..EntryUpdate::default()
    }
}

/// − 7 / 24 +
fn progress_editor(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Media, entry: Option<&ListEntry>) {
    let progress = entry.map_or(0, |e| e.progress);
    let total = media.length().unwrap_or(0);
    let unit = unit(media);
    let change = |to| cx.backend.update_entry(progress_change(media, entry, to));
    ui.add_space(4.0);
    if icon_button(ui, Icon::Minus, &format!("One {unit} less")).clicked() && progress > 0 {
        change(progress - 1);
    }
    let of = match total {
        0 => " / ?".to_owned(),
        _ => format!(" / {total}"),
    };
    let color = Theme::of(ui.ctx()).faint;
    let of = ui.painter().layout_no_wrap(of, theme::sans(14.0), color);
    let digits = progress.max(1).ilog10() + 1;
    // At least as wide as 64, with both of them in its middle.
    let width = NUMBER * digits.max(2) as f32 + of.size().x;
    let around = ((64.0 - width) / 2.0).max(0.0);
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(around);
        if let Some(typed) = number_field(ui, media, progress) {
            change(typed);
        }
        ui.label(of);
        ui.add_space(around);
    });
    let can_raise = total == 0 || progress < total;
    if icon_button(ui, Icon::Plus, &format!("One {unit} more")).clicked() && can_raise {
        match media.kind() {
            MediaKind::Anime => cx.backend.mark_watched(media.id, progress + 1),
            MediaKind::Manga => cx.backend.mark_read(media.id, progress + 1),
        }
    }
    ui.add_space(4.0);
}

/// How wide a digit is.
const NUMBER: f32 = 9.0;

/// The progress, to type another over. Gives that once it's done.
fn number_field(ui: &mut egui::Ui, media: &Media, progress: i32) -> Option<i32> {
    let id = ui.scope_id().with(("progress", media.id));
    let is_typing = ui.memory(|m| m.has_focus(id));
    let kept: Option<String> = ui.data(|d| d.get_temp(id));
    let mut text = kept
        .filter(|_| is_typing)
        .unwrap_or_else(|| progress.to_string());
    let width = NUMBER * text.len().max(2) as f32;
    let field = TextEdit::singleline(&mut text)
        .id(id)
        .font(theme::semibold(14.0))
        .frame(egui::Frame::NONE)
        .margin(vec2(0.0, 0.0))
        .align(egui::Align2::RIGHT_CENTER)
        .desired_width(width);
    let mut shown = field.show(ui);
    let response = shown.response.response.clone();
    let label = match media.kind() {
        MediaKind::Anime => "Episodes watched",
        MediaKind::Manga => "Chapters read",
    };
    let response = response.hint(label);
    if response.gained_focus() {
        // To type over it.
        let all = CCursorRange::select_all(&shown.galley);
        shown.state.cursor.set_char_range(Some(all));
        shown.state.store(ui.ctx(), id);
    }
    text.retain(|c| c.is_ascii_digit());
    let is_done = response.lost_focus() && !ui.input(|i| i.key_pressed(egui::Key::Escape));
    let typed = text.parse().ok().filter(|typed| *typed != progress);
    ui.data_mut(|d| d.insert_temp(id, text));
    typed.filter(|_| is_done)
}

fn score_editor(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Media, score: f64) {
    let label = if score > 0.0 {
        out_of_ten(score)
    } else {
        "Rate".to_owned()
    };
    let star = Button::new(&label)
        .size(Size::Large)
        .font(12.0)
        .spaced(16.0, 8.0);
    let star = if score > 0.0 {
        star.solid(Icon::Star)
    } else {
        star.with(Icon::Star).icon_color(Theme::of(ui.ctx()).muted)
    };
    let star = star.show(ui);
    menu(&star).align(RectAlign::BOTTOM_START).show(|ui| {
        const WIDE: f32 = 36.0;
        let mut chosen = None;
        ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
        ui.add_space(3.0);
        for row in [[10, 9, 8, 7, 6], [5, 4, 3, 2, 1]] {
            ui.horizontal(|ui| {
                for value in row {
                    let value = f64::from(value) * 10.0;
                    let is_on = (score - value).abs() < 0.5;
                    let look = if is_on { Look::Filled } else { Look::Word };
                    let name = out_of_ten(value);
                    let button = Button::new(&name).look(look).size(Size::Small);
                    if button.wide(WIDE).show(ui).clicked() {
                        chosen = Some(value);
                    }
                }
            });
        }
        ui.add_space(4.0);
        let clear = Button::new("Clear score").look(Look::Quiet);
        let clear = clear.size(Size::Small).font(12.0);
        if clear.wide(WIDE * 5.0 + 16.0).show(ui).clicked() {
            chosen = Some(0.0);
        }
        ui.add_space(3.0);
        if let Some(score) = chosen {
            cx.backend.update_entry(EntryUpdate {
                media_id: media.id,
                score: Some(score),
                ..EntryUpdate::default()
            });
            ui.close();
        }
    });
}

/// A score of 85 as `8.5`, and one of 80 as `8`.
pub fn out_of_ten(score: f64) -> String {
    format!("{}", score.round() / 10.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_moves_between_lists() {
        let media = Media {
            episodes: Some(12),
            ..Media::default()
        };
        let entry = |status| ListEntry {
            status,
            ..ListEntry::default()
        };
        let change = |entry: Option<&ListEntry>, to| {
            let update = progress_change(&media, entry, to);
            (update.progress, update.status)
        };
        assert_eq!(change(None, 3), (Some(3), Some(Status::Current)));
        let planned = entry(Status::Planning);
        assert_eq!(change(Some(&planned), 1), (Some(1), Some(Status::Current)));
        let paused = entry(Status::Paused);
        assert_eq!(change(Some(&paused), -1), (Some(0), None));
        let done = (Some(12), Some(Status::Completed));
        assert_eq!(change(Some(&paused), 99), done);
    }

    #[test]
    fn scores_are_out_of_ten() {
        assert_eq!(out_of_ten(80.0), "8");
        assert_eq!(out_of_ten(85.0), "8.5");
        assert_eq!(out_of_ten(100.0), "10");
    }
}
