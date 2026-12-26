//! The top of an anime's or manga's page: what it is, over its art, and where
//! it is on the user's list.

use std::sync::Arc;

use egui::{Label, Popup, RichText, Sense, Slider, vec2};
use lucide_icons::Icon;

use crate::anilist::{EntryUpdate, ListEntry, Media, MediaId, MediaKind};
use crate::ui::cards::{format_name, status_menu};
use crate::ui::cx::{Cx, Route};
use crate::ui::plugins;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    BAR_HEIGHT, Look, PAGE_MARGIN, backdrop, button, fit_text, icon_button, menu_item, menu_label,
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
fn list_buttons(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Media, entry: Option<&ListEntry>) {
    let (symbol, label) = match entry {
        Some(entry) => (Icon::ChevronDown, entry.status.label(media.kind())),
        None => (Icon::Plus, "Add to list"),
    };
    let status = button(ui, Look::Word, Some(symbol), label);
    Popup::menu(&status).show(|ui| status_menu(ui, cx, media, entry));
    if let Some(entry) = entry {
        progress_editor(ui, cx, media, entry.progress);
        score_editor(ui, cx, media, entry.score);
    }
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
        let kind = media.kind().as_str().to_lowercase();
        if menu_item(ui, Icon::ExternalLink, "View on AniList") {
            open(ui, format!("https://anilist.co/{kind}/{}", media.id));
        }
        if let Some(id) = media.id_mal
            && menu_item(ui, Icon::ExternalLink, "View on MyAnimeList")
        {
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

/// − 7 / 24 +
fn progress_editor(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Media, progress: i32) {
    let total = media.length().unwrap_or(0);
    let unit = unit(media);
    let can_lower = progress > 0;
    let lower =
        |ui: &mut egui::Ui| icon_button(ui, Icon::Minus, &format!("One {unit} less")).clicked();
    if ui.add_enabled_ui(can_lower, lower).inner {
        set_progress(cx, media.id, progress - 1);
    }
    let of = if total > 0 {
        total.to_string()
    } else {
        "?".to_owned()
    };
    ui.label(RichText::new(format!("{progress} / {of}")).font(theme::medium(13.5)));
    let can_raise = total == 0 || progress < total;
    let raise =
        |ui: &mut egui::Ui| icon_button(ui, Icon::Plus, &format!("One {unit} more")).clicked();
    if ui.add_enabled_ui(can_raise, raise).inner {
        match media.kind() {
            MediaKind::Anime => cx.backend.mark_watched(media.id, progress + 1),
            MediaKind::Manga => cx.backend.mark_read(media.id, progress + 1),
        }
    }
}

fn score_editor(ui: &mut egui::Ui, cx: &Cx<'_>, media: &Media, score: f64) {
    let label = if score > 0.0 {
        format!("{:.1}", score / 10.0)
    } else {
        "Score".to_owned()
    };
    let star = button(ui, Look::Word, Some(Icon::Star), &label);
    let id = ui.scope_id().with("score");
    Popup::menu(&star)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            // Kept here while it's being dragged: only the result is saved.
            let mut value = ui.data(|d| d.get_temp(id)).unwrap_or(score / 10.0);
            menu_label(ui, "Your score, 0 for none");
            let slider = ui.add(Slider::new(&mut value, 0.0..=10.0).step_by(0.5));
            ui.data_mut(|d| d.insert_temp(id, value));
            if slider.drag_stopped() || (slider.changed() && !slider.dragged()) {
                cx.backend.update_entry(EntryUpdate {
                    media_id: media.id,
                    score: Some(value * 10.0),
                    ..EntryUpdate::default()
                });
            }
        });
}
