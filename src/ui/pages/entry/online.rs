//! The episodes there are to watch online.

use std::sync::Arc;

use egui::{Align2, CursorIcon, Role, Sense, WidgetInfo, pos2, vec2};
use lucide_icons::Icon;

use super::act_on;
use super::files::GAPS;
use crate::anicli::AniCli;
use crate::anilist::Media;
use crate::backend::Backend;
use crate::downloads::QUALITIES;
use crate::jobs::Fetch;
use crate::languages::{self, Languages};
use crate::online::{self, ANI_CLI, Choice, Online, Via};
use crate::player::Play;
use crate::programs;
use crate::settings::{Screen, StreamMode};
use crate::ui::cards::{self, EPISODE_WIDTH, EpisodeAction, Offer, episode_card};
use crate::ui::cx::Cx;
use crate::ui::download_missing::queue;
use crate::ui::programs_notice;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Chip, Hint, Look, NumberField, Size, at_end, button, dialog, dialog_buttons,
    dialog_note, dropdown_of, empty, failed, grid_apart, icon_field, in_middle, inside, labeled,
    menu, menu_choice, menu_item, menu_label, menu_line, muted, paint_ending, paint_middle,
    paint_waiting, scrolled_at,
};
use crate::util::format::count;
use crate::views::{EntryView, EpisodeView};

/// How high an episode's picture is.
const STILL: fn(f32) -> f32 = |width| width * 9.0 / 16.0;

#[derive(Default)]
pub struct OnlineTab {
    /// Once the tab was opened.
    via: Option<Via>,
    providers: Vec<(String, String)>,
    /// The program for it isn't there.
    lacks_ani_cli: bool,
    /// The computer whose own it is, if it isn't this one's.
    host: Option<String>,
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

impl Search {
    fn new(cx: &Cx<'_>, media: &Media, via: &Via) -> Self {
        Self {
            text: cx.title(media).to_owned(),
            via: via.clone(),
            looked_in: None,
            found: Fetch::default(),
        }
    }

    fn start(&mut self, cx: &Cx<'_>, media: &Arc<Media>) {
        let via = self.via.clone();
        self.looked_in = Some(via.clone());
        let (media, text) = (Arc::clone(media), self.text.clone());
        let find = move |b: &Arc<Backend>| online::search(b, &media, &via, &text);
        self.found.start(cx.backend.run(find));
    }
}

/// What was chosen above the episodes.
enum Asked {
    Refresh,
    Match,
    /// This one of those that were found.
    Pick(Choice),
    Download,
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
        ui.add_space(GAPS.y - ui.spacing().item_spacing.y);
        self.search_dialog(ui, cx, media);
        if self.lacks_ani_cli {
            if programs_notice::needed(ui, cx, &programs::ANI_CLI) {
                self.find(cx, media, via, false);
            }
            return;
        }
        self.download_dialog(ui, cx, view, &via);

        let Some(online) = self.found.get() else {
            return match self.found.error() {
                Some(e) => {
                    let title = "Couldn't load episodes";
                    if failed(ui, title, &e.to_string(), false) {
                        self.find(cx, media, via, false);
                    }
                }
                None => grid_apart(ui, 6, EPISODE_WIDTH, GAPS, STILL, |ui, _, rect| {
                    paint_waiting(ui, rect, theme::RADIUS);
                }),
            };
        };
        if online.episodes.is_empty() {
            let dub = match via.mode {
                StreamMode::Dub => " in dub",
                StreamMode::Sub => "",
            };
            let text = format!("Nothing on {}{dub}.", self.provider_name(&via));
            empty(ui, Icon::Search, "No match found", &text);
            in_middle(ui, "by hand", |ui| {
                if button(ui, Look::Filled, None, "Search manually").clicked() {
                    self.search = Some(Search::new(cx, media, &via));
                }
            });
            return;
        }
        let episodes = episodes_of(view, online);
        let height = cards::episode_height;
        grid_apart(
            ui,
            episodes.len(),
            EPISODE_WIDTH,
            GAPS,
            height,
            |ui, i, rect| {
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
            },
        );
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
        let uses_other = via.provider == ANI_CLI && !AniCli::is_installed(&cx.settings.ani_cli);
        self.host = if uses_other {
            cx.backend.sharing.ani_cli_from(cx.backend)
        } else {
            None
        };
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

