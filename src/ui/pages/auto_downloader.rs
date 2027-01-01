//! Rules for torrents to download by themselves.

use std::sync::Arc;

use egui::{Color32, Rect, RichText, Sense, Stroke, vec2};
use lucide_icons::Icon;

use super::content;
use crate::anilist::{Media, MediaId};
use crate::backend::{Backend, NoticeKind};
use crate::jobs::{Fetch, Task};
use crate::routes::Section;
use crate::settings::TorrentClientKind;
use crate::torrents::auto::{self, Candidate, Grabbed, Rule, Verdict, Wanted};
use crate::torrents::{self};
use crate::ui::cx::{Action, Cx, Page, Route};
use crate::ui::dialogs::Question;
use crate::ui::media_picker::{MediaPicker, Picked};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Hint, Item, Look, button, context_menu, dialog, dialog_buttons, dialog_note,
    dialog_scrolled, dropdown_of, empty, fit_text, group_name, icon_button, inside, labeled,
    lined_rows, link, list_row, menu, menu_item, page_head, paint_line, paint_picture, spinner,
    switch, text_field, words_in_middle,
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
    /// Numbers, or nothing for none.
    sizes: [String; 2],
    delay: String,
    seeders: String,
    providers: Vec<(String, String)>,
    picker: Option<MediaPicker>,
}

struct Testing {
    rule: Rule,
    name: String,
    found: Fetch<Vec<Candidate>>,
}

impl Editing {
    fn new(cx: &Cx<'_>, rule: Rule, anime: String) -> Self {
        let number = |n: i64| if n > 0 { n.to_string() } else { String::new() };
        Self {
            sizes: [number(rule.min_size_mb), number(rule.max_size_mb)],
            delay: number(rule.delay_minutes),
            seeders: rule.min_seeders.to_string(),
            groups: rule.release_groups.join(", "),
            resolutions: rule.resolutions.join(", "),
            terms: rule.additional_terms.join(", "),
            excluded: rule.exclude_terms.join(", "),
            providers: torrents::providers(cx.backend),
            picker: None,
            rule,
            anime,
        }
    }

    fn rule(&self) -> Rule {
        let list = |text: &str| {
            let words = text.split(',').map(str::trim).filter(|w| !w.is_empty());
            words.map(str::to_owned).collect()
        };
        let number = |text: &str| text.parse().unwrap_or(0);
        let [min_size, max_size] = &self.sizes;
        Rule {
            min_size_mb: number(min_size),
            max_size_mb: number(max_size),
            delay_minutes: number(&self.delay),
            min_seeders: self.seeders.parse().unwrap_or(0),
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
            format!("Added {}", count(n, "new torrent")),
        ),
        Err(e) => (NoticeKind::Error, e.0),
    };
    backend.notify(kind, text);
}

impl Page for AutoDownloaderPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.update(cx);
        content(ui, |ui| {
            page_head(ui, "Auto downloader", (None, ""), |ui| {
                self.controls(ui, cx)
            });
            if cx.settings.torrent.default_client == TorrentClientKind::None {
                no_client(ui, cx);
            }
            let rules = self.rules.clone().unwrap_or_default();
            if rules.is_empty() {
                let text = "A rule sends an airing anime's new episodes to your torrent client.";
                empty(ui, Icon::Rss, "No rules yet", text);
            } else {
                self.list(ui, cx, &rules);
            }
            if !self.grabbed.is_empty() {
                ui.add_space(24.0);
                group_name(ui, "Recently grabbed");
                lined_rows(ui, |ui| {
                    for grabbed in &self.grabbed {
                        grabbed_row(ui, grabbed);
                    }
                });
            }
        });
        self.edit_dialog(ui, cx);
        self.test_dialog(ui, cx);
    }
}

