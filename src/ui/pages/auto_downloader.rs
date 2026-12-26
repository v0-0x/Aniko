//! Rules for torrents to download by themselves.

use std::sync::Arc;

use egui::{ComboBox, DragValue, Popup, Rect, ScrollArea, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::{Fetch, Task};
use crate::settings::{Settings, TorrentClientKind};
use crate::torrents::auto::{self, Candidate, Grabbed, Rule, Verdict, Wanted};
use crate::torrents::{self};
use crate::ui::cx::{Action, Cx, Page, Route};
use crate::ui::dialogs::Question;
use crate::ui::media_picker::{MediaPicker, Picked};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Look, button, choices, dialog, empty, heading, icon_button, line, list_row, menu_item, muted,
    name_and_facts, page_title, paint_line, paint_picture, rows, switch, text_field,
};
use crate::util::Result;
use crate::util::format::{ago, count, file_size};

#[derive(Default)]
pub struct AutoDownloaderPage {
    rules: Option<Vec<Rule>>,
    /// The state of things they were read in.
    revision: u64,
    grabbed: Vec<Grabbed>,
    /// The anime the rules are for.
    media: Fetch<Vec<Arc<Media>>>,
    running: Option<Task<()>>,
    editing: Option<Editing>,
    testing: Option<Testing>,
}

/// A rule being changed. Its lists are texts with commas until it's saved.
struct Editing {
    rule: Rule,
    anime: String,
    groups: String,
    resolutions: String,
    terms: String,
    excluded: String,
    providers: Vec<(String, String)>,
    picker: Option<MediaPicker>,
}

struct Testing {
    rule: Rule,
    found: Fetch<Vec<Candidate>>,
}

impl Editing {
    fn new(cx: &Cx<'_>, rule: Rule, anime: String) -> Self {
        Self {
            groups: rule.release_groups.join(", "),
            resolutions: rule.resolutions.join(", "),
            terms: rule.additional_terms.join(", "),
            excluded: rule.exclude_terms.join(", "),
            providers: torrents::providers(cx.backend),
            picker: rule.media_id.eq(&0).then(|| MediaPicker::new("")),
            rule,
            anime,
        }
    }

    fn rule(&self) -> Rule {
        let list = |text: &str| {
            let words = text.split(',').map(str::trim).filter(|w| !w.is_empty());
            words.map(str::to_owned).collect()
        };
        Rule {
            release_groups: list(&self.groups),
            resolutions: list(&self.resolutions),
            additional_terms: list(&self.terms),
            exclude_terms: list(&self.excluded),
            ..self.rule.clone()
        }
    }
}

impl AutoDownloaderPage {
    fn update(&mut self, cx: &Cx<'_>) {
        self.media.poll();
        if self.running.as_ref().and_then(Task::take).is_some() {
            self.running = None;
            self.rules = None;
        }
        let revision = cx.backend.revision();
        if self.rules.is_some() && self.revision == revision {
            return;
        }
        self.revision = revision;
        let db = &cx.backend.db;
        let rules = report(cx, auto::rules(db)).unwrap_or_default();
        self.grabbed = report(cx, auto::grabbed(db)).unwrap_or_default();
        let ids: Vec<MediaId> = rules.iter().map(|r| r.media_id).collect();
        self.media.start(cx.backend.run(move |b| {
            let media = b.anilist.media_batch(&ids);
            Ok(media.into_values().collect())
        }));
        self.rules = Some(rules);
    }

    fn media_of(&self, rule: &Rule) -> Option<&Arc<Media>> {
        let mut media = self.media.get()?.iter();
        media.find(|m| m.id == rule.media_id)
    }

    fn save(&mut self, cx: &Cx<'_>, rule: &Rule) -> bool {
        self.rules = None;
        report(cx, auto::save_rule(&cx.backend.db, rule)).is_some()
    }
}

fn report<T>(cx: &Cx<'_>, result: Result<T>) -> Option<T> {
    result
        .inspect_err(|e| cx.backend.notify(NoticeKind::Error, e.0.clone()))
        .ok()
}

fn run_now(backend: &Arc<Backend>) {
    let (kind, text) = match auto::run(backend) {
        Ok(0) => (NoticeKind::Success, "Nothing new right now".to_owned()),
        Ok(n) => (
            NoticeKind::Success,
            format!("Added {}", count(n, "torrent")),
        ),
        Err(e) => (NoticeKind::Error, e.0),
    };
    backend.notify(kind, text);
}

