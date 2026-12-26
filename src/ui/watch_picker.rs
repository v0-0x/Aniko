//! "What should I watch?": an anime of the user's own, by chance.

use std::collections::BTreeSet;

use egui::{ComboBox, Context, Label, Rect, RichText, Sense, vec2};
use lucide_icons::Icon;

use super::cards::format_name;
use super::cx::Cx;
use super::theme::{self, RADIUS, Theme};
use super::widgets::{Look, button, dialog, fit_text, line, muted, paint_picture};
use crate::anilist::{Media, MediaId, Status};
use crate::util::format::{count, plain_text};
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
    picked: Option<MediaId>,
}

impl WatchPicker {
    /// Says whether it stays open.
    pub fn show(&mut self, ui: &Context, cx: &mut Cx<'_>) -> bool {
        let Some(mine) = cx.mine else {
            return true;
        };
        let mut is_done = false;
        let title = "What should I watch?";
        let shown = dialog(ui, "watch picker", title, 580.0, |ui| {
            ui.spacing_mut().item_spacing.y = 10.0;
            let has_some = |from: &From| !self.choices(mine, *from).is_empty();
            let first = FROM.map(|(from, _)| from).into_iter().find(has_some);
            let mut from = self.from.or(first).unwrap_or_default();
            self.filters(ui, mine, &mut from);
            self.from = Some(from);
            let cards = self.choices(mine, from);
            let position = |id| cards.iter().position(|card| Some(card.media.id) == id);
            let Some(index) = position(self.picked).or_else(|| random(cards.len())) else {
                ui.add_space(20.0);
                muted(
                    ui,
                    "Nothing on your list fits. Try another list, length or genre.",
                );
                ui.add_space(20.0);
                return;
            };
            let card = cards[index];
            self.picked = Some(card.media.id);
            describe(ui, cx, card);
            line(ui, |ui| {
                if button(ui, Look::Filled, Some(Icon::Play), "Let's watch it").clicked() {
                    cx.open_media(&card.media);
                    is_done = true;
                }
                let another = |ui: &mut egui::Ui| {
                    button(ui, Look::Word, Some(Icon::Dices), "Another one").clicked()
                };
                if ui.add_enabled_ui(cards.len() > 1, another).inner {
                    // Never the same one again.
                    let step = random(cards.len() - 1).map_or(1, |step| step + 1);
                    let next = cards[(index + step) % cards.len()];
                    self.picked = Some(next.media.id);
                }
                muted(ui, format!("One of {}", cards.len()));
            });
        });
        !is_done && !shown.should_close()
    }

    fn filters(&mut self, ui: &mut egui::Ui, mine: &Home, from: &mut From) {
        line(ui, |ui| {
            choose(ui, "from", from, &FROM);
            choose(ui, "length", &mut self.length, &LENGTHS);
            let genres: BTreeSet<&String> = mine
                .lists
                .values()
                .flatten()
                .flat_map(|card| &card.media.genres)
                .collect();
            ComboBox::from_id_salt("genre")
                .selected_text(self.genre.as_deref().unwrap_or("Any genre"))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.genre, None, "Any genre");
                    for genre in genres {
                        ui.selectable_value(&mut self.genre, Some(genre.clone()), genre);
                    }
                });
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

fn choose<T: PartialEq + Copy>(
    ui: &mut egui::Ui,
    name: &str,
    chosen: &mut T,
    options: &[(T, &str)],
) {
    let label = options.iter().find(|(option, _)| option == chosen);
    ComboBox::from_id_salt(name)
        .selected_text(label.map_or("", |(_, label)| label))
        .show_ui(ui, |ui| {
            for (option, label) in options {
                ui.selectable_value(chosen, *option, *label);
            }
        });
}

/// A number below `count`, if there's one.
fn random(count: usize) -> Option<usize> {
    let number = getrandom::u32().unwrap_or_default() as usize;
    number.checked_rem(count)
}

fn describe(ui: &mut egui::Ui, cx: &mut Cx<'_>, card: &Card) {
    let theme = Theme::of(ui.ctx());
    let media = &card.media;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 18.0;
        let (cover, _) = ui.allocate_exact_size(vec2(150.0, 225.0), Sense::hover());
        paint_cover(ui, cx, media, cover);
        ui.vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            let title = RichText::new(cx.title(media)).font(theme::bold(18.0));
            ui.add(Label::new(title).wrap());
            let mut facts = vec![format_name(&media.format)];
            let episodes = media.length().filter(|_| !media.is_movie());
            facts.extend(episodes.map(|n| count(n as usize, "episode")));
            facts.extend(media.year().map(|year| year.to_string()));
            facts.extend(media.average_score.map(|score| format!("{score}%")));
            muted(ui, facts.join(" · "));
            muted(ui, media.genres.join(", "));
            let progress = card.entry.as_ref().map_or(0, |e| e.progress);
            if progress > 0 {
                muted(ui, format!("You're at episode {progress}."));
            }
            if card.episodes_here > 0 {
                let here = count(card.episodes_here, "episode");
                muted(ui, format!("{here} in your library"));
            }
            if let Some(details) = cx.backend.anilist.known_details(media.id) {
                let text = plain_text(&details.description);
                let (font, width) = (theme::sans(13.0), ui.available_width());
                let text = fit_text(ui.painter(), &text, font, theme.faint, width, 4);
                let (rect, _) = ui.allocate_exact_size(text.size(), Sense::hover());
                ui.painter().galley(rect.min, text, theme.faint);
            }
        });
    });
}

fn paint_cover(ui: &egui::Ui, cx: &mut Cx<'_>, media: &Media, rect: Rect) {
    let theme = Theme::of(ui.ctx());
    ui.painter().rect_filled(rect, RADIUS, theme.surface);
    paint_picture(ui, cx.images, media.cover(), rect, RADIUS, 1.0);
}
