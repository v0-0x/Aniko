//! What else there is to know about an anime, and what's like it.

use std::sync::Arc;

use chrono::NaiveDate;
use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CursorIcon, FontId, Label, Rect, Role, Sense, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use crate::anilist::{CharacterEdge, FuzzyDate, Media, Person, RelationEdge};
use crate::ui::cards::{self, format_name};
use crate::ui::cx::Cx;
use crate::ui::pages::discover::media_row;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    fit_text, grid, heading, paint_icon, paint_line, paint_picture, row as scrolling_row,
};
use crate::util::format::{sentence, thousands};

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>) {
    facts(ui, media);
    ui.add_space(26.0);
    rankings(ui, media);
    tags(ui, media);
    characters(ui, cx, media);
    related(ui, cx, media);
    let nodes = media.recommendations.nodes.iter();
    let similar: Vec<_> = nodes
        .filter_map(|n| n.media_recommendation.clone())
        .collect();
    media_row(ui, cx, "Recommendations", &similar);
    trailer(ui, cx, media);
}

fn facts(ui: &mut egui::Ui, media: &Media) {
    let theme = Theme::of(ui.ctx());
    let studios = media.studios.nodes.iter().map(|s| s.name.as_str());
    let length = media
        .duration
        .map_or(String::new(), |m| format!("{m} minutes"));
    let popularity = match media.popularity {
        0 => String::new(),
        people => format!("{} people", thousands(people)),
    };
    let facts = [
        ("Format", format_name(&media.format)),
        ("Studio", studios.collect::<Vec<_>>().join(", ")),
        ("Source", sentence(&media.source)),
        ("Episode length", length),
        ("Aired", aired(media.start_date, media.end_date)),
        ("On the lists of", popularity),
    ];
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(48.0, 14.0);
        for (name, value) in facts.iter().filter(|(_, value)| !value.is_empty()) {
            let name = (format!("{name}\n"), theme::sans(12.0), theme.faint);
            together(ui, [name, (value.clone(), theme::medium(14.0), theme.text)]);
        }
    });
}

/// Two texts that stay together where a line of them wraps.
fn together(ui: &mut egui::Ui, texts: [(String, FontId, Color32); 2]) {
    let mut job = LayoutJob::default();
    for (text, font, color) in texts {
        job.append(&text, 0.0, TextFormat::simple(font, color));
    }
    ui.add(Label::new(job).extend());
}

/// From when to when, as far as that's known.
fn aired(start: FuzzyDate, end: FuzzyDate) -> String {
    let day = |date: FuzzyDate| {
        let (month, day) = (date.month.unwrap_or(1), date.day.unwrap_or(1));
        let first = NaiveDate::from_ymd_opt(date.year?, month, day)?;
        let format = match (date.month, date.day) {
            (Some(_), Some(_)) => "%b %-d, %Y",
            (Some(_), None) => "%b %Y",
            _ => "%Y",
        };
        Some(first.format(format).to_string())
    };
    match (day(start), day(end)) {
        (Some(start), Some(end)) if start != end => format!("{start} to {end}"),
        (start, _) => start.unwrap_or_default(),
    }
}

/// Its places in AniList's charts.
fn rankings(ui: &mut egui::Ui, media: &Media) {
    const MOST: usize = 4;
    if media.rankings.is_empty() {
        return;
    }
    let theme = Theme::of(ui.ctx());
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(28.0, 8.0);
        for ranking in media.rankings.iter().take(MOST) {
            let year = ranking.year.map_or(String::new(), |y| y.to_string());
            let when = format!("{} {year}", sentence(&ranking.season));
            let place = format!("#{}  ", ranking.rank);
            let text = format!("{} {}", ranking.context, when.trim());
            let place = (place, theme::bold(15.0), theme.accent);
            together(ui, [place, (text, theme::sans(13.5), theme.muted)]);
        }
    });
    ui.add_space(26.0);
}

/// What it's about, without what would give the story away.
fn tags(ui: &mut egui::Ui, media: &Media) {
    const MOST: usize = 18;
    let tags = media.tags.iter().filter(|t| !t.is_media_spoiler);
    let tags: Vec<_> = tags.take(MOST).collect();
    if tags.is_empty() {
        return;
    }
    let theme = Theme::of(ui.ctx());
    heading(ui, "Tags", None);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(22.0, 10.0);
        for tag in tags {
            let rank = tag.rank.map_or(String::new(), |rank| format!("  {rank}%"));
            let name = (tag.name.clone(), theme::sans(14.0), theme.text);
            together(ui, [name, (rank, theme::sans(12.5), theme.faint)]);
        }
    });
    ui.add_space(26.0);
}

