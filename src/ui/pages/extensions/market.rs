//! The marketplace: what can be installed, and which of it is shown.

use std::sync::Arc;

use egui::{Rect, Sense, Ui, Vec2, vec2};
use lucide_icons::Icon;

use super::row::{Note, Row, columns, noted_height, plain_height};
use super::{ExtensionsPage, Sort};
use crate::backend::Backend;
use crate::extensions::{self, Entry, Extension, Kind};
use crate::jobs::Fetch;
use crate::ui::charts::card;
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Button, Look, Size, context_menu, dropdown_of, empty, icon_button, icon_field, labeled,
    low_row, menu, menu_item, paint_icon, popover, switch, words,
};

/// How high a line of notes is, with an icon in it and without.
const NOTES: f32 = 20.0;
const NOTES_WITH_ICON: f32 = 24.0;

type Entries = Arc<Vec<Entry>>;

fn load(refresh: bool) -> impl FnOnce(&Arc<Backend>) -> crate::util::Result<Entries> {
    move |b| extensions::marketplace(b, refresh).map(Arc::new)
}

impl ExtensionsPage {
    pub fn show_market(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, installed: &[Arc<Extension>]) {
        if self.market.is_idle() {
            self.market.start(cx.backend.run(load(false)));
        }
        self.show_filters(ui, cx);
        ui.add_space(24.0);
        let Some(entries) = self.market.get().cloned() else {
            match self.market.error().map(ToString::to_string) {
                Some(why) => self.show_failure(ui, cx, &why),
                None => show_places(ui),
            }
            return;
        };
        if self.missing.is_idle() {
            let entries = Arc::clone(&entries);
            let look = move |b: &Arc<Backend>| Ok(extensions::missing_scopes(b, &entries));
            self.missing.start(cx.backend.run(look));
        }
        let shown = self.shown(&entries);
        if shown.is_empty() {
            empty(ui, Icon::Search, "Nothing found", "");
            return;
        }
        let heights: Vec<_> = shown.iter().map(|entry| self.height_of(entry)).collect();
        columns(
            ui,
            shown.len(),
            |_, index| heights[index],
            |ui, index, rect| {
                let entry = shown[index];
                let known = installed.iter().find(|e| e.manifest.id == entry.id);
                ui.push_id(&entry.id, |ui| self.market_row(ui, cx, entry, known, rect));
            },
        );
    }

    fn show_failure(&mut self, ui: &mut Ui, cx: &Cx<'_>, why: &str) {
        empty(
            ui,
            Icon::TriangleAlert,
            "Couldn't load the marketplace",
            why,
        );
        let retry = |ui: &mut Ui| Button::new("Retry").show(ui).clicked();
        if ui.vertical_centered(retry).inner {
            self.load_again(cx);
        }
    }

    fn load_again(&mut self, cx: &Cx<'_>) {
        self.market = Fetch::default();
        self.market.start(cx.backend.run(load(true)));
        self.missing = Fetch::default();
    }

    /// What's written, chosen and set above the extensions.
    fn show_filters(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        const SEARCH: f32 = 320.0;
        const KINDS: f32 = 208.0;
        let entries = self.market.get().map_or(&[][..], |entries| entries);
        let number = |kind| entries.iter().filter(|e| e.kind == kind).count();
        let all = (None, format!("All types ({})", entries.len()));
        let kinds = Kind::ALL
            .map(|kind| (Some(kind), format!("{} ({})", kind.name(), number(kind))))
            .into_iter();
        let kinds: Vec<_> = std::iter::once(all).chain(kinds).collect();
        ui.horizontal(|ui| {
            let room = ui.available_width() - KINDS - 52.0;
            let width = SEARCH.min(room);
            icon_field(ui, Icon::Search, &mut self.text, "Search…", width);
            dropdown_of(ui, "kinds", KINDS, &mut self.kind, &kinds);
            let more = Button::icon(Icon::SlidersHorizontal, "Sort and source");
            let more = if self.address.is_some() {
                more.look(Look::Chosen)
            } else {
                more
            };
            let more = more.show(ui);
            if more.clicked() {
                self.address = match self.address {
                    Some(_) => None,
                    None => Some(cx.settings.extensions.marketplace_url.clone()),
                };
            }
            if self.address.is_some() {
                self.show_options(cx, &more);
            }
        });
    }

