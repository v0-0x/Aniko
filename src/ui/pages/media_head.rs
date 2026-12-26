//! The top of an anime's or manga's page: what it is, over its art, and where
//! it is on the user's list.

use std::sync::Arc;

use egui::text::CCursorRange;
use egui::{Label, Popup, RichText, Sense, TextEdit, vec2};
use lucide_icons::Icon;

use crate::anilist::{EntryUpdate, ListEntry, Media, MediaId, MediaKind, Status};
use crate::ui::cards::{format_name, status_menu};
use crate::ui::cx::{Cx, Route};
use crate::ui::plugins;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    BAR_HEIGHT, Look, PAGE_MARGIN, backdrop, button, fit_text, icon_button, menu_item,
    paint_picture,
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
        left: PAGE_MARGIN as i8,
        right: PAGE_MARGIN as i8,
        top: BAR_HEIGHT as i8 + 60,
        bottom: 60,
    };
    let frame = egui::Frame::new().inner_margin(margin);
    frame.show(ui, |ui| add(ui, cx)).inner
}

#[derive(Default)]
pub struct Head {
    /// All of the description is shown.
    is_expanded: bool,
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
        const COVER: egui::Vec2 = vec2(176.0, 264.0);
        let theme = Theme::of(ui.ctx());
        let row = ui.horizontal_top(|ui| {
            let (cover, _) = ui.allocate_exact_size(COVER, Sense::hover());
            ui.painter().rect_filled(cover, 8.0, theme.surface);
            paint_picture(ui, cx.images, media.cover(), cover, 8.0, 1.0);
            ui.add_space(24.0);
            let words = ui.vertical(|ui| {
                ui.set_max_width(ui.available_width().min(860.0));
                ui.spacing_mut().item_spacing.y = 10.0;
                self.about(ui, cx, media);
                ui.add_space(6.0);
                let buttons = ui.horizontal_wrapped(|ui| {
                    play(ui, cx);
                    list_buttons(ui, cx, media, entry);
                    plugins::buttons(ui, cx, media);
                    more_menu(ui, cx, media, more)
                });
                buttons.inner
            });
            words.inner
        });
        row.inner
    }

    /// The title and what it is.
    fn about(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) {
        let theme = Theme::of(ui.ctx());
        let title = cx.title(media).to_owned();
        ui.add(Label::new(RichText::new(&title).font(theme::bold(40.0))).wrap());
        let others = [&media.title.romaji, &media.title.english];
        if let Some(other) = others.into_iter().find(|t| !t.is_empty() && **t != title) {
            ui.label(RichText::new(other).size(15.0).color(theme.ink(0.6)));
        }
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            for (index, (fact, color)) in facts(media, theme).into_iter().enumerate() {
                if index > 0 {
                    ui.label(RichText::new("·").color(theme.ink(0.25)));
                }
                ui.label(RichText::new(fact).color(color));
            }
        });
        ui.horizontal_wrapped(|ui| {
            for genre in media.genres.iter().take(4) {
                let word = RichText::new(genre).size(13.0).color(theme.ink(0.6));
                let word = ui.add(Label::new(word).sense(Sense::click()));
                if word
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    cx.open(Route::Genre(media.kind(), genre.clone()));
                }
            }
        });
        self.description(ui, &plain_text(&media.description));
    }

    fn description(&mut self, ui: &mut egui::Ui, text: &str) {
        if text.is_empty() {
            return;
        }
        let theme = Theme::of(ui.ctx());
        let lines = if self.is_expanded { usize::MAX } else { 2 };
        let (font, color) = (theme::sans(14.5), theme.ink(0.72));
        let width = ui.available_width();
        let galley = fit_text(ui.painter(), text, font, color, width, lines);
        let is_cut = galley.elided;
        ui.label(galley);
        let label = if self.is_expanded {
            "Show less"
        } else {
            "Read more"
        };
        if is_cut || self.is_expanded {
            let word = RichText::new(label).font(theme::medium(13.5));
            let word = ui.add(Label::new(word).sense(Sense::click()));
            if word
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                self.is_expanded = !self.is_expanded;
            }
        }
    }
}

/// The list's status, progress and score.
fn list_buttons(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Arc<Media>, entry: Option<&ListEntry>) {
    let (symbol, label) = match entry {
        Some(entry) => (Icon::ChevronDown, entry.status.label(media.kind())),
        None => (Icon::Plus, "Add to list"),
    };
    let status = button(ui, Look::Word, Some(symbol), label);
    Popup::menu(&status).show(|ui| status_menu(ui, cx, media, entry));
    progress_editor(ui, cx, media, entry);
    score_editor(ui, cx, media, entry.map_or(0.0, |e| e.score));
}

