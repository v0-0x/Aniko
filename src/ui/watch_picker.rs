//! "What should I watch?": an anime of the user's own, by chance.

use std::collections::BTreeSet;

use egui::{Align, Context, Layout, Rect, Sense, vec2};
use lucide_icons::Icon;

use super::cards::format_name;
use super::cx::Cx;
use super::theme::{self, Theme};
use super::widgets::{
    Look, button, dialog, dialog_note, dropdown_of, paint_icon, paint_picture, paragraph,
};
use crate::anilist::{Media, MediaId, Status};
use crate::util::format::{count, plain_text, ranges};
use crate::views::{Card, Home};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum From {
    #[default]
    Planned,
    Paused,
    Watching,
    Library,
}

const FROM: [(From, &str); 4] = [
    (From::Planned, "Planning to watch"),
    (From::Paused, "Paused"),
    (From::Watching, "Watching"),
    (From::Library, "In my library"),
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
enum Length {
    #[default]
    Any,
    Short,
    Long,
    Movie,
}

const LENGTHS: [(Length, &str); 4] = [
    (Length::Any, "Any length"),
    (Length::Short, "Up to 13 episodes"),
    (Length::Long, "Longer"),
    (Length::Movie, "A movie"),
];

impl Length {
    fn fits(self, media: &Media) -> bool {
        let episodes = media.length().unwrap_or(0);
        match self {
            Self::Any => true,
            Self::Movie => media.is_movie(),
            Self::Short => !media.is_movie() && (1..=13).contains(&episodes),
            Self::Long => !media.is_movie() && (episodes == 0 || episodes > 13),
        }
    }
}

#[derive(Default)]
pub struct WatchPicker {
    /// The first with something in it, until one is chosen.
    from: Option<From>,
    length: Length,
    genre: Option<String>,
    picked: Option<Picked>,
}

struct Picked {
    id: MediaId,
    /// The episodes of it that are here.
    here: String,
}

impl Picked {
    fn new(cx: &Cx<'_>, id: MediaId) -> Self {
        let here = ranges(&cx.backend.files().episodes(id));
        Self { id, here }
    }
}

impl WatchPicker {
    /// Says whether it stays open.
    pub fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        let Some(mine) = cx.mine else {
            return true;
        };
        let mut is_done = false;
        let title = "What should I watch?";
        let shown = dialog(ui, "watch picker", title, 590.0, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            dialog_note(ui, "A random pick from your list.");
            let has_some = |from: &From| !self.choices(mine, *from).is_empty();
            let first = FROM.map(|(from, _)| from).into_iter().find(has_some);
            let mut from = self.from.or(first).unwrap_or_default();
            self.filters(ui, mine, &mut from);
            self.from = Some(from);
            ui.add_space(20.0);
            let cards = self.choices(mine, from);
            let position = |id| cards.iter().position(|card| card.media.id == id);
            let picked = self.picked.as_ref().and_then(|picked| position(picked.id));
            let index = picked.or_else(|| {
                let index = random(cards.len())?;
                self.picked = Some(Picked::new(cx, cards[index].media.id));
                Some(index)
            });
            let card = index.map(|index| cards[index]);
            match (card, &self.picked) {
                (Some(card), Some(picked)) => describe(ui, cx, card, &picked.here),
                _ => {
                    ui.add_space(32.0);
                    let text = "Nothing on your list fits. Try another list, length or genre.";
                    let text = egui::RichText::new(text).size(14.0);
                    let muted = Theme::of(ui.ctx()).muted;
                    ui.vertical_centered(|ui| ui.label(text.color(muted)));
                    ui.add_space(32.0);
                }
            }
            ui.add_space(20.0);
            let end = Layout::right_to_left(Align::Center);
            ui.allocate_ui_with_layout(vec2(ui.available_width(), 36.0), end, |ui| {
                let watch =
                    |ui: &mut egui::Ui| button(ui, Look::Filled, None, "Let's watch it").clicked();
                if ui.add_enabled_ui(card.is_some(), watch).inner
                    && let Some(card) = card
                {
                    cx.open_media(&card.media);
                    is_done = true;
                }
                let another = |ui: &mut egui::Ui| {
                    button(ui, Look::Quiet, Some(Icon::Dices), "Another one").clicked()
                };
                if ui.add_enabled_ui(cards.len() > 1, another).inner {
                    // Never the same one again.
                    let step = random(cards.len() - 1).map_or(1, |step| step + 1);
                    let next = cards[(index.unwrap_or_default() + step) % cards.len()];
                    self.picked = Some(Picked::new(cx, next.media.id));
                }
            });
            if !cards.is_empty() {
                ui.add_space(12.0);
                let of = format!("One of {}", cards.len());
                let of = egui::RichText::new(of).size(12.0).line_height(Some(16.0));
                let faint = Theme::of(ui.ctx()).faint;
                ui.with_layout(Layout::top_down(Align::Max), |ui| {
                    ui.label(of.color(faint));
                });
            }
        });
        !is_done && !shown.should_close()
    }

    fn filters(&mut self, ui: &mut egui::Ui, mine: &Home, from: &mut From) {
        const GAP: f32 = 8.0;
        let width = (ui.available_width() - 2.0 * GAP) / 3.0;
        let genres: BTreeSet<&String> = mine
            .lists
            .values()
            .flatten()
            .flat_map(|card| &card.media.genres)
            .collect();
        let genres = genres.into_iter().map(|g| (Some(g.clone()), g.as_str()));
        let genres: Vec<_> = std::iter::once((None, "Any genre")).chain(genres).collect();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = GAP;
            // From another list or of another kind, it's another one.
            let mut is_other = dropdown_of(ui, "from", width, from, &FROM);
            is_other |= dropdown_of(ui, "length", width, &mut self.length, &LENGTHS);
            is_other |= dropdown_of(ui, "genre", width, &mut self.genre, &genres);
            if is_other {
                self.picked = None;
            }
        });
    }

    fn choices<'m>(&self, mine: &'m Home, from: From) -> Vec<&'m Card> {
        let list = |status| mine.lists.get(&status).into_iter().flatten();
        let is_open = |card: &&Card| {
            let status = card.entry.as_ref().map(|e| e.status);
            !matches!(status, Some(Status::Completed | Status::Dropped))
        };
        let cards: Vec<&Card> = match from {
            From::Planned => list(Status::Planning).collect(),
            From::Paused => list(Status::Paused).collect(),
            From::Watching => list(Status::Current)
                .chain(list(Status::Repeating))
                .collect(),
            From::Library => mine.library.iter().filter(is_open).collect(),
        };
        let fits = |card: &&Card| {
            let media = &card.media;
            let has_genre = |genre| media.genres.contains(genre);
            media.status != "NOT_YET_RELEASED"
                && self.length.fits(media)
                && self.genre.as_ref().is_none_or(has_genre)
        };
        cards.into_iter().filter(fits).collect()
    }
}