    /// How they're sorted, which are left out and where they're from.
    fn show_options(&mut self, cx: &mut Cx<'_>, below: &egui::Response) {
        const WIDTH: f32 = 318.0;
        const BETWEEN: f32 = 16.0;
        let id = egui::Id::unique("marketplace options");
        let mut address = self.address.take().unwrap_or_default();
        let is_left = popover(below, id, WIDTH, |ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            labeled(ui, "Sort", "", |ui| {
                let sorts = [
                    (Sort::Stars, "Most starred"),
                    (Sort::New, "Recently updated"),
                    (Sort::Name, "Name"),
                ];
                dropdown_of(ui, "sort", WIDTH, &mut self.sort, &sorts);
            });
            ui.add_space(BETWEEN);
            let theme = Theme::of(ui.ctx());
            low_row(ui, 20.0, |ui| {
                words(ui, "Hide broken", theme::sans(14.0), theme.text, 20.0);
                let end = egui::Layout::right_to_left(egui::Align::Center);
                ui.with_layout(end, |ui| {
                    let mut hides = !self.shows_broken;
                    switch(ui, &mut hides);
                    self.shows_broken = !hides;
                });
            });
            ui.add_space(BETWEEN);
            labeled(ui, "Source", "", |ui| {
                ui.horizontal(|ui| {
                    let width = WIDTH - 44.0;
                    let field = icon_field(ui, Icon::Globe, &mut address, "", width);
                    let is_new = address.trim() != cx.settings.extensions.marketplace_url;
                    if field.lost_focus() && is_new {
                        let mut settings = cx.settings.clone();
                        settings.extensions.marketplace_url = address.trim().to_owned();
                        cx.backend.save_settings(settings);
                        self.load_again(cx);
                    }
                    let reload = Button::icon(Icon::RefreshCw, "Reload").look(Look::Word);
                    let is_loading = self.market.is_loading();
                    if reload.loading(is_loading).show(ui).clicked() {
                        self.load_again(cx);
                    }
                });
            });
        });
        self.address = (!is_left).then_some(address);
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

    /// What a plugin asks for that isn't there.
    fn needs(&self, entry: &Entry) -> Option<String> {
        let missing = self.missing.get()?.get(&entry.manifest_uri)?;
        (!missing.is_empty()).then(|| missing.join(", "))
    }

    fn height_of(&self, entry: &Entry) -> f32 {
        let has_about = !entry.description.is_empty();
        if self.needs(entry).is_some() {
            noted_height(has_about, NOTES_WITH_ICON)
        } else if entry.kind.is_supported() {
            plain_height(has_about)
        } else {
            noted_height(has_about, NOTES)
        }
    }

    fn market_row(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        entry: &Entry,
        installed: Option<&Arc<Extension>>,
        rect: Rect,
    ) {
        let theme = Theme::of(ui.ctx());
        let tag = |is_so: bool, name: &str| {
            if is_so {
                name.to_owned()
            } else {
                String::new()
            }
        };
        let stars = (entry.stars > 0).then(|| format!("★ {}", entry.stars));
        let needs = self.needs(entry);
        let mut notes = Vec::new();
        if !entry.kind.is_supported() {
            notes.push(Note {
                symbol: None,
                font: theme::medium(12.0),
                text: "Not supported".to_owned(),
                color: theme.warning(),
                hint: String::new(),
            });
        }
        if let Some(needs) = &needs {
            notes.push(Note {
                symbol: Some(Icon::TriangleAlert),
                font: theme::medium(12.0),
                text: format!("Needs {needs}"),
                color: theme.warning(),
                hint: format!("Aniko doesn't support {needs}. Parts of this plugin won't work."),
            });
        }
        let row = Row {
            icon: &entry.icon,
            name: &entry.name,
            facts: vec![
                entry.kind.name().to_owned(),
                format!("v{}", entry.version),
                entry.author.clone(),
                entry.lang.to_uppercase(),
                stars.unwrap_or_default(),
                tag(entry.official, "Official"),
                tag(entry.working_tag, "Working"),
                tag(entry.broken_tag, "Broken"),
                tag(entry.deprecated_tag, "Deprecated"),
            ],
            color: if entry.broken_tag {
                theme.bad().gamma_multiply(0.8)
            } else if entry.deprecated_tag {
                theme.warning().gamma_multiply(0.8)
            } else {
                theme.muted
            },
            about: &entry.description,
            notes,
            note_height: if needs.is_some() {
                NOTES_WITH_ICON
            } else {
                NOTES
            },
            why: None,
            is_pale: entry.broken_tag,
        };
        let has_links = !entry.website.is_empty() || !entry.permalink.is_empty();
        let shown = row.show(ui, cx, rect, |ui, cx| {
            ui.spacing_mut().item_spacing.x = 4.0;
            if has_links {
                let more = icon_button(ui, Icon::EllipsisVertical, "More");
                menu(&more).show(|ui| market_menu(ui, entry));
            }
            self.market_button(ui, cx, entry, installed);
        });
        if has_links {
            context_menu(&shown).show(|ui| market_menu(ui, entry));
        }
    }