/// Says that nothing can be downloaded yet.
fn no_client(ui: &mut egui::Ui, cx: &mut Cx<'_>) {
    let theme = Theme::of(ui.ctx());
    let color = theme.word(0x92_40_0e, 0xfe_e6_85);
    let row = ui.horizontal(|ui| {
        ui.spacing_mut().interact_size.y = 20.0;
        ui.spacing_mut().item_spacing.x = 0.0;
        ui.add_space(13.0);
        let words = |text: &str| RichText::new(text).size(14.0).color(color);
        ui.label(words("No torrent client yet. "));
        if link(ui, words("Set one up").underline()) {
            cx.open(Route::SettingsAt(Section::Torrents));
        }
        ui.label(words(" first."));
    });
    let line = Stroke::new(1.0, theme.word(0xb4_53_09, 0xff_b9_00));
    let rect = row.response.rect;
    ui.painter().vline(rect.left() + 0.5, rect.y_range(), line);
    ui.add_space(24.0);
}

/// A release that was downloaded, and when.
fn grabbed_row(ui: &mut egui::Ui, grabbed: &Grabbed) {
    let theme = Theme::of(ui.ctx());
    let font = theme::sans(14.0);
    let when = ui
        .painter()
        .layout_no_wrap(ago(grabbed.at), font.clone(), theme.muted);
    let (_, rect) = list_row(ui, 36.0, when.size().x + 4.0, |_| {});
    let at = rect.right() + 16.0;
    let painter = ui.painter();
    let name = fit_text(painter, &grabbed.name, font, theme.text, rect.width(), 1);
    let up = name.size().y / 2.0;
    painter.galley(rect.left_center() - vec2(0.0, up), name, theme.text);
    painter.galley(egui::pos2(at, rect.center().y - up), when, theme.muted);
}

impl AutoDownloaderPage {
    /// What's at the end of the page's title, from the right.
    fn controls(&mut self, ui: &mut egui::Ui, cx: &Cx<'_>) {
        if button(ui, Look::Filled, Some(Icon::Plus), "New rule").clicked() {
            let resolution = &cx.settings.torrent.preferred_resolution;
            let is_any = resolution.is_empty() || resolution == "any";
            let rule = Rule {
                resolutions: (!is_any).then(|| resolution.clone()).into_iter().collect(),
                ..Rule::default()
            };
            self.editing = Some(Editing::new(cx, rule, String::new()));
        }
        let minutes = cx.settings.torrent.auto_download_minutes;
        let check = Button::icon(Icon::Play, "Check now").loading(self.running.is_some());
        if check.show(ui).clicked() {
            self.running = Some(cx.backend.run(run_now));
        }
        ui.add_space(4.0);
        let mut is_on = cx.settings.torrent.auto_downloader;
        let every = format!("Checks every {minutes} minutes");
        if switch(ui, &mut is_on).hint(every).changed() {
            cx.backend
                .change_settings(|settings| settings.torrent.auto_downloader = is_on);
        }
        ui.add_space(2.0);
        let color = Theme::of(ui.ctx()).muted;
        ui.label(RichText::new("Enabled").size(14.0).color(color));
    }

    /// The rules, in two columns where there's room.
    fn list(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, rules: &[Rule]) {
        const GAP: f32 = 32.0;
        let is_wide = ui.ctx().content_rect().width() >= 1024.0;
        let columns = if is_wide { 2 } else { 1 };
        lined_rows(ui, |ui| {
            for some in rules.chunks(columns) {
                let size = vec2(ui.available_width(), 88.0);
                let (row, _) = ui.allocate_exact_size(size, Sense::hover());
                let width = (row.width() - GAP * (columns - 1) as f32) / columns as f32;
                for (column, rule) in some.iter().enumerate() {
                    let left = row.left() + column as f32 * (width + GAP);
                    let cell = Rect::from_min_size(egui::pos2(left, row.top()), vec2(width, 88.0));
                    inside(ui, rule.id, cell, |ui| self.row(ui, cx, rule));
                }
            }
        });
    }