    /// Where to watch it and in which language, what it is there, and what
    /// else there is to do.
    fn controls(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>, view: &EntryView, via: &mut Via) {
        let size = vec2(ui.available_width(), 36.0);
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
        let is_there = self.found.get().is_some_and(|o| !o.episodes.is_empty());
        let notes = self.notes(cx);
        let mut asked = None;
        let end = at_end(ui, rect, |ui| {
            asked = self.more_menu(ui, via, &notes, is_there);
            let save = Button::icon(Icon::Download, "Download episodes").look(Look::Word);
            let save = |ui: &mut egui::Ui| save.show(ui).clicked();
            if ui.add_enabled_ui(is_there, save).inner {
                asked = Some(Asked::Download);
            }
        });
        let words = rect.with_max_x(end - 8.0);
        inside(ui, "from", words, |ui| {
            ui.horizontal(|ui| {
                let name = |(id, name): &(String, String)| {
                    let is_built_in = id == ANI_CLI;
                    let of = if is_built_in { " (built-in)" } else { "" };
                    (id.clone(), format!("{name}{of}"))
                };
                let providers: Vec<_> = self.providers.iter().map(name).collect();
                dropdown_of(ui, "provider", 224.0, &mut via.provider, &providers);
                self.modes(ui, via);
                let is_unsure = self.found.get().is_some_and(|found| found.is_unsure);
                let theme = Theme::of(ui.ctx());
                let small = theme::sans(12.0);
                let mut at = pos2(ui.cursor().left(), words.center().y);
                if is_unsure {
                    let color = theme.warning();
                    let text = "Low match · ";
                    at.x += ui
                        .painter()
                        .text(at, Align2::LEFT_CENTER, text, small.clone(), color)
                        .width();
                }
                let width = words.right() - at.x;
                paint_middle(
                    ui.painter(),
                    at,
                    &notes.join(" · "),
                    small,
                    theme.faint,
                    width,
                );
            });
        });
        match asked {
            Some(Asked::Download) => {
                self.download = Some(DownloadChoice {
                    first: 0,
                    last: 0,
                    quality: cx.settings.ani_cli.quality.clone(),
                });
            }
            Some(Asked::Refresh) => self.find(cx, &view.media, via.clone(), true),
            Some(Asked::Pick(choice)) => self.pick(cx, &view.media, via, &choice),
            Some(Asked::Match) => self.search = Some(Search::new(cx, &view.media, via)),
            None => {}
        }
    }

    /// Subtitled or dubbed, or the only one of them there is.
    fn modes(&self, ui: &mut egui::Ui, via: &mut Via) {
        let languages = self.languages.get().copied().unwrap_or(Languages::BOTH);
        if languages.has(StreamMode::Sub) && languages.has(StreamMode::Dub) {
            both_modes(ui, &mut via.mode);
            return;
        }
        let (name, only) = match via.mode {
            StreamMode::Sub => ("Sub", "with subtitles"),
            StreamMode::Dub => ("Dub", "dubbed"),
        };
        let chip = Chip::new(name).size(Size::Usual).show(ui, true);
        chip.hint(format!("{} only has it {only}", self.provider_name(via)));
    }

    /// What it was matched to there, and what plays it.
    fn notes(&self, cx: &Cx<'_>) -> Vec<String> {
        let mut notes = Vec::new();
        let title = self.found.get().and_then(|found| found.title.as_ref());
        notes.extend(title.map(|title| format!("Matched {title}")));
        let player = match cx.settings.playback.stream_screen {
            Screen::Here => "the in-app player",
            Screen::Mpv => "mpv",
        };
        notes.push(format!("Plays in {player}"));
        notes.extend(self.host.as_ref().map(|host| format!("ani-cli on {host}")));
        notes
    }

