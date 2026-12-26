//! What else there is to know about an anime, and what's like it.

use std::sync::Arc;

use egui::{Rect, RichText, pos2, vec2};

use crate::anilist::Media;
use crate::ui::cx::Cx;
use crate::ui::pages::discover::media_row;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{grid, heading, paint_line, paint_picture};
use crate::util::format::sentence;

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) {
    let theme = Theme::of(ui.ctx());
    let studios: Vec<_> = media
        .studios
        .nodes
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    let length = media
        .duration
        .map_or(String::new(), |m| format!("{m} minutes"));
    let started = match (
        media.start_date.year,
        media.start_date.month,
        media.start_date.day,
    ) {
        (Some(y), Some(m), Some(d)) => format!("{y}-{m:02}-{d:02}"),
        (Some(y), ..) => y.to_string(),
        _ => String::new(),
    };
    let facts = [
        ("Studio", studios.join(", ")),
        ("Source", sentence(&media.source)),
        ("Episode length", length),
        ("Started airing", started),
        ("On people's lists", media.popularity.to_string()),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(48.0, 14.0);
        for (name, value) in facts.iter().filter(|(_, value)| !value.is_empty()) {
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(RichText::new(*name).size(12.0).color(theme.faint));
                ui.label(RichText::new(value).font(theme::medium(14.0)));
            });
        }
    });
    ui.add_space(26.0);

    let related: Vec<_> = media
        .relations
        .edges
        .iter()
        .filter_map(|edge| edge.node.clone())
        .filter(|media| media.media_type == "ANIME")
        .collect();
    media_row(ui, cx, "Related", &related);
    let nodes = media.recommendations.nodes.iter();
    let similar: Vec<_> = nodes
        .filter_map(|n| n.media_recommendation.clone())
        .collect();
    media_row(ui, cx, "Recommendations", &similar);
    characters(ui, cx, media);
}

fn characters(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    let theme = Theme::of(ui.ctx());
    let characters = &media.characters.edges;
    if characters.is_empty() {
        return;
    }
    heading(ui, "Characters", None);
    grid(
        ui,
        characters.len(),
        300.0,
        |_| 72.0,
        |ui, i, rect| {
            let edge = &characters[i];
            let picture = Rect::from_min_size(rect.min, vec2(52.0, rect.height()));
            ui.painter()
                .rect_filled(picture, theme::RADIUS, theme.surface);
            paint_picture(
                ui,
                cx.images,
                &edge.node.image.large,
                picture,
                theme::RADIUS,
                1.0,
            );
            let at = pos2(picture.right() + 14.0, rect.top() + 16.0);
            let width = rect.right() - at.x;
            let name = &edge.node.name.full;
            paint_line(
                ui.painter(),
                at,
                name,
                theme::medium(14.0),
                theme.text,
                width,
            );
            let voice = edge.voice_actors.first().map(|v| v.name.full.as_str());
            let role = sentence(&edge.role);
            let detail = voice.map_or(role.clone(), |v| format!("{role} · {v}"));
            let at = at + vec2(0.0, 21.0);
            paint_line(
                ui.painter(),
                at,
                &detail,
                theme::sans(12.5),
                theme.muted,
                width,
            );
        },
    );
}