    fn row(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, rule: &Rule) {
        let theme = Theme::of(ui.ctx());
        let media = self.media_of(rule).cloned();
        let name = media
            .as_ref()
            .map_or(&*rule.title, |m| cx.title(m))
            .to_owned();
        let (row, mut rect) = list_row(ui, 88.0, 84.0, |ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let more = icon_button(ui, Icon::EllipsisVertical, "More");
            menu(&more).show(|ui| self.menu(ui, cx, rule, &name));
            let mut rule = rule.clone();
            if switch(ui, &mut rule.enabled).changed() {
                self.save(cx, &rule);
            }
        });
        if let Some(media) = &media {
            let cover = Rect::from_min_size(rect.min + vec2(0.0, 12.0), vec2(44.0, 64.0));
            ui.painter().rect_filled(cover, 8.0, theme.surface);
            paint_picture(ui, cx.images, media.cover(), cover, 8.0, 1.0);
            rect.min.x = cover.right() + 16.0;
        }
        let strength = if rule.enabled { 1.0 } else { 0.6 };
        let line = |text: &str, font, color: Color32| {
            let color = color.gamma_multiply(strength);
            fit_text(ui.painter(), text, font, color, rect.width(), 1)
        };
        let name_line = line(&name, theme::medium(16.0), theme.text);
        let facts = line(&facts(rule), theme::sans(14.0), theme.muted);
        words_in_middle(ui, rect, &[(name_line, 24.0), (facts, 20.0)], 0.0);
        context_menu(&row).show(|ui| self.menu(ui, cx, rule, &name));
        if row.clicked() {
            self.editing = Some(Editing::new(cx, rule.clone(), name));
        }
    }

    fn menu(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, rule: &Rule, name: &str) {
        if menu_item(ui, Icon::Pencil, "Edit") {
            self.editing = Some(Editing::new(cx, rule.clone(), name.to_owned()));
        }
        if menu_item(ui, Icon::FlaskConical, "Test") {
            self.test(cx, rule.clone(), name.to_owned());
        }
        if Item::new("Delete").with(Icon::Trash2).danger().show(ui) {
            let question = Question::DeleteRule(rule.id, name.to_owned());
            cx.actions.push(Action::Ask(question));
        }
    }

    fn test(&mut self, cx: &Cx<'_>, rule: Rule, name: String) {
        let mut found = Fetch::default();
        let tested = rule.clone();
        found.start(cx.backend.run(move |b| auto::test(b, &tested)));
        self.testing = Some(Testing { rule, name, found });
    }

    fn edit_dialog(&mut self, ui: &egui::Ui, cx: &mut Cx<'_>) {
        let Some(editing) = &mut self.editing else {
            return;
        };
        let mut saves = false;
        let mut is_done = false;
        let title = if editing.rule.id == 0 {
            "New rule"
        } else {
            "Edit rule"
        };
        let response = dialog(ui.ctx(), "edit rule", title, WIDTH, |ui| {
            dialog_scrolled(ui, |ui| editing.fields(ui));
            dialog_buttons(ui, |ui| {
                saves = button(ui, Look::Filled, None, "Save rule").clicked();
                is_done = button(ui, Look::Quiet, None, "Cancel").clicked();
            });
        });
        editing.pick(ui.ctx(), cx);
        if saves {
            let rule = editing.rule();
            if self.save(cx, &rule) {
                cx.backend.notify(NoticeKind::Success, "Rule saved");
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
        let title = format!("Test: {}", testing.name);
        let is_loading = testing.found.is_loading();
        let response = dialog(ui.ctx(), "test rule", &title, WIDTH, |ui| {
            if is_loading {
                ui.vertical_centered(|ui| {
                    ui.add_space(40.0);
                    spinner(ui, 20.0);
                    ui.add_space(40.0);
                });
            } else if let Some(e) = testing.found.error() {
                let color = Theme::of(ui.ctx()).bad();
                ui.label(RichText::new(e.to_string()).size(14.0).color(color));
            } else if let Some(candidates) = testing.found.get() {
                candidates_list(ui, candidates);
            }
            dialog_buttons(ui, |ui| {
                is_done = button(ui, Look::Filled, None, "Close").clicked();
                let button = Button::new("Again").look(Look::Quiet).loading(is_loading);
                again = button.show(ui).clicked();
            });
        });
        let (rule, name) = (testing.rule.clone(), testing.name.clone());
        if response.should_close() || is_done {
            self.testing = None;
        } else if again {
            self.test(cx, rule, name);
        }
    }
}

/// Which releases a rule is for, in a few words.
fn facts(rule: &Rule) -> String {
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
    facts.join(" · ")
}

/// How wide what's in the dialogs is.
const WIDTH: f32 = 570.0;

/// How wide each of two things next to each other is.
fn half(ui: &egui::Ui) -> f32 {
    (ui.available_width() - 16.0) / 2.0
}

/// Two things to fill in next to each other.
fn beside(ui: &mut egui::Ui, add: [&mut dyn FnMut(&mut egui::Ui); 2]) {
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing.x = 16.0;
        let width = half(ui);
        for add in add {
            ui.vertical(|ui| {
                ui.set_width(width);
                add(ui);
            });
        }
    });
    ui.add_space(8.0);
}

