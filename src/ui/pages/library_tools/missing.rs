//! Anime with episodes missing from the library.

use std::sync::Arc;

use egui::{CursorIcon, Rect, pos2, vec2};
use lucide_icons::Icon;

use crate::anilist::Media;
use crate::library::Missing;
use crate::shelf::Shelf;
use crate::ui::cx::{Action, Cx, Route};
use crate::ui::download_missing::downloading;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    context_menu, empty, icon_button, inside, is_unseen, list_row, loading, menu_item, note_word,
    paint_middle, paint_picture,
};
use crate::util::format::ranges;

/// How high a row is, and how much every line after the first two adds.
const HEIGHT: f32 = 89.0;
const MORE: f32 = 22.0;

#[derive(Default)]
pub struct MissingEpisodes {
    /// What they were found in.
    shelf: Option<Arc<Shelf>>,
    /// Those with the most gaps first.
    anime: Vec<(Arc<Media>, Missing)>,
}

impl MissingEpisodes {
    pub fn count(&self) -> usize {
        self.anime.len()
    }

    /// Finds them again when the library changed.
    pub fn update(&mut self, shelf: &Arc<Shelf>) {
        if self.shelf.as_ref().is_some_and(|s| Arc::ptr_eq(s, shelf)) {
            return;
        }
        self.shelf = Some(Arc::clone(shelf));
        self.anime = shelf.missing();
    }

    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        if self.shelf.is_none() {
            return loading(ui);
        }
        if self.anime.is_empty() {
            let text = "No gaps, and no newer episodes to get.";
            return empty(ui, Icon::CircleCheck, "Nothing missing", text);
        }
        let line = Theme::of(ui.ctx()).line();
        let top = ui.cursor().top();
        ui.painter().hline(ui.max_rect().x_range(), top, line);
        ui.spacing_mut().item_spacing.y = 0.0;
        for (media, missing) in &self.anime {
            show_row(ui, cx, media, missing);
        }
    }
}

fn show_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>, missing: &Missing) {
    let theme = Theme::of(ui.ctx());
    let mut lines = Vec::new();
    if !missing.gaps.is_empty() {
        let what = match missing.gaps.len() {
            1 => "episode".to_owned(),
            n => format!("{n} episodes"),
        };
        let text = format!("Missing {what}: {}", ranges(&missing.gaps));
        lines.push((text, theme.warning_link().gamma_multiply(0.85)));
    }
    if !missing.newer.is_empty() {
        let newer = ranges(&missing.newer);
        lines.push((format!("Aired since your last one: {newer}"), theme.muted));
    }
    let coming = downloading(cx.backend, media.id).len();
    let count = lines.len() + usize::from(coming > 0);
    let height = HEIGHT.max(24.0 + count as f32 * MORE + 25.0);
    if is_unseen(ui, height) {
        return;
    }

    let is_online = cx.settings.online_stream.enabled;
    let mut downloads = false;
    let mut finds = false;
    let (row, rect) = list_row(ui, height, 76.0, |ui| {
        ui.spacing_mut().item_spacing.x = 4.0;
        finds = icon_button(ui, Icon::Magnet, "Find torrents").clicked();
        downloads = is_online && icon_button(ui, Icon::Download, "Download").clicked();
    });
    let middle = rect.center().y - 0.5;
    let cover = Rect::from_center_size(pos2(rect.left() + 22.0, middle), vec2(44.0, 64.0));
    ui.painter().rect_filled(cover, 8.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 8.0, 1.0);
    let painter = ui.painter();
    let mut at = pos2(cover.right() + 16.0, middle - count as f32 * MORE / 2.0);
    let width = rect.right() - at.x;
    let title = cx.title(media);
    paint_middle(painter, at, title, theme::medium(16.0), theme.text, width);
    at.y += 24.0;
    for (text, color) in lines {
        paint_middle(painter, at, &text, theme::sans(14.0), color, width);
        at.y += MORE;
    }
    if coming > 0 {
        let space = Rect::from_min_size(at - vec2(0.0, 8.0), vec2(width, 20.0));
        let text = format!("Downloading {coming}");
        let word = inside(ui, ("coming", media.id), space, |ui| {
            note_word(ui, &text, theme.info())
        });
        if word.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            cx.open(Route::Downloads);
        }
    }
    context_menu(&row).show(|ui| {
        downloads |= is_online && menu_item(ui, Icon::Download, "Download");
        finds |= menu_item(ui, Icon::Magnet, "Find torrents");
        if menu_item(ui, Icon::Info, "Anime page") {
            cx.open(Route::Anime(media.id));
        }
    });
    if row.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        cx.open(Route::Anime(media.id));
    }
    if downloads {
        let download = Action::DownloadMissing(Arc::clone(media), missing.clone());
        cx.actions.push(download);
    } else if finds && let Some(first) = missing.first() {
        cx.open(Route::AnimeTorrents(media.id, first));
    }
}