impl Page for AutoDownloaderPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        content(ui, |ui| {
            page_title(ui, "Auto downloader");
            muted(
                ui,
                "New episodes of anime you choose go to your torrent client.",
            );
            ui.add_space(10.0);
            self.controls(ui, cx);
            if cx.settings.torrent.default_client == TorrentClientKind::None {
                line(ui, |ui| {
                    muted(ui, "There's no torrent client yet.");
                    if button(ui, Look::Word, Some(Icon::Settings), "Choose one").clicked() {
                        cx.open(Route::Settings);
                    }
                });
            }
            ui.add_space(12.0);
            let rules = self.rules.clone().unwrap_or_default();
            if rules.is_empty() {
                let text = "A rule says which releases of an anime to download.";
                empty(ui, Icon::Rss, "No rules yet", text);
            }
            rows(ui, |ui| {
                for rule in &rules {
                    ui.push_id(rule.id, |ui| self.row(ui, cx, rule));
                }
            });
            if !self.grabbed.is_empty() {
                ui.add_space(28.0);
                heading(ui, "Downloaded lately", Some(self.grabbed.len()));
                rows(ui, |ui| {
                    for grabbed in &self.grabbed {
                        let theme = Theme::of(ui.ctx());
                        let (_, rect) = list_row(ui, 38.0, 120.0, |ui| {
                            muted(ui, ago(grabbed.at));
                        });
                        let at = rect.left_center() - vec2(0.0, 9.0);
                        let font = theme::sans(13.5);
                        let width = rect.width();
                        paint_line(ui.painter(), at, &grabbed.name, font, theme.text, width);
                    }
                });
            }
        });
        self.edit_dialog(ui, cx);
        self.test_dialog(ui, cx);
    }
}

impl AutoDownloaderPage {
    fn controls(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        line(ui, |ui| {
            if button(ui, Look::Filled, Some(Icon::Plus), "New rule").clicked() {
                let resolution = &cx.settings.torrent.preferred_resolution;
                let is_any = resolution.is_empty() || resolution == "any";
                let rule = Rule {
                    resolutions: (!is_any).then(|| resolution.clone()).into_iter().collect(),
                    ..Rule::default()
                };
                self.editing = Some(Editing::new(cx, rule, String::new()));
            }
            if self.running.is_some() {
                ui.spinner();
            } else if button(ui, Look::Word, Some(Icon::RefreshCw), "Check now").clicked() {
                self.running = Some(cx.backend.run(run_now));
            }
            ui.add_space(8.0);
            let mut settings: Settings = cx.settings.clone();
            if switch(ui, &mut settings.torrent.auto_downloader).changed() {
                cx.backend.save_settings(settings);
            }
            let minutes = cx.settings.torrent.auto_download_minutes;
            muted(ui, format!("Check every {minutes} minutes"));
        });
    }

