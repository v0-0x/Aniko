//! The extensions that are installed, and the marketplace.

mod permission;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use chrono::{Local, TimeZone};
use egui::{ComboBox, Popup, Rect, RichText, ScrollArea, vec2};
use lucide_icons::Icon;

use crate::backend::{Backend, NoticeKind};
use crate::extensions::{self, ConfigField, Entry, Extension, Kind, LogLine};
use crate::images::extension_url;
use crate::jobs::{Fetch, Task};
use crate::ui::cx::{Cx, Page};
use crate::ui::pages::content;
use crate::ui::theme::{self, BAD, Theme};
use crate::ui::widgets::{
    Look, button, choices, dialog, empty, heading, icon_button, line, list_row, loading,
    menu_choice, menu_item, muted, name_and_facts, page_title_with, paint_icon, paint_picture,
    rows, switch, tabs, text_field,
};
use crate::util::Result;
use crate::util::format::count;

const KINDS: [Kind; 5] = [
    Kind::Online,
    Kind::Torrents,
    Kind::Manga,
    Kind::Plugin,
    Kind::CustomSource,
];

#[derive(Default, Clone, Copy, PartialEq)]
enum Tab {
    #[default]
    Installed,
    Marketplace,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Sort {
    #[default]
    Stars,
    New,
    Name,
}

#[derive(Default)]
pub struct ExtensionsPage {
    tab: Tab,
    market: Fetch<Arc<Vec<Entry>>>,
    /// What plugins there ask for that Sabiko lacks, by their addresses.
    missing: Fetch<BTreeMap<String, Vec<String>>>,
    text: String,
    kind: Option<Kind>,
    sort: Sort,
    shows_broken: bool,
    /// The newer versions there are, by the extensions' ids.
    updates: Fetch<BTreeMap<String, String>>,
    /// The plugins that are allowed what they ask for, at that revision.
    allowed: (Option<u64>, BTreeSet<String>),
    /// Something being installed or changed: a plugin that has to be allowed
    /// something next comes of it.
    acting: Option<Task<Option<Arc<Extension>>>>,
    dialog: Option<Dialog>,
}

enum Dialog {
    Address(String),
    /// The address of another marketplace.
    Market(String),
    Permissions(Arc<Extension>),
    Settings(Arc<Extension>, BTreeMap<String, String>),
    Log(String, Vec<LogLine>),
    Remove(Arc<Extension>),
}

impl ExtensionsPage {
    fn act(&mut self, cx: &Cx<'_>, act: impl FnOnce(&Arc<Backend>) -> Result<()> + Send + 'static) {
        self.acting = Some(cx.backend.run(|b| {
            b.report(act(b));
            None
        }));
    }

    fn install(&mut self, cx: &Cx<'_>, address: String) {
        self.acting = Some(cx.backend.run(move |b| {
            let installed = b.report(b.extensions.install(&address))?;
            let name = &installed.manifest.name;
            b.notify(NoticeKind::Success, format!("{name} is installed"));
            let has_to_ask = installed.is_plugin() && !installed.is_granted();
            has_to_ask.then_some(installed)
        }));
    }

