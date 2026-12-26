//! The episodes there are to watch online.

use std::sync::Arc;

use egui::{DragValue, Popup};
use lucide_icons::Icon;

use super::act_on;
use crate::anilist::Media;
use crate::backend::Backend;
use crate::downloads::{self, QUALITIES};
use crate::jobs::Fetch;
use crate::languages::{self, Languages};
use crate::online::{self, ANI_CLI, Choice, Online, Via};
use crate::player::Play;
use crate::programs;
use crate::settings::StreamMode;
use crate::ui::cards::{self, EPISODE_WIDTH, EpisodeAction, Offer, episode_card};
use crate::ui::cx::Cx;
use crate::ui::download_missing::queue;
use crate::ui::programs_notice;
use crate::ui::widgets::{
    Look, button, choices, dialog, empty, grid, line, loading, menu_choice, menu_item, menu_label,
    muted, text_field,
};
use crate::util::format::count;
use crate::views::{EntryView, EpisodeView};

#[derive(Default)]
pub struct OnlineTab {
    /// Once the tab was opened.
    via: Option<Via>,
    providers: Vec<(String, String)>,
    /// The program for it isn't there.
    lacks_ani_cli: bool,
    found: Fetch<Online>,
    /// Those the provider has it in, once that's known.
    languages: Fetch<Languages>,
    search: Option<Search>,
    download: Option<DownloadChoice>,
}

/// Looking for the anime by hand.
struct Search {
    text: String,
    /// Each language has its own match.
    via: Via,
    /// What was looked in; `None` before anything was.
    looked_in: Option<Via>,
    found: Fetch<Vec<Choice>>,
}

/// Which episodes to download.
struct DownloadChoice {
    first: i32,
    last: i32,
    quality: String,
}