fn number_field(ui: &mut egui::Ui, text: &mut String, hint: &str, width: f32) {
    text_field(ui, text, hint, width);
    text.retain(|c| c.is_ascii_digit());
}

impl Editing {
    /// Shows the anime to choose from, while one is being chosen.
    fn pick(&mut self, ui: &egui::Context, cx: &mut Cx<'_>) {
        let Some(picker) = &mut self.picker else {
            return;
        };
        match picker.show(ui, cx, "Choose an anime") {
            None => return,
            Some(Picked::Nothing) => {}
            Some(Picked::Media(media)) => {
                self.rule.media_id = media.id;
                self.anime = cx.title(&media).to_owned();
                if self.rule.title.is_empty() {
                    let romaji = &media.title.romaji;
                    let is_known = !romaji.is_empty();
                    self.rule.title = if is_known { romaji } else { &self.anime }.clone();
                }
            }
        }
        self.picker = None;
    }

    fn fields(&mut self, ui: &mut egui::Ui) {
        labeled(ui, "Anime", "", |ui| {
            let name = match &*self.anime {
                "" => "Choose an anime…",
                name => name,
            };
            // Its words begin where the other fields do.
            let area = ui.available_rect_before_wrap();
            let area = area
                .translate(vec2(-14.0, 0.0))
                .with_max_y(area.top() + 36.0);
            if inside(ui, "anime", area, |ui| {
                button(ui, Look::Word, None, name).clicked()
            }) {
                self.picker = Some(MediaPicker::new(""));
            }
            ui.allocate_space(area.size());
        });
        ui.add_space(12.0);
        let help = "The title used in torrent names.";
        labeled(ui, "Comparison title", help, |ui| {
            text_field(ui, &mut self.rule.title, "", f32::INFINITY);
        });
        ui.add_space(12.0);
        beside(
            ui,
            [
                &mut |ui| {
                    let help = "Preferred first, e.g. SubsPlease, Erai-raws";
                    words(ui, "Release groups", help, &mut self.groups);
                },
                &mut |ui| {
                    let help = "Preferred first, e.g. 1080, 720";
                    words(ui, "Resolutions", help, &mut self.resolutions);
                },
            ],
        );
        beside(
            ui,
            [
                &mut |ui| {
                    let help = "Extra words, comma separated";
                    words(ui, "Must contain", help, &mut self.terms);
                },
                &mut |ui| {
                    let help = "Comma separated";
                    words(ui, "Must not contain", help, &mut self.excluded);
                },
            ],
        );
        beside(
            ui,
            [
                &mut |ui| {
                    labeled(ui, "Size (MB)", "", |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 8.0;
                            let width = (ui.available_width() - 8.0) / 2.0;
                            for (size, hint) in self.sizes.iter_mut().zip(["Min", "Max"]) {
                                number_field(ui, size, hint, width);
                            }
                        });
                    });
                },
                &mut |ui| {
                    let help = "Minutes, for a preferred release";
                    labeled(ui, "Wait before grabbing", help, |ui| {
                        number_field(ui, &mut self.delay, "0", f32::INFINITY);
                    });
                },
            ],
        );
        beside(
            ui,
            [
                &mut |ui| {
                    labeled(ui, "Minimum seeders", "", |ui| {
                        number_field(ui, &mut self.seeders, "", f32::INFINITY);
                    });
                },
                &mut |ui| {
                    let wanted = [
                        (Wanted::Recent, "Only episodes after my progress"),
                        (Wanted::All, "Every missing episode"),
                    ];
                    let chosen = &mut self.rule.episode_type;
                    labeled(ui, "Episodes", "", |ui| {
                        let width = ui.available_width();
                        dropdown_of(ui, "episodes", width, chosen, &wanted);
                    });
                },
            ],
        );
        beside(
            ui,
            [
                &mut |ui| {
                    labeled(ui, "Provider", "", |ui| {
                        let chosen = &mut self.rule.provider;
                        let width = ui.available_width();
                        dropdown_of(ui, "provider", width, chosen, &self.providers);
                    });
                },
                &mut |ui| {
                    let help = "One torrent for all of a finished show";
                    labeled(ui, "Whole seasons", help, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_min_height(36.0);
                            switch(ui, &mut self.rule.batches);
                        });
                    });
                },
            ],
        );
    }
}

