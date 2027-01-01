//! What else there is to know about an anime, and what's like it.

use std::sync::Arc;

use egui::text::{LayoutJob, TextFormat};
use egui::{Color32, CornerRadius, CursorIcon, FontId, Rect, Sense, StrokeKind, Vec2, pos2, vec2};
use lucide_icons::Icon;

use super::order::Order;
use crate::anilist::{CharacterEdge, FuzzyDate, Media, Person, RelationEdge};
use crate::ui::cards::{self, format_name};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Look, Size, fit_text, grid_apart, in_middle, inside, note_word, paint_icon, paint_line,
    paint_middle, paint_picture, row as scrolling_row, words,
};
use crate::util::format::{sentence, thousands};

/// How far the parts are from each other.
const SECTIONS: f32 = 40.0;

pub fn show(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Arc<Media>, order: &mut Order) {
    ui.spacing_mut().item_spacing.y = 0.0;
    facts(ui, media);
    order.show(ui, cx, media.id, SECTIONS);
    rankings(ui, media);
    tags(ui, media);
    characters(ui, cx, media);
    related(ui, cx, media);
    similar(ui, cx, media);
    trailer(ui, cx, media);
}

/// The title of a part, this far above what's in it.
fn title(ui: &mut egui::Ui, text: &str, below: f32) {
    ui.add_space(SECTIONS);
    let color = Theme::of(ui.ctx()).text;
    words(ui, text, theme::bold(18.0), color, 28.0);
    ui.add_space(below);
}

fn facts(ui: &mut egui::Ui, media: &Media) {
    let studios = media.studios.nodes.iter().map(|s| s.name.as_str());
    let length = media
        .duration
        .map_or(String::new(), |m| format!("{m} minutes"));
    let popularity = match media.popularity {
        0 => String::new(),
        people => thousands(people),
    };
    let aired = aired(media.start_date, media.end_date);
    let source = in_title_case(&media.source);
    let mut facts = vec![
        (Icon::Film, "Format", format_name(&media.format)),
        (Icon::Info, "Source", source),
        (Icon::CalendarClock, "Aired", aired),
        (Icon::Users, "Popularity", popularity),
    ];
    let more = [
        (
            Icon::Clapperboard,
            "Studio",
            studios.collect::<Vec<_>>().join(", "),
        ),
        (Icon::Clock, "Episode length", length),
    ];
    facts.extend(more.into_iter().filter(|(.., value)| !value.is_empty()));
    let gap = Vec2::splat(16.0);
    let height = |_| 74.0;
    grid_apart(ui, facts.len(), 300.0, gap, height, |ui, i, rect| {
        fact(ui, &facts[i], rect);
    });
}

fn fact(ui: &egui::Ui, (symbol, name, value): &(Icon, &str, String), rect: Rect) {
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    painter.rect_stroke(rect, 12.0, theme.line(), StrokeKind::Inside);
    let center = rect.left_center() + vec2(35.0, 0.0);
    let tile = Rect::from_center_size(center, Vec2::splat(36.0));
    painter.rect_filled(tile, 8.0, theme.ink(0.05));
    paint_icon(painter, center, *symbol, 18.0, theme.muted);
    let at = pos2(tile.right() + 16.0, rect.top() + 25.0);
    let width = rect.right() - 17.0 - at.x;
    paint_middle(painter, at, name, theme::sans(12.0), theme.faint, width);
    let at = at + vec2(0.0, 20.0);
    let value = if value.is_empty() { "—" } else { value };
    paint_middle(painter, at, value, theme::medium(16.0), theme.text, width);
}

/// `LIGHT_NOVEL` as `Light Novel`.
fn in_title_case(name: &str) -> String {
    let words = name.split('_').map(sentence);
    words.collect::<Vec<_>>().join(" ")
}