/// A number below `count`, if there's one.
fn random(count: usize) -> Option<usize> {
    let number = getrandom::u32().unwrap_or_default() as usize;
    number.checked_rem(count)
}

/// `here` are the episodes of it that are in the library.
fn describe(ui: &mut egui::Ui, cx: &mut Cx<'_>, card: &Card, here: &str) {
    let theme = Theme::of(ui.ctx());
    let media = &card.media;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 20.0;
        let (cover, _) = ui.allocate_exact_size(vec2(160.0, 240.0), Sense::hover());
        paint_cover(ui, cx, media, cover);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 8.0);
            ui.spacing_mut().interact_size.y = 20.0;
            let title = cx.title(media);
            paragraph(ui, title, theme::bold(18.0), theme.text, 24.75, usize::MAX);
            let mut facts = vec![format_name(&media.format)];
            let episodes = media.length().filter(|_| !media.is_movie());
            facts.extend(episodes.map(|n| count(n as usize, "episode")));
            facts.extend(media.year().map(|year| year.to_string()));
            facts.extend(media.average_score.map(|score| format!("{score}%")));
            let say = |ui: &mut egui::Ui, text: &str| {
                paragraph(ui, text, theme::sans(14.0), theme.muted, 20.0, 2);
            };
            say(ui, &facts.join(" · "));
            if !media.genres.is_empty() {
                ui.horizontal(|ui| {
                    for genre in media.genres.iter().take(4) {
                        let font = theme::medium(12.0);
                        paragraph(ui, genre, font, theme.muted, 20.0, 1);
                    }
                });
            }
            let progress = card.entry.as_ref().map_or(0, |e| e.progress);
            if progress > 0 {
                say(ui, &format!("You're at episode {progress}."));
            }
            if !here.is_empty() {
                ui.horizontal(|ui| {
                    let (disk, _) = ui.allocate_exact_size(vec2(14.0, 20.0), Sense::hover());
                    let at = disk.center();
                    paint_icon(ui.painter(), at, Icon::HardDrive, 14.0, theme.muted);
                    say(ui, &format!("Episodes {here} downloaded"));
                });
            }
            if let Some(details) = cx.backend.anilist.known_details(media.id) {
                let text = plain_text(&details.description);
                paragraph(ui, &text, theme::sans(14.0), theme.faint, 20.0, 4);
            }
        });
    });
}

fn paint_cover(ui: &egui::Ui, cx: &mut Cx<'_>, media: &Media, rect: Rect) {
    const RADIUS: u8 = 8;
    let theme = Theme::of(ui.ctx());
    ui.painter().rect_filled(rect, RADIUS, theme.surface);
    paint_picture(ui, cx.images, media.cover(), rect, RADIUS, 1.0);
}