/// Other anime and manga of the same story, and what each is to this one.
fn related(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    const LABEL: f32 = 22.0;
    let is_shown = |edge: &&RelationEdge| {
        let hides_adult = cx.settings.ui.hide_adult;
        let related = edge.node.as_ref();
        related.is_some_and(|m| {
            matches!(m.media_type.as_str(), "ANIME" | "MANGA") && !(m.is_adult && hides_adult)
        })
    };
    let edges: Vec<_> = media.relations.edges.iter().filter(is_shown).collect();
    if edges.is_empty() {
        return;
    }
    heading(ui, "Related", None);
    let theme = Theme::of(ui.ctx());
    let width = cards::poster_width(&cx.settings.ui);
    let size = vec2(width, cards::poster_height(width) + LABEL);
    let middle = LABEL + width * 0.75;
    scrolling_row(
        ui,
        "related",
        edges.len(),
        size,
        middle * 2.0,
        |ui, i, rect| {
            let edge = edges[i];
            let relation = sentence(&edge.relation_type);
            let (font, color) = (theme::sans(12.5), theme.faint);
            paint_line(ui.painter(), rect.min, &relation, font, color, width);
            if let Some(media) = &edge.node {
                let rect = rect.with_min_y(rect.top() + LABEL);
                cards::found_poster(ui, cx, media, rect);
            }
        },
    );
    ui.add_space(26.0);
}

fn characters(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    let characters = &media.characters.edges;
    if characters.is_empty() {
        return;
    }
    heading(ui, "Characters", None);
    grid(
        ui,
        characters.len(),
        360.0,
        |_| 72.0,
        |ui, i, rect| character(ui, cx, &characters[i], rect),
    );
    ui.add_space(26.0);
}

/// Who it is on one side, and whose voice on the other.
fn character(ui: &egui::Ui, cx: &mut Cx<'_>, edge: &CharacterEdge, rect: Rect) {
    let (left, right) = rect.split_left_right_at_fraction(0.5);
    person(ui, cx, &edge.node, &sentence(&edge.role), left, false);
    if let Some(voice) = edge.voice_actors.first() {
        person(ui, cx, voice, "Japanese", right, true);
    }
}

fn person(
    ui: &egui::Ui,
    cx: &mut Cx<'_>,
    person: &Person,
    detail: &str,
    rect: Rect,
    is_mirrored: bool,
) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(52.0, rect.height());
    let picture = if is_mirrored {
        Rect::from_min_size(rect.right_top() - vec2(size.x, 0.0), size)
    } else {
        Rect::from_min_size(rect.min, size)
    };
    ui.painter()
        .rect_filled(picture, theme::RADIUS, theme.surface);
    let image = &person.image.large;
    paint_picture(ui, cx.images, image, picture, theme::RADIUS, 1.0);
    let width = rect.width() - size.x - 20.0;
    let lines = [
        (&*person.name.full, theme::medium(13.5), theme.text, 17.0),
        (detail, theme::sans(12.5), theme.muted, 38.0),
    ];
    for (text, font, color, y) in lines {
        let line = fit_text(ui.painter(), text, font, color, width, 1);
        let x = if is_mirrored {
            picture.left() - 12.0 - line.size().x
        } else {
            picture.right() + 12.0
        };
        ui.painter().galley(pos2(x, rect.top() + y), line, color);
    }
}

fn trailer(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    let Some(trailer) = &media.trailer else {
        return;
    };
    let Some(address) = trailer.address() else {
        return;
    };
    heading(ui, "Trailer", None);
    let width = ui.available_width().min(520.0);
    let size = vec2(width, width * 9.0 / 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    response.widget_info(|| WidgetInfo::labeled(Role::Link, true, "Watch the trailer"));
    let theme = Theme::of(ui.ctx());
    ui.painter().rect_filled(rect, theme::RADIUS, theme.surface);
    let strength = if response.hovered() { 0.75 } else { 0.6 };
    let image = &trailer.thumbnail;
    paint_picture(ui, cx.images, image, rect, theme::RADIUS, strength);
    paint_icon(
        ui.painter(),
        rect.center(),
        Icon::Play,
        34.0,
        Color32::WHITE,
    );
    if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
        ui.ctx().open_url(egui::OpenUrl::new_tab(address));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_when_it_aired() {
        let date = |year, month, day| FuzzyDate { year, month, day };
        let start = date(Some(2024), Some(1), Some(7));
        let end = date(Some(2024), Some(3), None);
        assert_eq!(aired(start, end), "Jan 7, 2024 to Mar 2024");
        assert_eq!(aired(start, start), "Jan 7, 2024");
        assert_eq!(aired(start, FuzzyDate::default()), "Jan 7, 2024");
        assert_eq!(aired(FuzzyDate::default(), FuzzyDate::default()), "");
    }
}
