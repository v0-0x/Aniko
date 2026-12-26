//! Anime with episodes missing from the library.

use std::cmp::Reverse;
use std::sync::Arc;

use egui::{Popup, Rect, pos2, vec2};
use lucide_icons::Icon;

use crate::anilist::Media;
use crate::library::Missing;
use crate::shelf::Shelf;
use crate::ui::cx::{Action, Cx, Route};
use crate::ui::download_missing::downloading;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, empty, list_row, loading, menu_item, paint_line, paint_picture, seen_rows,
};
use crate::util::format::ranges;

const HEIGHT: f32 = 84.0;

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
        // What only others have isn't for this computer to complete.
        let own = shelf.anime.iter();
        let own = own.filter(|a| a.files.iter().any(|f| f.host.is_none()));
        let missing = own.map(|anime| {
            let missing = Missing::of(&anime.media, &anime.episodes);
            let missing = missing.wanted(anime.entry.as_ref());
            (Arc::clone(&anime.media), missing)
        });
        self.anime = missing.filter(|(_, m)| !m.is_empty()).collect();
        self.anime
            .sort_by_key(|(_, missing)| Reverse(missing.gaps.len()));
    }

    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        if self.shelf.is_none() {
            return loading(ui);
        }
        if self.anime.is_empty() {
            let text = "No gaps, and nothing newer than what's here.";
            return empty(ui, Icon::CircleCheck, "Nothing missing", text);
        }
        seen_rows(ui, HEIGHT, self.anime.len(), |ui, index| {
            let (media, missing) = &self.anime[index];
            show_row(ui, cx, media, missing);
        });
    }
}

fn show_row(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>, missing: &Missing) {
    let is_online = cx.settings.online_stream.enabled;
    let mut downloads = false;
    let mut finds = false;
    let (row, rect) = list_row(ui, HEIGHT, 270.0, |ui| {
        finds = button(ui, Look::Word, Some(Icon::Magnet), "Find torrents").clicked();
        downloads =
            is_online && button(ui, Look::Word, Some(Icon::Download), "Download…").clicked();
    });
    let theme = Theme::of(ui.ctx());
    let size = vec2(44.0, 64.0);
    let cover = Rect::from_min_size(rect.left_center() - vec2(0.0, size.y / 2.0), size);
    ui.painter().rect_filled(cover, 4.0, theme.surface);
    paint_picture(ui, cx.images, media.cover(), cover, 4.0, 1.0);
    let painter = ui.painter();
    let mut at = pos2(cover.right() + 14.0, rect.center().y - 30.0);
    let width = rect.right() - at.x;
    let title = cx.title(media);
    paint_line(painter, at, title, theme::medium(14.0), theme.text, width);
    at.y += 22.0;
    let mut lines = Vec::new();
    if !missing.gaps.is_empty() {
        lines.push(format!("Missing {}", ranges(&missing.gaps)));
    }
    if !missing.newer.is_empty() {
        lines.push(format!(
            "Out since your last one: {}",
            ranges(&missing.newer)
        ));
    }
    let coming = downloading(cx.backend, media.id).len();
    if coming > 0 {
        lines.push(format!("Downloading {coming}"));
    }
    paint_line(
        painter,
        at,
        &lines.join(" · "),
        theme::sans(12.5),
        theme.muted,
        width,
    );
    Popup::context_menu(&row).show(|ui| {
        downloads |= is_online && menu_item(ui, Icon::Download, "Download…");
        finds |= menu_item(ui, Icon::Magnet, "Find torrents");
        if menu_item(ui, Icon::Info, "Anime page") {
            cx.open(Route::Anime(media.id));
        }
    });
    if row.clicked() {
        cx.open(Route::Anime(media.id));
    }
    if downloads {
        let download = Action::DownloadMissing(Arc::clone(media), missing.clone());
        cx.actions.push(download);
    } else if finds && let Some(first) = missing.first() {
        cx.open(Route::AnimeTorrents(media.id, first));
    }
}