    fn look_for_updates(&mut self, cx: &Cx<'_>) {
        let look = |b: &Arc<Backend>| {
            let newer = extensions::updates(b);
            let text = match newer.len() {
                0 => "Everything is up to date".to_owned(),
                n => format!("{} can be updated", count(n, "extension")),
            };
            b.notify(NoticeKind::Success, text);
            Ok(newer.into_iter().collect())
        };
        self.updates.start(cx.backend.run(look));
    }
}

impl Page for ExtensionsPage {
    fn show(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>) {
        self.market.poll();
        self.updates.poll();
        self.missing.poll();
        if let Some(asks) = self.acting.as_ref().and_then(Task::take) {
            self.acting = None;
            if self.dialog.is_none() {
                self.dialog = asks.map(Dialog::Permissions);
            }
        }
        let installed = cx.backend.extensions.installed();
        let revision = Some(cx.backend.revision());
        if self.allowed.0 != revision {
            let allowed = installed.iter().filter(|e| e.is_granted());
            let allowed = allowed.map(|e| e.manifest.id.clone()).collect();
            self.allowed = (revision, allowed);
        }
        content(ui, |ui| {
            page_title_with(ui, "Extensions", |ui| {
                let from_address = Some(Icon::Link2);
                if button(ui, Look::Word, from_address, "Install from an address").clicked() {
                    self.dialog = Some(Dialog::Address(String::new()));
                }
                if self.updates.is_loading() || self.acting.is_some() {
                    ui.spinner();
                } else if !installed.is_empty()
                    && button(ui, Look::Word, Some(Icon::RefreshCw), "Look for updates").clicked()
                {
                    self.look_for_updates(cx);
                }
            });
            let text = "More places to find torrents, streams and manga, and plugins that add to Sabiko. \
                        Seanime's work here too.";
            muted(ui, text);
            ui.add_space(10.0);
            let pages = [
                (Tab::Installed, "Installed", Some(installed.len())),
                (Tab::Marketplace, "Marketplace", None),
            ];
            tabs(ui, &mut self.tab, &pages);
            match self.tab {
                Tab::Installed => self.installed(ui, cx, &installed),
                Tab::Marketplace => self.marketplace(ui, cx, &installed),
            }
        });
        self.show_dialog(ui.ctx(), cx);
    }
}

// --- installed -------------------------------------------------------------------

impl ExtensionsPage {
    fn installed(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, installed: &[Arc<Extension>]) {
        if installed.is_empty() {
            let text = "Find some in the marketplace.";
            return empty(ui, Icon::Puzzle, "No extensions yet", text);
        }
        for kind in KINDS {
            let of_kind = installed.iter().filter(|e| e.manifest.kind == kind);
            let of_kind: Vec<_> = of_kind.collect();
            if of_kind.is_empty() {
                continue;
            }
            ui.add_space(14.0);
            heading(ui, kind.name(), Some(of_kind.len()));
            rows(ui, |ui| {
                for extension in of_kind {
                    let id = &extension.manifest.id;
                    ui.push_id(id, |ui| self.installed_row(ui, cx, extension));
                }
            });
        }
    }

    fn installed_row(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, extension: &Arc<Extension>) {
        let theme = Theme::of(ui.ctx());
        let manifest = &extension.manifest;
        let update = self.updates.get().and_then(|u| u.get(&manifest.id));
        let update = update
            .filter(|latest| **latest != manifest.version)
            .cloned();
        let is_not_allowed = extension.is_plugin() && !self.allowed.1.contains(&manifest.id);
        let mut wants_update = false;
        let (row, rect) = list_row(ui, 76.0, 230.0, |ui| {
            let more = icon_button(ui, Icon::Ellipsis, "More");
            Popup::menu(&more).show(|ui| self.installed_menu(ui, extension));
            let mut is_on = extension.is_on;
            if switch(ui, &mut is_on).changed() {
                if is_on && is_not_allowed {
                    self.dialog = Some(Dialog::Permissions(Arc::clone(extension)));
                    return;
                }
                let id = manifest.id.clone();
                self.act(cx, move |b| b.extensions.turn(&id, is_on));
            }
            if let Some(update) = &update {
                ui.add_space(8.0);
                let label = format!("Update to {update}");
                wants_update = button(ui, Look::Word, Some(Icon::CircleArrowUp), &label).clicked();
            }
        });
        if wants_update {
            self.install(cx, manifest.manifest_uri.clone());
        }
        let text = icon_and_rest(ui, cx, rect, &manifest.icon);
        let mut problem = extension.config_error().map(str::to_owned);
        if extension.is_on {
            let not_allowed = is_not_allowed.then(|| "Waits for your permission".to_owned());
            let failure = || Some(format!("Doesn't start: {}", extension.failure()?));
            problem = not_allowed.or(problem).or_else(failure);
        }
        let mut facts = vec![format!("v{}", manifest.version), manifest.author.clone()];
        facts.push(manifest.lang.to_uppercase());
        if extension.is_running() {
            facts.push("Running".to_owned());
        }
        facts.extend(problem.clone());
        facts.push(one_line(&manifest.description));
        facts.retain(|fact| !fact.is_empty());
        let color = if problem.is_some() { BAD } else { theme.muted };
        name_and_facts(ui, text, &manifest.name, &facts.join(" · "), color);
        Popup::context_menu(&row).show(|ui| self.installed_menu(ui, extension));
        if row.clicked() {
            self.set_up(extension);
        }
    }