    fn more_menu(
        &self,
        ui: &mut egui::Ui,
        via: &Via,
        notes: &[String],
        is_there: bool,
    ) -> Option<Asked> {
        let more = Button::icon(Icon::Ellipsis, "More").look(Look::Word);
        let more = more.loading(self.found.is_loading()).show(ui);
        let mut asked = None;
        menu(&more).show(|ui| {
            for note in notes {
                menu_label(ui, note);
            }
            menu_line(ui);
            if menu_item(ui, Icon::RefreshCw, "Refresh episode list") {
                asked = Some(Asked::Refresh);
            }
            let is_matched = self.found.get().is_some_and(|found| found.title.is_some());
            let label = if is_matched {
                "Change match"
            } else {
                "Find manually"
            };
            if menu_item(ui, Icon::WandSparkles, label) {
                asked = Some(Asked::Match);
            }
            let download = |ui: &mut egui::Ui| menu_item(ui, Icon::Download, "Download episodes");
            if ui.add_enabled_ui(is_there, download).inner {
                asked = Some(Asked::Download);
            }
            let found = self.found.get();
            let Some(found) = found.filter(|found| !found.choices.is_empty()) else {
                return;
            };
            menu_line(ui);
            menu_label(ui, &format!("Found by {}", self.provider_name(via)));
            for choice in &found.choices {
                let is_on = found.title.as_ref() == Some(&choice.title);
                let label = match choice.episodes {
                    0 => choice.title.clone(),
                    episodes => format!("{} · {episodes} eps", choice.title),
                };
                if menu_choice(ui, is_on, &label) {
                    asked = Some(Asked::Pick(choice.clone()));
                }
            }
        });
        asked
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
        let title = "Pick the right anime";
        let response = dialog(ui.ctx(), "search online", title, 512.0, |ui| {
            let mut starts = search.looked_in.is_none();
            ui.horizontal(|ui| {
                let has_dub = online::supports_dub(cx.backend, &search.via.provider);
                let end = if has_dub { 189.0 } else { 84.0 };
                let width = ui.available_width() - end;
                let field = icon_field(ui, Icon::Search, &mut search.text, "Search…", width);
                starts |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if search.looked_in.is_none() {
                    field.request_focus();
                }
                if has_dub {
                    starts |= both_modes(ui, &mut search.via.mode);
                }
                let go = Button::new("Search").look(Look::Filled);
                starts |= go.loading(search.found.is_loading()).show(ui).clicked();
            });
            if starts {
                search.start(cx, media);
            }
            ui.add_space(8.0);
            scrolled_at(400.0).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.spacing_mut().item_spacing.y = 4.0;
                if let Some(e) = search.found.error() {
                    muted(ui, e.to_string());
                }
                let choices = search.found.get().map_or(&[][..], Vec::as_slice);
                for (index, choice) in choices.iter().enumerate() {
                    if choice_row(ui, index, choice) {
                        picked = Some(choice.clone());
                    }
                }
                if search.found.get().is_some() && choices.is_empty() {
                    ui.vertical_centered(|ui| {
                        ui.add_space(24.0);
                        muted(ui, "Nothing found");
                        ui.add_space(24.0);
                    });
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
        let response = dialog(ui.ctx(), "download episodes", title, 512.0, |ui| {
            const GAP: f32 = 16.0;
            let language = via.mode.as_str();
            dialog_note(ui, &format!("Saved to your library folder ({language})."));
            let width = (ui.available_width() - GAP) / 2.0;
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = GAP;
                ui.vertical(|ui| {
                    ui.set_width(width);
                    let field = NumberField::new("first", width, first..=chosen.last);
                    labeled(ui, "From episode", "", |ui| {
                        field.show(ui, &mut chosen.first)
                    });
                });
                ui.vertical(|ui| {
                    ui.set_width(width);
                    let field = NumberField::new("last", width, chosen.first..=last);
                    labeled(ui, "To episode", "", |ui| field.show(ui, &mut chosen.last));
                });
            });
            ui.add_space(GAP - ui.spacing().item_spacing.y);
            let qualities = QUALITIES.map(|(quality, name)| (quality.to_owned(), name));
            let width = ui.available_width();
            labeled(ui, "Quality", "", |ui| {
                dropdown_of(ui, "quality", width, &mut chosen.quality, &qualities)
            });
            let wanted = chosen.first..=chosen.last;
            let numbers: Vec<i32> = numbers
                .iter()
                .copied()
                .filter(|n| wanted.contains(n))
                .collect();
            let label = format!("Download {}", count(numbers.len(), "episode"));
            dialog_buttons(ui, |ui| {
                if button(ui, Look::Filled, Some(Icon::Download), &label).clicked() {
                    queue(cx.backend, &view.media, via, &numbers, &chosen.quality);
                    is_done = true;
                }
                is_done |= button(ui, Look::Quiet, None, "Cancel").clicked();
            });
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

/// Subtitled or dubbed. Says whether that changed.
fn both_modes(ui: &mut egui::Ui, chosen: &mut StreamMode) -> bool {
    let mut changed = false;
    ui.scope(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        for (mode, name) in [(StreamMode::Sub, "Sub"), (StreamMode::Dub, "Dub")] {
            let is_on = *chosen == mode;
            let chip = Chip::new(name).size(Size::Usual).show(ui, is_on);
            if chip.clicked() && !is_on {
                *chosen = mode;
                changed = true;
            }
        }
    });
    changed
}

/// An anime a provider has. Says whether it was picked.
fn choice_row(ui: &mut egui::Ui, index: usize, choice: &Choice) -> bool {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 44.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let row = ui.interact(rect, ui.scope_id().with(index), Sense::click());
    row.widget_info(|| WidgetInfo::labeled(Role::Button, true, &choice.title));
    let painter = ui.painter();
    if row.hovered() || row.has_focus() {
        painter.rect_filled(rect, 10.0, theme.ink(0.06));
    }
    let facts = match choice.episodes {
        0 => String::new(),
        episodes => format!("{episodes} eps"),
    };
    let inner = rect.shrink2(vec2(12.0, 0.0));
    let (at, small) = (inner.right_center(), theme::sans(12.0));
    let facts = paint_ending(painter, at, &facts, small, theme.muted);
    let (at, font) = (inner.left_center(), theme::medium(16.0));
    let width = facts.left() - 12.0 - at.x;
    paint_middle(painter, at, &choice.title, font, theme.text, width);
    row.on_hover_cursor(CursorIcon::PointingHand).clicked()
}
