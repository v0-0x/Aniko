//! The episodes there are to watch online.

use std::sync::Arc;

use egui::Popup;
use lucide_icons::Icon;

use super::act_on;
use crate::anicli::{Mapping, save_mapping};
use crate::anilist::Media;
use crate::backend::NoticeKind;
use crate::jobs::Fetch;
use crate::player::{Online, Play, online_episodes};
use crate::settings::StreamMode;
use crate::ui::cards::{self, EPISODE_WIDTH, episode_card};
use crate::ui::cx::Cx;
use crate::ui::widgets::{Look, button, choices, empty, grid, loading, menu_choice, menu_label};
use crate::util::format::count;
use crate::views::{EntryView, EpisodeView};

/// The episodes ani-cli finds.
#[derive(Default)]
pub struct OnlineTab {
    is_started: bool,
    mode: StreamMode,
    found: Fetch<Online>,
}

impl OnlineTab {
    fn find(&mut self, cx: &Cx<'_>, media: &Arc<Media>, mode: Option<StreamMode>) {
        let media = Arc::clone(media);
        let find = move |b: &Arc<crate::backend::Backend>| online_episodes(b, &media, mode);
        self.found = Fetch::default();
        self.found.start(cx.backend.run(find));
    }

    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
        let media = &view.media;
        if !self.is_started {
            self.is_started = true;
            self.find(cx, media, None);
        }
        if self.found.poll()
            && let Some(online) = self.found.get()
        {
            self.mode = online.mode;
        }
        let modes = [(StreamMode::Sub, "Subtitled"), (StreamMode::Dub, "Dubbed")];
        let mut mode = self.mode;
        ui.horizontal(|ui| {
            if choices(ui, &mut mode, &modes) {
                self.mode = mode;
                if let Err(e) = cx.backend.tracks.save_stream_mode(media.id, mode) {
                    cx.backend.notify(NoticeKind::Error, e.to_string());
                }
                self.find(cx, media, Some(mode));
            }
            self.source(ui, cx, media);
        });
        ui.add_space(8.0);
        let Some(online) = self.found.get() else {
            return match self.found.error() {
                Some(e) => {
                    empty(ui, Icon::CloudOff, "Couldn't look online", &e.to_string());
                    ui.vertical_centered(|ui| {
                        if button(ui, Look::Word, Some(Icon::RefreshCw), "Try again").clicked() {
                            self.find(cx, media, Some(mode));
                        }
                    });
                }
                None => loading(ui),
            };
        };
        if online.episodes.is_empty() {
            return empty(
                ui,
                Icon::SearchX,
                "Not found online",
                "ani-cli has nothing enough like it.",
            );
        }
        let numbers = &online.episodes;
        let episodes: Vec<_> = view
            .episodes
            .iter()
            .filter(|e| numbers.contains(&e.number))
            .collect();
        grid(
            ui,
            episodes.len(),
            EPISODE_WIDTH,
            cards::episode_height,
            |ui, i, rect| {
                // It isn't the file here that would play.
                let episode = EpisodeView {
                    file: None,
                    ..episodes[i].clone()
                };
                if let Some(action) = episode_card(ui, cx, &episode, true, rect) {
                    let play = Play::Online(media.id, episode.number, mode);
                    act_on(cx, view, &episode, action, play);
                }
            },
        );
    }

    /// What it was matched to, and a menu to choose something else.
    fn source(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, media: &Arc<Media>) {
        let Some(online) = self.found.get() else {
            return;
        };
        let matched = &online.matched;
        let chosen = matched.mapping.as_ref();
        let name = chosen.map_or("Choose what it is", |m| m.title.as_str());
        let button = button(ui, Look::Word, Some(Icon::Link2), name);
        let mut picked = None;
        Popup::menu(&button).show(|ui| {
            menu_label(ui, "Found by ani-cli");
            for found in &matched.results {
                let is_on = chosen.is_some_and(|m| m.index == found.index);
                let label = format!(
                    "{} ({})",
                    found.title,
                    count(found.episodes.max(0) as usize, "episode")
                );
                if menu_choice(ui, is_on, &label) {
                    picked = Some(Mapping {
                        query: matched.query.clone(),
                        index: found.index,
                        title: found.title.clone(),
                        score: 1.0,
                        manual: true,
                    });
                }
            }
        });
        if let Some(mapping) = picked {
            if let Err(e) = save_mapping(&cx.backend.db, media.id, self.mode, &mapping) {
                cx.backend.notify(NoticeKind::Error, e.to_string());
            }
            self.find(cx, media, Some(self.mode));
        }
    }
}