    fn installed_menu(&mut self, ui: &mut egui::Ui, extension: &Arc<Extension>) {
        let manifest = &extension.manifest;
        if has_settings(extension) && menu_item(ui, Icon::Settings2, "Set it up") {
            self.set_up(extension);
        }
        if extension.is_plugin() && menu_item(ui, Icon::ShieldCheck, "What it may do") {
            self.dialog = Some(Dialog::Permissions(Arc::clone(extension)));
        }
        if menu_item(ui, Icon::FileText, "What it logged") {
            self.dialog = Some(Dialog::Log(manifest.name.clone(), extension.log_lines()));
        }
        if !manifest.website.is_empty() && menu_item(ui, Icon::ExternalLink, "Its website") {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&manifest.website));
        }
        if manifest.readme.starts_with("http") && menu_item(ui, Icon::BookOpen, "More about it") {
            ui.ctx().open_url(egui::OpenUrl::new_tab(&manifest.readme));
        }
        if menu_item(ui, Icon::Trash2, "Remove…") {
            self.dialog = Some(Dialog::Remove(Arc::clone(extension)));
        }
    }

    fn set_up(&mut self, extension: &Arc<Extension>) {
        if has_settings(extension) {
            let values = extension.values();
            self.dialog = Some(Dialog::Settings(Arc::clone(extension), values));
        }
    }
}

fn has_settings(extension: &Extension) -> bool {
    let config = extension.manifest.user_config.as_ref();
    config.is_some_and(|c| !c.fields.is_empty())
}

/// An extension's icon at the left of `rect`. Gives what's left of it.
fn icon_and_rest(ui: &egui::Ui, cx: &mut Cx<'_>, rect: Rect, url: &str) -> Rect {
    let theme = Theme::of(ui.ctx());
    let center = rect.left_center() + vec2(22.0, 0.0);
    let square = Rect::from_center_size(center, vec2(44.0, 44.0));
    ui.painter().rect_filled(square, 6.0, theme.surface);
    let url = (!url.is_empty()).then(|| extension_url(url));
    let mut is_there = |url: &String| cx.images.get(ui.ctx(), url, 44.0).is_some();
    if let Some(url) = url.filter(|url| is_there(url)) {
        paint_picture(ui, cx.images, &url, square, 6.0, 1.0);
    } else {
        paint_icon(ui.painter(), center, Icon::Puzzle, 18.0, theme.faint);
    }
    rect.with_min_x(square.right() + 16.0)
}