    fn row(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, rule: &Rule) {
        let theme = Theme::of(ui.ctx());
        let media = self.media_of(rule).cloned();
        let name = media
            .as_ref()
            .map_or(&*rule.title, |m| cx.title(m))
            .to_owned();
        let (row, rect) = list_row(ui, 88.0, 90.0, |ui| {
            let more = icon_button(ui, Icon::Ellipsis, "More");
            Popup::menu(&more).show(|ui| self.menu(ui, cx, rule, &name));
            let mut rule = rule.clone();
            if switch(ui, &mut rule.enabled).changed() {
                self.save(cx, &rule);
            }
        });
        let cover = Rect::from_min_size(rect.min + vec2(0.0, 12.0), vec2(44.0, 64.0));
        ui.painter().rect_filled(cover, 4.0, theme.surface);
        let strength = if rule.enabled { 1.0 } else { 0.5 };
        if let Some(media) = &media {
            paint_picture(ui, cx.images, media.cover(), cover, 4.0, strength);
        }
        let mut facts = rule.release_groups.clone();
        let resolutions = rule.resolutions.iter();
        facts.extend(resolutions.map(|r| torrents::release::plain_resolution(r)));
        facts.push(match rule.episode_type {
            Wanted::Recent => "New episodes".into(),
            Wanted::All => "All episodes".into(),
        });
        if rule.delay_minutes > 0 {
            facts.push(format!("Waits {} min", rule.delay_minutes));
        }
        let text = rect.with_min_x(cover.right() + 16.0);
        name_and_facts(ui, text, &name, &facts.join(" · "), theme.muted);
        Popup::context_menu(&row).show(|ui| self.menu(ui, cx, rule, &name));
        if row.clicked() {
            self.editing = Some(Editing::new(cx, rule.clone(), name));
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, rule: &Rule, name: &str) {
        if menu_item(ui, Icon::Pencil, "Change it") {
            self.editing = Some(Editing::new(cx, rule.clone(), name.to_owned()));
        }
        if menu_item(ui, Icon::FlaskConical, "Test it") {
            self.test(cx, rule.clone());
        }
        if menu_item(ui, Icon::Trash2, "Delete it…") {
            let question = Question::DeleteRule(rule.id, name.to_owned());
            cx.actions.push(Action::Ask(question));
        }
    }

    fn test(&mut self, cx: &Cx<'_>, rule: Rule) {
        let mut found = Fetch::default();
        let tested = rule.clone();
        found.start(cx.backend.run(move |b| auto::test(b, &tested)));
        self.testing = Some(Testing { rule, found });
    }

    fn edit_dialog(&mut self, ui: &egui::Ui, cx: &mut Cx<'_>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        if let Some(picker) = &mut editing.picker {
            match picker.show(ui.ctx(), cx, "Which anime?") {
                None => return,
                Some(Picked::Media(media)) => {
                    editing.rule.media_id = media.id;
                    editing.anime = cx.title(&media).to_owned();
                    editing.rule.title.clone_from(&media.title.romaji);
                }
                Some(Picked::Nothing) if editing.rule.media_id == 0 => {
                    self.editing = None;
                    return;
                }
                Some(Picked::Nothing) => {}
            }
            editing.picker = None;
        }
        let mut saves = false;
        let mut is_done = false;
        let title = if editing.rule.id == 0 {
            "New rule"
        } else {
            "Change the rule"
        };
        let response = dialog(ui.ctx(), "edit rule", title, 560.0, |ui| {
            editing.fields(ui);
            ui.add_space(12.0);
            line(ui, |ui| {
                saves = button(ui, Look::Filled, Some(Icon::Check), "Save").clicked();
                is_done = button(ui, Look::Word, None, "Cancel").clicked();
            });
        });
        if saves {
            let rule = editing.rule();
            if self.save(cx, &rule) {
                self.editing = None;
            }
        } else if response.should_close() || is_done {
            self.editing = None;
        }
    }

    fn test_dialog(&mut self, ui: &egui::Ui, cx: &Cx<'_>) {
        let Some(testing) = &mut self.testing else {
            return;
        };
        testing.found.poll();
        let mut again = false;
        let mut is_done = false;
        let title = "What the rule would do now";
        let response = dialog(ui.ctx(), "test rule", title, 640.0, |ui| {
            if testing.found.is_loading() {
                ui.spinner();
            } else if let Some(e) = testing.found.error() {
                muted(ui, e.to_string());
            } else if let Some(candidates) = testing.found.get() {
                let is_wanted = |c: &&Candidate| c.verdict == Verdict::Grab;
                let wanted = candidates.iter().filter(is_wanted).count();
                muted(
                    ui,
                    match (candidates.len(), wanted) {
                        (0, _) => "Nothing was found.".to_owned(),
                        (_, 0) => "It wouldn't download anything.".to_owned(),
                        (_, n) => format!("It would download {}.", count(n, "torrent")),
                    },
                );
                ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    rows(ui, |ui| {
                        for candidate in candidates {
                            candidate_row(ui, candidate);
                        }
                    });
                });
            }
            ui.add_space(12.0);
            line(ui, |ui| {
                is_done = button(ui, Look::Filled, None, "Close").clicked();
                again = button(ui, Look::Word, Some(Icon::RefreshCw), "Again").clicked();
            });
        });
        let rule = testing.rule.clone();
        if response.should_close() || is_done {
            self.testing = None;
        } else if again {
            self.test(cx, rule);
        }
    }
}