/// Words with commas between them to fill in.
fn words(ui: &mut egui::Ui, name: &str, help: &str, text: &mut String) {
    labeled(ui, name, help, |ui| {
        text_field(ui, text, "", f32::INFINITY);
    });
}

/// What a rule would do with what was found.
fn candidates_list(ui: &mut egui::Ui, candidates: &[Candidate]) {
    let is_wanted = |c: &&Candidate| c.verdict.is_grab();
    dialog_note(
        ui,
        &match candidates.iter().filter(is_wanted).count() {
            0 => "Nothing to grab".to_owned(),
            n => format!("Would grab {n}"),
        },
    );
    if candidates.is_empty() {
        let color = Theme::of(ui.ctx()).muted;
        ui.label(RichText::new("No results").size(14.0).color(color));
        return;
    }
    dialog_scrolled(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        for candidate in candidates {
            candidate_row(ui, candidate);
        }
    });
}

fn candidate_row(ui: &mut egui::Ui, candidate: &Candidate) {
    const EDGE: f32 = 8.0;
    const GAP: f32 = 12.0;
    let theme = Theme::of(ui.ctx());
    let result = &candidate.result;
    let (verdict, color, strength) = match &candidate.verdict {
        Verdict::Grab(_) => ("Grab", theme.good(), 1.0),
        Verdict::Skip(reason) => (reason.as_str(), theme.muted, 0.7),
    };
    let mut painter = ui.painter().clone();
    painter.multiply_opacity(strength);
    let width = ui.available_width();
    let verdict = painter.layout_no_wrap(verdict.to_owned(), theme::medium(12.0), color);
    let room = width - verdict.size().x - GAP;
    let name = painter.layout(result.name.clone(), theme::sans(14.0), theme.text, room);
    let mut facts = Vec::new();
    facts.extend(result.episode_number.map(|n| format!("Ep {n}")));
    facts.push(result.release_group.clone());
    facts.push(result.resolution.clone());
    facts.push(format!("{} seeders", result.seeders));
    if result.size > 0 {
        facts.push(file_size(result.size));
    }
    facts.retain(|fact| !fact.is_empty());
    let lines = name.rows.len() as f32 * 20.0;
    let size = vec2(width, lines + 18.0 + 2.0 * EDGE);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.min + vec2(0.0, EDGE + (lines - name.size().y) / 2.0);
    painter.galley(at, name, theme.text);
    let at = rect.right_top() + vec2(-verdict.size().x, EDGE + 3.0);
    painter.galley(at, verdict, color);
    let at = rect.min + vec2(0.0, EDGE + lines + 3.0);
    let (font, facts) = (theme::sans(12.0), facts.join(" · "));
    paint_line(&painter, at, &facts, font, theme.muted, room);
}