fn one_line(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

// --- the marketplace ---------------------------------------------------------------

impl ExtensionsPage {
    fn marketplace(&mut self, ui: &mut egui::Ui, cx: &mut Cx<'_>, installed: &[Arc<Extension>]) {
        let load =
            |refresh| move |b: &Arc<Backend>| extensions::marketplace(b, refresh).map(Arc::new);
        if self.market.is_idle() {
            self.market.start(cx.backend.run(load(false)));
        }
        ui.horizontal_wrapped(|ui| {
            text_field(ui, &mut self.text, "Search", 240.0);
            ui.add_space(8.0);
            let entries = self.market.get().map_or(&[][..], |entries| entries);
            let number = |kind| entries.iter().filter(|e| e.kind == kind).count();
            let kinds = KINDS.map(|kind| (kind, format!("{} {}", kind.name(), number(kind))));
            let all = std::iter::once((None, "All"));
            let kinds = kinds.iter().map(|(kind, name)| (Some(*kind), &**name));
            choices(ui, &mut self.kind, &all.chain(kinds).collect::<Vec<_>>());
            let more = icon_button(ui, Icon::SlidersHorizontal, "Order");
            Popup::menu(&more).show(|ui| {
                for (sort, name) in [
                    (Sort::Stars, "Most stars first"),
                    (Sort::New, "Latest changes first"),
                    (Sort::Name, "By name"),
                ] {
                    if menu_choice(ui, self.sort == sort, name) {
                        self.sort = sort;
                    }
                }
                ui.separator();
                if menu_choice(ui, self.shows_broken, "Show broken ones") {
                    self.shows_broken = !self.shows_broken;
                }
                if menu_item(ui, Icon::RefreshCw, "Load the list again") {
                    self.market = Fetch::default();
                    self.market.start(cx.backend.run(load(true)));
                    self.missing = Fetch::default();
                }
                if menu_item(ui, Icon::Link2, "Another marketplace…") {
                    let address = cx.settings.extensions.marketplace_url.clone();
                    self.dialog = Some(Dialog::Market(address));
                }
            });
        });
        ui.add_space(6.0);
        let Some(entries) = self.market.get().cloned() else {
            return match self.market.error() {
                Some(e) => {
                    let title = "Couldn't load the marketplace";
                    empty(ui, Icon::CloudOff, title, &e.to_string());
                }
                None => loading(ui),
            };
        };
        if self.missing.is_idle() {
            let entries = Arc::clone(&entries);
            let look = move |b: &Arc<Backend>| Ok(extensions::missing_scopes(b, &entries));
            self.missing.start(cx.backend.run(look));
        }
        let shown = self.shown(&entries);
        rows(ui, |ui| {
            for &entry in &shown {
                let known = installed.iter().find(|e| e.manifest.id == entry.id);
                ui.push_id(&entry.id, |ui| self.market_row(ui, cx, entry, known));
            }
        });
        if shown.is_empty() {
            empty(ui, Icon::Puzzle, "Nothing found", "Try other words.");
        }
    }

    fn shown<'a>(&self, entries: &'a [Entry]) -> Vec<&'a Entry> {
        let text = self.text.trim().to_lowercase();
        let is_shown = |entry: &&Entry| {
            let texts = [&entry.name, &entry.description, &entry.author];
            self.kind.is_none_or(|kind| entry.kind == kind)
                && (self.shows_broken || !(entry.broken_tag || entry.deprecated_tag))
                && texts.iter().any(|t| t.to_lowercase().contains(&text))
        };
        let mut shown: Vec<_> = entries.iter().filter(is_shown).collect();
        match self.sort {
            Sort::Stars => shown.sort_by_key(|e| -e.stars),
            Sort::New => shown.sort_by(|a, b| b.updated_at.cmp(&a.updated_at)),
            Sort::Name => shown.sort_by_key(|e| e.name.to_lowercase()),
        }
        shown
    }

    fn market_row(
        &mut self,
        ui: &mut egui::Ui,
        cx: &mut Cx<'_>,
        entry: &Entry,
        installed: Option<&Arc<Extension>>,
    ) {
        let theme = Theme::of(ui.ctx());
        let mut wants_it = false;
        let (row, rect) = list_row(ui, 76.0, 160.0, |ui| {
            let has_links = !entry.website.is_empty() || !entry.permalink.is_empty();
            if has_links {
                let more = icon_button(ui, Icon::Ellipsis, "More");
                Popup::menu(&more).show(|ui| market_menu(ui, entry));
            }
            let is_free = self.acting.is_none();
            ui.add_enabled_ui(is_free, |ui| match installed {
                Some(known) if known.manifest.version == entry.version => {
                    muted(ui, "Installed");
                }
                _ if !entry.kind.is_supported() => {
                    muted(ui, "Not supported").on_hover_text("Sabiko can't use these, as Aniko.");
                }
                Some(_) => {
                    let symbol = Some(Icon::CircleArrowUp);
                    wants_it = button(ui, Look::Word, symbol, "Update").clicked();
                }
                None => {
                    let symbol = Some(Icon::Download);
                    wants_it = button(ui, Look::Word, symbol, "Install").clicked();
                }
            });
        });
        if wants_it {
            self.install(cx, entry.manifest_uri.clone());
        }
        if !ui.is_rect_visible(rect) {
            return;
        }
        let text = icon_and_rest(ui, cx, rect, &entry.icon);
        let mut facts = vec![
            entry.kind.name().to_owned(),
            entry.author.clone(),
            entry.lang.to_uppercase(),
        ];
        if entry.stars > 0 {
            facts.push(format!("★ {}", entry.stars));
        }
        let tags = [
            (entry.working_tag, "Works"),
            (entry.broken_tag, "Broken"),
            (entry.deprecated_tag, "Outdated"),
        ];
        let tags = tags.into_iter().filter(|(is_so, _)| *is_so);
        facts.extend(tags.map(|(_, name)| name.to_owned()));
        let missing = self.missing.get().and_then(|m| m.get(&entry.manifest_uri));
        if let Some(missing) = missing.filter(|missing| !missing.is_empty()) {
            facts.push(format!("Partly works: needs {}", missing.join(", ")));
        }
        facts.push(one_line(&entry.description));
        facts.retain(|fact| !fact.is_empty());
        let color = if entry.broken_tag { BAD } else { theme.muted };
        name_and_facts(ui, text, &entry.name, &facts.join(" · "), color);
        if row.secondary_clicked() || !entry.website.is_empty() {
            Popup::context_menu(&row).show(|ui| market_menu(ui, entry));
        }
        if !entry.description.is_empty() {
            row.on_hover_text(&entry.description);
        }
    }
}