/// From when to when, as far as that's known.
fn aired(start: FuzzyDate, end: FuzzyDate) -> String {
    let day = |date: FuzzyDate| {
        let (month, day) = (date.month.unwrap_or(1), date.day.unwrap_or(1));
        Some(format!("{}-{month:02}-{day:02}", date.year?))
    };
    let days = [start, end].into_iter().filter_map(day);
    days.collect::<Vec<_>>().join(" → ")
}

/// Its places in AniList's charts.
fn rankings(ui: &mut egui::Ui, media: &Media) {
    const MOST: usize = 4;
    if media.rankings.is_empty() {
        return;
    }
    let color = Theme::of(ui.ctx()).accent_word();
    ui.add_space(SECTIONS);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().interact_size.y = 16.0;
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for ranking in media.rankings.iter().take(MOST) {
            let year = ranking.year.map_or(String::new(), |y| y.to_string());
            let when = format!("{} {year}", sentence(&ranking.season));
            let (rank, context) = (ranking.rank, &ranking.context);
            let text = format!("#{rank} {context} {}", when.trim());
            note_word(ui, text.trim_end(), color);
        }
    });
}

/// What it's about, without what would give the story away.
fn tags(ui: &mut egui::Ui, media: &Media) {
    const MOST: usize = 18;
    let tags = media.tags.iter().filter(|t| !t.is_media_spoiler);
    let tags: Vec<_> = tags.take(MOST).collect();
    if tags.is_empty() {
        return;
    }
    title(ui, "Tags", 12.0);
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
        for tag in tags {
            show_tag(ui, &tag.name, tag.rank);
        }
    });
}

fn show_tag(ui: &mut egui::Ui, name: &str, rank: Option<i32>) {
    let theme = Theme::of(ui.ctx());
    let mut job = LayoutJob::default();
    let font = theme::sans(14.0);
    let format = |color| TextFormat::simple(font.clone(), color);
    job.append(name, 0.0, format(theme.text));
    if let Some(rank) = rank {
        job.append(&format!(" {rank}%"), 0.0, format(theme.faint));
    }
    let words = ui.painter().layout_job(job);
    let size = vec2(words.size().x + 26.0, 34.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let (ground, line) = (theme.panel, theme.line());
    let painter = ui.painter();
    painter.rect(rect, 8.0, ground, line, StrokeKind::Inside);
    let at = rect.center() - words.size() / 2.0;
    painter.galley(at, words, theme.text);
}

/// Other anime and manga of the same story, and what each is to this one.
fn related(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    const LABEL: f32 = 24.0;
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
    title(ui, "Related", 16.0);
    let theme = Theme::of(ui.ctx());
    let width = cards::poster_width(&cx.settings.ui);
    let size = vec2(width, cards::poster_height(width) + LABEL);
    scrolling_row(ui, "related", edges.len(), size, |ui, i, rect| {
        let edge = edges[i];
        let relation = in_title_case(&edge.relation_type);
        let (font, color) = (theme::medium(12.0), theme.faint);
        paint_line(ui.painter(), rect.min, &relation, font, color, width);
        if let Some(media) = &edge.node {
            let rect = rect.with_min_y(rect.top() + LABEL);
            cards::found_poster(ui, cx, media, rect);
        }
    });
}

/// What's recommended to who liked it.
fn similar(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    let nodes = media.recommendations.nodes.iter();
    let similar = nodes.filter_map(|n| n.media_recommendation.as_ref());
    let hides_adult = cx.settings.ui.hide_adult;
    let similar: Vec<_> = similar.filter(|m| !(m.is_adult && hides_adult)).collect();
    if similar.is_empty() {
        return;
    }
    title(ui, "Recommendations", 16.0);
    let width = cards::poster_width(&cx.settings.ui);
    let size = vec2(width, cards::poster_height(width));
    let name = "recommendations";
    scrolling_row(ui, name, similar.len(), size, |ui, i, rect| {
        cards::found_poster(ui, cx, similar[i], rect);
    });
}

fn characters(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    let characters = &media.characters.edges;
    if characters.is_empty() {
        return;
    }
    title(ui, "Characters", 16.0);
    let gap = Vec2::splat(12.0);
    let height = |_| 82.0;
    grid_apart(ui, characters.len(), 380.0, gap, height, |ui, i, rect| {
        character(ui, cx, &characters[i], rect);
    });
}

/// Who it is on one side, and whose voice on the other.
fn character(ui: &egui::Ui, cx: &mut Cx<'_>, edge: &CharacterEdge, rect: Rect) {
    let inner = rect.shrink(1.0);
    let voice = edge.voice_actors.first();
    let share = if voice.is_some() { 0.55 } else { 1.0 };
    let (left, right) = inner.split_left_right_at_fraction(share);
    let (role, bold) = (sentence(&edge.role), theme::semibold(14.0));
    person(ui, cx, &edge.node, (&role, bold), left, false);
    if let Some(voice) = voice {
        let medium = theme::medium(14.0);
        person(ui, cx, voice, ("Japanese", medium), right, true);
    }
    let line = Theme::of(ui.ctx()).line();
    ui.painter()
        .rect_stroke(rect, 12.0, line, StrokeKind::Inside);
}

fn person(
    ui: &egui::Ui,
    cx: &mut Cx<'_>,
    person: &Person,
    (detail, font): (&str, FontId),
    rect: Rect,
    is_mirrored: bool,
) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(56.0, rect.height());
    // Round where the card is.
    let (picture, corners) = if is_mirrored {
        let corners = CornerRadius {
            ne: 11,
            se: 11,
            ..CornerRadius::ZERO
        };
        let at = rect.right_top() - vec2(size.x, 0.0);
        (Rect::from_min_size(at, size), corners)
    } else {
        let corners = CornerRadius {
            nw: 11,
            sw: 11,
            ..CornerRadius::ZERO
        };
        (Rect::from_min_size(rect.min, size), corners)
    };
    ui.painter().rect_filled(picture, corners, theme.surface);
    let image = &person.image.large;
    paint_picture(ui, cx.images, image, picture, corners, 1.0);
    let width = rect.width() - size.x - 20.0;
    let middle = rect.center().y;
    let lines = [
        (&*person.name.full, font, theme.text, middle - 8.0),
        (detail, theme::sans(12.0), theme.faint, middle + 10.0),
    ];
    for (text, font, color, y) in lines {
        let line = fit_text(ui.painter(), text, font, color, width, 1);
        let x = if is_mirrored {
            picture.left() - 12.0 - line.size().x
        } else {
            picture.right() + 12.0
        };
        let at = pos2(x, y - line.size().y / 2.0);
        ui.painter().galley(at, line, color);
    }
}