    /// What there is to do about one, or that it's installed.
    fn market_button(
        &mut self,
        ui: &mut Ui,
        cx: &Cx<'_>,
        entry: &Entry,
        installed: Option<&Arc<Extension>>,
    ) {
        if installed.is_some_and(|known| known.manifest.version == entry.version) {
            show_installed(ui);
            return;
        }
        let (symbol, label) = match installed {
            Some(_) => (Icon::CircleArrowUp, "Update"),
            None => (Icon::Download, "Install"),
        };
        let is_this = self.installing.as_ref() == Some(&entry.id) && self.acting.is_some();
        let can = self.acting.is_none() && !entry.manifest_uri.is_empty();
        let show = |ui: &mut Ui| {
            let button = Button::new(label).size(Size::Small).with(symbol);
            button.loading(is_this).show(ui).clicked()
        };
        if ui.add_enabled_ui(can, show).inner {
            self.installing = Some(entry.id.clone());
            self.install(cx, entry.manifest_uri.clone());
        }
    }
}

/// The word that one is there, with a tick.
fn show_installed(ui: &mut Ui) {
    const ICON: f32 = 16.0;
    let color = Theme::of(ui.ctx()).good();
    let font = theme::medium(12.0);
    let text = ui
        .painter()
        .layout_no_wrap("Installed".to_owned(), font, color);
    let size = vec2(text.size().x + ICON + 14.0, 32.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let center = rect.left_center() + vec2(4.0 + ICON / 2.0, 0.0);
    paint_icon(ui.painter(), center, Icon::CircleCheck, ICON, color);
    let at = rect.left_center() + vec2(ICON + 10.0, -text.size().y / 2.0);
    ui.painter().galley(at, text, color);
}

/// What there will be, while it's loaded.
fn show_places(ui: &mut Ui) {
    const COUNT: usize = 12;
    const SIZE: Vec2 = vec2(0.0, 72.0);
    const GAP: f32 = 8.0;
    let columns = if ui.available_width() < 944.0 { 1 } else { 2 };
    let available = ui.available_width();
    let width = (available - GAP * (columns - 1) as f32) / columns as f32;
    let rows = COUNT.div_ceil(columns) as f32;
    let all = vec2(available, rows * (SIZE.y + GAP));
    let (area, _) = ui.allocate_exact_size(all, Sense::hover());
    let ground = Theme::of(ui.ctx()).ink(0.04);
    for index in 0..COUNT {
        let cell = vec2((index % columns) as f32, (index / columns) as f32);
        let at = area.min + cell * vec2(width + GAP, SIZE.y + GAP);
        let rect = Rect::from_min_size(at, vec2(width, SIZE.y));
        ui.painter().rect_filled(rect, 12.0, ground);
        card(ui, rect);
    }
}

fn market_menu(ui: &mut Ui, entry: &Entry) {
    if !entry.website.is_empty() && menu_item(ui, Icon::ExternalLink, "Website") {
        ui.open_url(egui::OpenUrl::new_tab(&entry.website));
    }
    let scan = if entry.flags.is_empty() {
        "VirusTotal scan".to_owned()
    } else {
        format!("VirusTotal scan · {}", entry.flags)
    };
    if !entry.permalink.is_empty() && menu_item(ui, Icon::ShieldCheck, &scan) {
        ui.open_url(egui::OpenUrl::new_tab(&entry.permalink));
    }
}