fn more_menu(
    ui: &mut egui::Ui,
    cx: &Cx<'_>,
    media: &Media,
    more: impl FnOnce(&mut egui::Ui) -> bool,
) -> bool {
    let button = icon_button(ui, Icon::Ellipsis, "More");
    let menu = Popup::menu(&button).show(|ui| {
        let open = |ui: &egui::Ui, url| ui.ctx().open_url(egui::OpenUrl::new_tab(url));
        if menu_item(ui, Icon::ExternalLink, "View on AniList") {
            open(ui, media.address());
        }
        if let Some(id) = media.id_mal
            && menu_item(ui, Icon::ExternalLink, "View on MyAnimeList")
        {
            let kind = media.kind().as_str().to_lowercase();
            open(ui, format!("https://myanimelist.net/{kind}/{id}"));
        }
        plugins::menu_items(ui, cx, media);
        more(ui)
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

/// The score, format, season and so on, in their colours.
fn facts(media: &Media, theme: Theme) -> Vec<(String, egui::Color32)> {
    let is_manga = media.kind() == MediaKind::Manga;
    let plain = theme.ink(0.78);
    let mut facts = Vec::new();
    if let Some(score) = media.average_score {
        let color = match score {
            75.. => theme.good(),
            60..75 => theme.text,
            _ => theme.muted,
        };
        facts.push((format!("{score}%"), color));
    }
    facts.push((format_name(&media.format), plain));
    if let Some(year) = media.year() {
        let season = sentence(&media.season);
        facts.push((format!("{season} {year}").trim().to_owned(), plain));
    }
    if media.total_episodes() > 0 {
        facts.push((count(media.total_episodes() as usize, unit(media)), plain));
    }
    if let Some(next) = &media.next_airing_episode {
        let left = countdown(next.airing_at - chrono::Utc::now().timestamp());
        facts.push((format!("Ep {} in {left}", next.episode), theme.accent));
    }
    let status = match media.status.as_str() {
        "RELEASING" if is_manga => ("Releasing".to_owned(), theme.good()),
        "RELEASING" => ("Airing".to_owned(), theme.good()),
        "NOT_YET_RELEASED" => ("Not out yet".to_owned(), theme.muted),
        other => (sentence(other), theme.muted),
    };
    facts.push(status);
    facts.retain(|(fact, _)| !fact.is_empty());
    facts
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
    let step = |ui: &mut egui::Ui, is_on, symbol, tip: &str| {
        let button = |ui: &mut egui::Ui| icon_button(ui, symbol, tip).clicked();
        ui.add_enabled_ui(is_on, button).inner
    };
    let change = |to| cx.backend.update_entry(progress_change(media, entry, to));
    if step(ui, progress > 0, Icon::Minus, &format!("One {unit} less")) {
        change(progress - 1);
    }
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        if let Some(typed) = number_field(ui, media, progress) {
            change(typed);
        }
        let of = match total {
            0 => "/ ?".to_owned(),
            _ => format!("/ {total}"),
        };
        let color = Theme::of(ui.ctx()).faint;
        ui.label(RichText::new(of).font(theme::medium(13.5)).color(color));
    });
    let can_raise = total == 0 || progress < total;
    if step(ui, can_raise, Icon::Plus, &format!("One {unit} more")) {
        match media.kind() {
            MediaKind::Anime => cx.backend.mark_watched(media.id, progress + 1),
            MediaKind::Manga => cx.backend.mark_read(media.id, progress + 1),
        }
    }
}

/// The progress, to type another over. Gives that once it's done.
fn number_field(ui: &mut egui::Ui, media: &Media, progress: i32) -> Option<i32> {
    let id = ui.scope_id().with(("progress", media.id));
    let is_typing = ui.memory(|m| m.has_focus(id));
    let kept: Option<String> = ui.data(|d| d.get_temp(id));
    let mut text = kept
        .filter(|_| is_typing)
        .unwrap_or_else(|| progress.to_string());
    let width = 9.0 * text.len().max(2) as f32;
    let field = TextEdit::singleline(&mut text)
        .id(id)
        .font(theme::medium(13.5))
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
    let response = response.on_hover_text(label);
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
    let star = button(ui, Look::Word, Some(Icon::Star), &label);
    Popup::menu(&star).show(|ui| {
        let mut chosen = None;
        for row in [[10, 9, 8, 7, 6], [5, 4, 3, 2, 1]] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for value in row {
                    let value = f64::from(value) * 10.0;
                    let look = if (score - value).abs() < 0.5 {
                        Look::Chosen
                    } else {
                        Look::Word
                    };
                    let name = out_of_ten(value);
                    let size = vec2(38.0, 36.0);
                    let layout = egui::Layout::centered_and_justified(egui::Direction::TopDown);
                    let button = ui.allocate_ui_with_layout(size, layout, |ui| {
                        button(ui, look, None, &name).clicked()
                    });
                    if button.inner {
                        chosen = Some(value);
                    }
                }
            });
        }
        ui.separator();
        if menu_item(ui, Icon::X, "Clear score") {
            chosen = Some(0.0);
        }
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