impl Editing {
    fn fields(&mut self, ui: &mut egui::Ui) {
        const WIDTH: f32 = 300.0;
        let mut picks = false;
        field(ui, "Anime", "", |ui| {
            picks = button(ui, Look::Word, Some(Icon::Pencil), &self.anime).clicked();
        });
        if picks {
            self.picker = Some(MediaPicker::new(&self.anime));
        }
        field(ui, "Title", "What torrents call it.", |ui| {
            text_field(ui, &mut self.rule.title, "", WIDTH);
        });
        field(ui, "Groups", "The most wanted first.", |ui| {
            text_field(ui, &mut self.groups, "SubsPlease, Erai-raws", WIDTH);
        });
        field(ui, "Resolutions", "The most wanted first.", |ui| {
            text_field(ui, &mut self.resolutions, "1080, 720", WIDTH);
        });
        field(ui, "Has to say", "Words, with commas.", |ui| {
            text_field(ui, &mut self.terms, "", WIDTH);
        });
        field(ui, "Mustn't say", "Words, with commas.", |ui| {
            text_field(ui, &mut self.excluded, "", WIDTH);
        });
        field(ui, "Size", "From and to, in MB. 0 for no limit.", |ui| {
            ui.add(DragValue::new(&mut self.rule.max_size_mb).range(0..=1_000_000));
            ui.add(DragValue::new(&mut self.rule.min_size_mb).range(0..=1_000_000));
        });
        field(ui, "Wait", "Minutes, for a more wanted release.", |ui| {
            ui.add(DragValue::new(&mut self.rule.delay_minutes).range(0..=10_000));
        });
        field(ui, "People who share it", "At least.", |ui| {
            ui.add(DragValue::new(&mut self.rule.min_seeders).range(0..=10_000));
        });
        field(ui, "Episodes", "", |ui| {
            let wanted = [
                (Wanted::All, "All that are missing"),
                (Wanted::Recent, "New ones"),
            ];
            choices(ui, &mut self.rule.episode_type, &wanted);
        });
        field(ui, "Search with", "", |ui| {
            let mut providers = self.providers.iter();
            let chosen = providers.find(|(id, _)| *id == self.rule.provider);
            ComboBox::from_id_salt("rule provider")
                .selected_text(chosen.map_or("Nyaa", |(_, name)| name))
                .show_ui(ui, |ui| {
                    for (id, name) in &self.providers {
                        ui.selectable_value(&mut self.rule.provider, id.clone(), name);
                    }
                });
        });
    }
}

/// A part of the rule: what it's called at the left, how it's set at the right.
fn field(ui: &mut egui::Ui, name: &str, help: &str, add: impl FnOnce(&mut egui::Ui)) {
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 40.0);
    let (rect, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let middle = rect.left_center();
    let painter = ui.painter();
    let (font, width) = (theme::medium(13.5), 200.0);
    let up = if help.is_empty() { 9.0 } else { 17.0 };
    paint_line(
        painter,
        middle - vec2(0.0, up),
        name,
        font,
        theme.text,
        width,
    );
    let at = middle + vec2(0.0, 2.0);
    paint_line(painter, at, help, theme::sans(12.0), theme.muted, 230.0);
    let layout = egui::Layout::right_to_left(egui::Align::Center);
    let builder = egui::UiBuilder::new().max_rect(rect).layout(layout);
    ui.scope_builder(builder, add);
}

fn candidate_row(ui: &mut egui::Ui, candidate: &Candidate) {
    let theme = Theme::of(ui.ctx());
    let result = &candidate.result;
    let (text, color) = match &candidate.verdict {
        Verdict::Grab => ("Download", theme.good()),
        Verdict::Skip(reason) => (reason.as_str(), theme.muted),
    };
    let (row, rect) = list_row(ui, 54.0, 140.0, |ui| {
        ui.add_space(12.0);
        ui.label(
            egui::RichText::new(text)
                .font(theme::medium(12.5))
                .color(color),
        );
    });
    let mut facts = Vec::new();
    facts.extend(result.episode_number.map(|n| format!("Episode {n}")));
    facts.push(result.release_group.clone());
    facts.push(result.resolution.clone());
    facts.push(format!("{} seeding", result.seeders));
    if result.size > 0 {
        facts.push(file_size(result.size));
    }
    facts.retain(|fact| !fact.is_empty());
    name_and_facts(ui, rect, &result.name, &facts.join(" · "), theme.muted);
    row.on_hover_text(&result.name);
}