fn trailer(ui: &mut egui::Ui, cx: &mut Cx<'_>, media: &Media) {
    let Some(trailer) = &media.trailer else {
        return;
    };
    let Some(address) = trailer.address() else {
        return;
    };
    ui.add_space(SECTIONS);
    let width = ui.available_width().min(576.0);
    let size = vec2(width, width * 9.0 / 16.0);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    let theme = Theme::of(ui.ctx());
    let painter = ui.painter();
    painter.rect_filled(rect, 8.0, theme.surface);
    paint_picture(ui, cx.images, &trailer.thumbnail, rect, 8.0, 1.0);
    painter.rect_filled(rect, 8.0, Color32::from_black_alpha(102));
    let mut is_clicked = response.on_hover_cursor(CursorIcon::PointingHand).clicked();
    let button = Button::new("Watch trailer").look(Look::OnArt);
    let button = button.solid(Icon::Play).size(Size::Usual);
    let middle = Rect::from_center_size(rect.center(), vec2(150.0, 36.0));
    inside(ui, "trailer", middle, |ui| {
        in_middle(ui, "middle", |ui| is_clicked |= button.show(ui).clicked());
    });
    if is_clicked {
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
        assert_eq!(aired(start, end), "2024-01-07 → 2024-03-01");
        assert_eq!(aired(start, FuzzyDate::default()), "2024-01-07");
        assert_eq!(aired(FuzzyDate::default(), FuzzyDate::default()), "");
    }
}