fn market_menu(ui: &mut egui::Ui, entry: &Entry) {
    if !entry.website.is_empty() && menu_item(ui, Icon::ExternalLink, "Its website") {
        ui.ctx().open_url(egui::OpenUrl::new_tab(&entry.website));
    }
    if !entry.permalink.is_empty() && menu_item(ui, Icon::ShieldCheck, "Its malware scan") {
        ui.ctx().open_url(egui::OpenUrl::new_tab(&entry.permalink));
    }
}

// --- dialogs -------------------------------------------------------------------------

impl ExtensionsPage {
    fn show_dialog(&mut self, ui: &egui::Context, cx: &Cx<'_>) {
        let Some(mut open) = self.dialog.take() else {
            return;
        };
        let mut is_done = false;
        let response = match &mut open {
            Dialog::Address(address) => dialog(
                ui,
                "install extension",
                "Install an extension",
                480.0,
                |ui| {
                    muted(
                        ui,
                        "The address of its manifest. Only install what you trust.",
                    );
                    let field = text_field(ui, address, "https://…/manifest.json", 460.0);
                    field.request_focus();
                    ui.add_space(10.0);
                    let label = "Install";
                    let is_entered = ui.input(|i| i.key_pressed(egui::Key::Enter));
                    if button(ui, Look::Filled, Some(Icon::Download), label).clicked() || is_entered
                    {
                        self.install(cx, address.clone());
                        is_done = true;
                    }
                },
            ),
            Dialog::Market(address) => dialog(
                ui,
                "another marketplace",
                "Another marketplace",
                480.0,
                |ui| {
                    muted(ui, "The address of its list. Seanime's works.");
                    text_field(ui, address, "https://…/marketplace.json", 460.0);
                    ui.add_space(10.0);
                    if button(ui, Look::Filled, Some(Icon::Check), "Use it").clicked() {
                        let mut settings = cx.settings.clone();
                        settings.extensions.marketplace_url = address.trim().to_owned();
                        cx.backend.save_settings(settings);
                        self.market = Fetch::default();
                        self.missing = Fetch::default();
                        is_done = true;
                    }
                },
            ),
            Dialog::Permissions(extension) => {
                let name = &extension.manifest.name;
                let waits = !(extension.is_on && self.allowed.1.contains(&extension.manifest.id));
                let title = if waits {
                    format!("Allow {name}?")
                } else {
                    format!("What {name} may do")
                };
                dialog(ui, "plugin permissions", &title, 480.0, |ui| {
                    let permissions = extension.manifest.permissions();
                    permission::show(ui, &permissions);
                    ui.add_space(14.0);
                    if !waits {
                        is_done = button(ui, Look::Word, None, "Close").clicked();
                        return;
                    }
                    line(ui, |ui| {
                        let allow = "Allow and turn on";
                        if button(ui, Look::Filled, Some(Icon::ShieldCheck), allow).clicked() {
                            let id = extension.manifest.id.clone();
                            self.act(cx, move |b| b.extensions.grant(&id, &permissions));
                            is_done = true;
                        }
                        is_done |= button(ui, Look::Word, None, "Not now").clicked();
                    });
                })
            }
            Dialog::Settings(extension, values) => {
                let title = format!("Set up {}", extension.manifest.name);
                dialog(ui, "extension settings", &title, 520.0, |ui| {
                    let config = extension.manifest.user_config.iter();
                    for field in config.flat_map(|c| &c.fields) {
                        let value = values.entry(field.name.clone()).or_default();
                        config_field(ui, field, value);
                    }
                    ui.add_space(12.0);
                    if button(ui, Look::Filled, Some(Icon::Check), "Save").clicked() {
                        let id = extension.manifest.id.clone();
                        let values = values.clone();
                        self.act(cx, move |b| b.extensions.configure(&id, values));
                        is_done = true;
                    }
                })
            }
            Dialog::Log(name, lines) => dialog(ui, "extension log", name, 760.0, |ui| {
                if lines.is_empty() {
                    muted(ui, "Nothing yet. It only runs once it's needed.");
                }
                let area = ScrollArea::vertical()
                    .max_height(440.0)
                    .stick_to_bottom(true);
                area.show(ui, |ui| lines.iter().for_each(|line| log_line(ui, line)));
            }),
            Dialog::Remove(extension) => {
                let title = format!("Remove {}?", extension.manifest.name);
                dialog(ui, "remove extension", &title, 420.0, |ui| {
                    muted(ui, "Its settings and what it kept go too.");
                    ui.add_space(10.0);
                    line(ui, |ui| {
                        if button(ui, Look::Filled, Some(Icon::Trash2), "Remove").clicked() {
                            let id = extension.manifest.id.clone();
                            self.act(cx, move |b| b.extensions.uninstall(&id));
                            is_done = true;
                        }
                        is_done |= button(ui, Look::Word, None, "Keep it").clicked();
                    });
                })
            }
        };
        if !response.should_close() && !is_done {
            self.dialog = Some(open);
        }
    }
}