impl OnlineTab {
    pub fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, view: &EntryView) {
        let media = &view.media;
        let mut via = self.via.clone().unwrap_or_else(|| {
            self.providers = online::providers(cx.backend);
            let via = online::via_for(cx.backend, media.id);
            self.find(cx, media, via.clone(), false);
            via
        });
        self.found.poll();
        self.controls(ui, cx, view, &mut via);
        if self.languages.poll()
            && let Some(languages) = self.languages.get()
            && !languages.has(via.mode)
        {
            // Only for this time: it may come later.
            via.mode = via.mode.other();
            self.find(cx, media, via.clone(), false);
        } else if self.via.as_ref() != Some(&via) {
            self.switch(cx, media, via.clone());
        }
        ui.add_space(8.0);
        self.search_dialog(ui, cx, media);
        if self.lacks_ani_cli {
            let text = "Sabiko watches and downloads from its sites with it.";
            if programs_notice::needed(ui, cx, &programs::ANI_CLI, text) {
                self.find(cx, media, via, false);
            }
            return;
        }
        self.download_dialog(ui, cx, view, &via);

        let Some(online) = self.found.get() else {
            return match self.found.error() {
                Some(e) => {
                    empty(ui, Icon::CloudOff, "Couldn't look online", &e.to_string());
                    ui.vertical_centered(|ui| {
                        if button(ui, Look::Word, Some(Icon::RefreshCw), "Try again").clicked() {
                            self.find(cx, media, via, false);
                        }
                    });
                }
                None => loading(ui),
            };
        };
        if online.episodes.is_empty() {
            let text = format!("{} has nothing enough like it.", self.provider_name(&via));
            return empty(ui, Icon::SearchX, "Not found online", &text);
        }
        let episodes = episodes_of(view, online);
        let columns = EPISODE_WIDTH;
        let height = cards::episode_height;
        grid(ui, episodes.len(), columns, height, |ui, i, rect| {
            let offer = Offer::Online;
            match episode_card(ui, cx, media, &episodes, i, offer, rect) {
                Some(EpisodeAction::Download) => {
                    let quality = &cx.settings.ani_cli.quality;
                    queue(cx.backend, media, &via, &[episodes[i].number], quality);
                }
                Some(action) => {
                    let play = |number| Play::Online(media.id, number, via.clone());
                    act_on(cx, media, &episodes, i, action, play);
                }
                None => {}
            }
        });
    }

    /// Watches it there from now on.
    fn switch(&mut self, cx: &Cx<'_>, media: &Arc<Media>, via: Via) {
        let is_other_language = self.via.as_ref().is_some_and(|v| v.mode != via.mode);
        cx.backend
            .report(online::save_via(cx.backend, media.id, &via));
        if is_other_language {
            let chosen = languages::choose(cx.backend, media.id, via.mode);
            cx.backend.report(chosen);
        }
        self.find(cx, media, via, false);
    }

    fn find(&mut self, cx: &Cx<'_>, media: &Arc<Media>, via: Via, refresh: bool) {
        let is_other_provider = self.via.as_ref().is_none_or(|v| v.provider != via.provider);
        if is_other_provider || refresh {
            let (media, provider) = (Arc::clone(media), via.provider.clone());
            self.languages = Fetch::default();
            self.languages.start(
                cx.backend
                    .run(move |b| Ok(languages::of(b, &media, &provider, refresh))),
            );
        }
        self.lacks_ani_cli =
            via.provider == ANI_CLI && cx.backend.sharing.lacks_ani_cli(cx.backend);
        self.via = Some(via.clone());
        self.found = Fetch::default();
        if self.lacks_ani_cli {
            return;
        }
        let media = Arc::clone(media);
        let find = move |b: &Arc<Backend>| online::find(b, &media, via, refresh);
        self.found.start(cx.backend.run(find));
    }

    fn provider_name<'a>(&'a self, via: &'a Via) -> &'a str {
        let provider = self.providers.iter().find(|(id, _)| *id == via.provider);
        provider.map_or(&via.provider, |(_, name)| name)
    }

    /// Where to watch it, in which language, and what it is there.
    fn controls(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, view: &EntryView, via: &mut Via) {
        line(ui, |ui| {
            if self.providers.len() > 1 {
                let name = self.provider_name(via);
                let button = button(ui, Look::Word, Some(Icon::Globe), name);
                Popup::menu(&button).show(|ui| {
                    for (id, name) in &self.providers {
                        if menu_choice(ui, *id == via.provider, name) {
                            via.provider.clone_from(id);
                        }
                    }
                });
            }
            let languages = self.languages.get().copied().unwrap_or(Languages::BOTH);
            let mut modes = vec![(StreamMode::Sub, "Subtitled"), (StreamMode::Dub, "Dubbed")];
            modes.retain(|(mode, _)| languages.has(*mode));
            choices(ui, &mut via.mode, &modes);
            self.source(ui, cx, &view.media, via);
            let has_episodes = self.found.get().is_some_and(|o| !o.episodes.is_empty());
            if has_episodes && button(ui, Look::Word, Some(Icon::Download), "Download…").clicked()
            {
                self.download = Some(DownloadChoice {
                    first: 0,
                    last: 0,
                    quality: cx.settings.ani_cli.quality.clone(),
                });
            }
        });
    }

    /// What it was matched to, and a menu to choose something else.
    fn source(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, media: &Arc<Media>, via: &Via) {
        let Some(found) = self.found.get() else {
            return;
        };
        let name = match &found.title {
            Some(title) => title.clone(),
            None => "Choose what it is".to_owned(),
        };
        let button = button(ui, Look::Word, Some(Icon::Link2), &name);
        let mut picked = None;
        let mut refresh = false;
        let mut search = false;
        Popup::menu(&button).show(|ui| {
            if !found.choices.is_empty() {
                menu_label(ui, &format!("Found by {}", self.provider_name(via)));
            }
            for choice in &found.choices {
                let is_on = found.title.as_ref() == Some(&choice.title);
                if menu_choice(ui, is_on, &choice_label(choice)) {
                    picked = Some(choice.clone());
                }
            }
            search = menu_item(ui, Icon::Search, "Look for it by hand…");
            refresh = menu_item(ui, Icon::RefreshCw, "Look again");
        });
        if found.is_unsure {
            muted(ui, "may be another anime");
        }
        if search {
            self.search = Some(Search {
                text: cx.title(media).to_owned(),
                via: via.clone(),
                looked_in: None,
                found: Fetch::default(),
            });
        }
        if let Some(choice) = picked {
            self.pick(cx, media, via, &choice);
        } else if refresh {
            self.find(cx, media, via.clone(), true);
        }
    }

    fn pick(&mut self, cx: &Cx<'_>, media: &Arc<Media>, via: &Via, choice: &Choice) {
        let chosen = online::choose(cx.backend, media.id, via, choice);
        cx.backend.report(chosen);
        self.switch(cx, media, via.clone());
    }

    fn search_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>, media: &Arc<Media>) {
        let Some(search) = &mut self.search else {
            return;
        };
        search.found.poll();
        let mut picked = None;
        let title = "Which one is it?";
        let response = dialog(ui.ctx(), "search online", title, 460.0, |ui| {
            let field = text_field(ui, &mut search.text, "A title", 420.0);
            let is_entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if online::supports_dub(cx.backend, &search.via.provider) {
                let modes = [(StreamMode::Sub, "Subtitled"), (StreamMode::Dub, "Dubbed")];
                choices(ui, &mut search.via.mode, &modes);
            }
            if search.looked_in.as_ref() != Some(&search.via) || is_entered {
                search.looked_in = Some(search.via.clone());
                field.request_focus();
                let via = search.via.clone();
                let (media, text) = (Arc::clone(media), search.text.clone());
                let find = move |b: &Arc<Backend>| online::search(b, &media, &via, &text);
                search.found.start(cx.backend.run(find));
            }
            ui.add_space(8.0);
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    if search.found.is_loading() {
                        ui.spinner();
                    } else if let Some(e) = search.found.error() {
                        muted(ui, e.to_string());
                    } else if let Some(choices) = search.found.get() {
                        if choices.is_empty() {
                            muted(ui, "Nothing found.");
                        }
                        for choice in choices {
                            if menu_item(ui, None, &choice_label(choice)) {
                                picked = Some(choice.clone());
                            }
                        }
                    }
                });
        });
        let via = search.via.clone();
        if response.should_close() || picked.is_some() {
            self.search = None;
        }
        if let Some(choice) = picked {
            self.pick(cx, media, &via, &choice);
        }
    }

    fn download_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>, view: &EntryView, via: &Via) {
        let (Some(chosen), Some(online)) = (&mut self.download, self.found.get()) else {
            return;
        };
        let numbers: Vec<i32> = online
            .episodes
            .iter()
            .filter(|e| e.number.fract() == 0.0)
            .map(|e| e.number as i32)
            .collect();
        let (first, last) = match (numbers.iter().min(), numbers.iter().max()) {
            (Some(first), Some(last)) => (*first, *last),
            _ => return self.download = None,
        };
        if chosen.last == 0 {
            chosen.last = last;
            chosen.first = (view.progress() + 1).clamp(first, last);
        }
        let mut is_done = false;
        let title = "Download episodes";
        let response = dialog(ui.ctx(), "download episodes", title, 400.0, |ui| {
            let language = downloads::mode_name(via.mode).to_lowercase();
            muted(ui, format!("To your library, {language}."));
            ui.add_space(6.0);
            line(ui, |ui| {
                ui.label("From");
                ui.add(DragValue::new(&mut chosen.first).range(first..=chosen.last));
                ui.label("to");
                ui.add(DragValue::new(&mut chosen.last).range(chosen.first..=last));
            });
            let qualities = QUALITIES.map(|(quality, name)| (quality.to_owned(), name));
            choices(ui, &mut chosen.quality, &qualities);
            ui.add_space(10.0);
            let wanted = chosen.first..=chosen.last;
            let numbers: Vec<i32> = numbers
                .iter()
                .copied()
                .filter(|n| wanted.contains(n))
                .collect();
            let label = format!("Download {}", count(numbers.len(), "episode"));
            if button(ui, Look::Filled, Some(Icon::Download), &label).clicked() {
                queue(cx.backend, &view.media, via, &numbers, &chosen.quality);
                is_done = true;
            }
        });
        if response.should_close() || is_done {
            self.download = None;
        }
    }
}

/// The episodes a provider has, with what's known of them.
fn episodes_of(view: &EntryView, online: &Online) -> Vec<EpisodeView> {
    let whole = online.episodes.iter().filter(|e| e.number.fract() == 0.0);
    whole
        .map(|found| {
            let number = found.number as i32;
            let known = view.episodes.iter().find(|e| e.number == number);
            let mut episode = known.cloned().unwrap_or_else(|| EpisodeView {
                number,
                has_aired: true,
                is_watched: number <= view.progress(),
                ..EpisodeView::default()
            });
            // It isn't the file here that would play.
            episode.file = None;
            if episode.title.is_empty() {
                episode.title.clone_from(&found.title);
            }
            episode
        })
        .collect()
}

fn choice_label(choice: &Choice) -> String {
    match choice.episodes {
        0 => choice.title.clone(),
        n => format!("{} ({})", choice.title, count(n.max(0) as usize, "episode")),
    }
}
