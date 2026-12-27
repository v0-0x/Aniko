//! The anime, manga and characters someone likes most.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Rect, Ui, Vec2, vec2};
use lucide_icons::Icon;

use super::open_address;
use super::people::{BELOW, NAME, picture, tile_link};
use crate::anilist::{Character, Profile, character_address};
use crate::ui::cards;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{empty, grid, grid_apart, line_shift, noted_heading};

/// Between its parts, and below their titles.
const BETWEEN: f32 = 40.0;
const BELOW_TITLE: f32 = 16.0;

pub fn show(ui: &mut Ui, cx: &mut Cx<'_>, profile: &Profile) {
    let favorites = &profile.favourites;
    if favorites.are_empty() {
        let text = if profile.is_own {
            "Add them on AniList."
        } else {
            ""
        };
        return empty(ui, Icon::Heart, "No favorites yet", text);
    }
    let width = cards::poster_width(&cx.settings.ui);
    let hides_adult = cx.settings.ui.hide_adult;
    let mut above = 0.0;
    for (name, media) in [("Anime", &favorites.anime), ("Manga", &favorites.manga)] {
        let shown = media.nodes.iter();
        let shown: Vec<_> = shown.filter(|m| !(hides_adult && m.is_adult)).collect();
        if shown.is_empty() {
            continue;
        }
        ui.add_space(above);
        above = BETWEEN;
        noted_heading(ui, name, "");
        ui.add_space(BELOW_TITLE);
        let (count, height) = (shown.len(), cards::poster_height);
        ui.push_id(name, |ui| {
            grid(ui, count, width, height, |ui, index, rect| {
                cards::found_poster(ui, cx, shown[index], rect);
            });
        });
    }
    let characters = &favorites.characters.nodes;
    if characters.is_empty() {
        return;
    }
    ui.add_space(above);
    noted_heading(ui, "Characters", "");
    ui.add_space(BELOW_TITLE);
    let painter = ui.painter().clone();
    let height = |width: f32| {
        let lines = characters.iter().map(|character| {
            let name = character.name.full.clone();
            let font = theme::sans(13.0);
            let name = painter.layout_no_wrap(name, font, egui::Color32::PLACEHOLDER);
            if name.size().x > width { 2.0 } else { 1.0 }
        });
        width + BELOW + NAME * lines.fold(1.0, f32::max)
    };
    let gap = vec2(16.0, 20.0);
    grid_apart(
        ui,
        characters.len(),
        110.0,
        gap,
        height,
        |ui, index, rect| character_tile(ui, cx, &characters[index], rect),
    );
}

fn character_tile(ui: &mut Ui, cx: &mut Cx<'_>, character: &Character, rect: Rect) {
    let name = &character.name.full;
    let response = tile_link(ui, ("character", character.id), name, rect);
    let hover = ui.ctx().animate_bool(response.id, response.hovered());
    ui.scope(|ui| {
        ui.multiply_opacity(1.0 - 0.15 * hover);
        let round = Rect::from_min_size(rect.min, Vec2::splat(rect.width()));
        picture(ui, cx, &character.image.large, round, rect.width() / 2.0);
        let color = Theme::of(ui.ctx()).text;
        let painter = ui.painter();
        let format = TextFormat {
            line_height: Some(NAME),
            ..TextFormat::simple(theme::sans(13.0), color)
        };
        let mut job = LayoutJob::single_section(name.clone(), format);
        job.halign = Align::Center;
        job.wrap.max_width = rect.width();
        job.wrap.max_rows = 2;
        let text = painter.layout_job(job);
        let at = round.center_bottom() + vec2(0.0, BELOW + line_shift(&text, NAME));
        painter.galley(at, text, color);
    });
    if response.clicked() {
        open_address(ui, character_address(character.id));
    }
}