fn config_field(ui: &mut egui::Ui, field: &ConfigField, value: &mut String) {
    let label = [&field.label, &field.name]
        .into_iter()
        .find(|l| !l.is_empty());
    ui.add_space(8.0);
    ui.label(label.map_or("", String::as_str));
    match field.kind.as_str() {
        "switch" => {
            let mut is_on = value == "true";
            if switch(ui, &mut is_on).changed() {
                *value = is_on.to_string();
            }
        }
        "select" => {
            let chosen = field.options.iter().find(|o| o.value == *value);
            ComboBox::from_id_salt(&field.name)
                .selected_text(chosen.map_or("", |o| &o.label))
                .show_ui(ui, |ui| {
                    for option in &field.options {
                        ui.selectable_value(value, option.value.clone(), &option.label);
                    }
                });
        }
        _ => {
            text_field(ui, value, &field.default, 480.0);
        }
    }
    if !field.description.is_empty() {
        muted(ui, &field.description);
    }
}

fn log_line(ui: &mut egui::Ui, line: &LogLine) {
    let theme = Theme::of(ui.ctx());
    let color = match line.level.as_str() {
        "error" => BAD,
        "warn" => theme.accent,
        _ => theme.text,
    };
    let at = Local.timestamp_opt(line.at, 0).single();
    let at = at.map(|at| at.format("%H:%M:%S").to_string());
    ui.horizontal_top(|ui| {
        let small = theme::mono(11.5);
        ui.label(
            RichText::new(at.unwrap_or_default())
                .font(small.clone())
                .color(theme.faint),
        );
        ui.add(egui::Label::new(RichText::new(&line.text).font(small).color(color)).wrap());
    });
}
