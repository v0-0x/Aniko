//! Settings: their pages at the left, the open one or what's looked for
//! beside them. A change is saved as it's made.

mod account;
mod appearance;
mod backup;
mod conversion;
mod data;
mod desktop;
mod devices;
mod extensions;
mod fields;
mod home_rows;
mod installed;
mod library;
mod logs;
mod looking;
mod manga;
mod mpv;
mod network;
mod online;
pub mod parts;
mod playback;
mod rows;
mod sidebar;
mod subtitles;
mod torrents;
mod updates;

use egui::style::ScrollAnimation;
use egui::{Align, Rect, Sense, Ui, UiBuilder, pos2, vec2};
use lucide_icons::Icon;

use self::installed::Installed;
use self::looking::part;
use self::parts::{PARTS, Page as SettingsOf, Part};
use self::rows::{paragraph, words_of};
use super::content;
use crate::settings::Settings;
use crate::ui::cx::{Cx, Page, Section};
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{BAR_HEIGHT, empty, paint_icon};

/// How wide the window is at least for the pages' names to be beside them.
const WIDE: f32 = 768.0;
/// From here on, a page begins beside the names, not beside the title.
const WIDER: f32 = 1024.0;
/// How wide what's at the left is, and a page of settings at most.
const SIDEBAR: f32 = 224.0;
const WIDEST: f32 = 896.0;

#[derive(Default)]
pub struct SettingsPage {
    section: Section,
    /// Whether it's still to be scrolled to.
    goes_there: bool,
    /// What's being looked for in all of them.
    looked_for: String,
    installed: Installed,
    backup: backup::BackupSection,
    data: data::DataSection,
    devices: devices::DevicesSection,
    logs: logs::LogsSection,
    network: network::NetworkSection,
    updates: updates::UpdatesSection,
}

impl SettingsPage {
    pub fn at(section: Section) -> Self {
        let mut page = Self::default();
        page.open(section);
        page
    }

    fn open(&mut self, section: Section) {
        self.looked_for.clear();
        self.section = section;
        self.goes_there = true;
    }
}

impl Page for SettingsPage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
        let mut settings = cx.settings.clone();
        content(ui, |ui| {
            // Rows have their own room between them.
            ui.spacing_mut().item_spacing.y = 0.0;
            ui.add_space(8.0);
            let window = ui.ctx().content_rect().width();
            let open = SettingsOf::of(self.section);
            let open = self.looked_for.trim().is_empty().then_some(open);
            let all = ui.available_rect_before_wrap();
            if window < WIDE {
                if let Some(section) = sidebar::show(ui, open, &mut self.looked_for, true) {
                    self.open(section);
                }
                ui.add_space(24.0);
                self.beside(ui, cx, &mut settings);
                return;
            }
            // It stays where it is while the page is scrolled.
            let top = (ui.clip_rect().top() + BAR_HEIGHT + 32.0).max(all.top());
            let left = Rect::from_min_size(pos2(all.left(), top), vec2(SIDEBAR + 4.0, 10.0));
            let mut names = ui.new_child(UiBuilder::new().id_salt("pages").max_rect(left));
            if let Some(section) = sidebar::show(&mut names, open, &mut self.looked_for, false) {
                self.open(section);
            }
            let height = names.min_rect().height();
            let (down, gap) = if window < WIDER {
                (0.0, 40.0)
            } else {
                (60.0, 48.0)
            };
            let from = all.left() + SIDEBAR + gap;
            let width = (all.right() - from).min(WIDEST);
            let right =
                Rect::from_min_size(pos2(from, all.top() + down), vec2(width, all.height()));
            let builder = UiBuilder::new().id_salt("page").max_rect(right);
            let mut page = ui.new_child(builder);
            self.beside(&mut page, cx, &mut settings);
            let bottom = page.min_rect().bottom().max(all.top() + height);
            ui.allocate_rect(all.with_max_y(bottom), Sense::hover());
        });
        if settings != *cx.settings {
            cx.backend.save_settings(settings);
        }
    }
}

impl SettingsPage {
    /// The open page, or what's found in all of them.
    fn beside(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
        ui.set_width(ui.available_width());
        let words = looking::words(&self.looked_for);
        if words.is_empty() {
            return self.page(ui, cx, settings);
        }
        let mut is_any = false;
        let mut opened = None;
        for found in &PARTS {
            let shown = part(ui, found, &words, !is_any, |ui| {
                self.settings_of(ui, cx, settings, found.section);
            });
            is_any |= shown.is_any;
            if shown.is_opened {
                opened = Some(found.section);
            }
        }
        if let Some(section) = opened {
            self.open(section);
        }
        if !is_any {
            let text = "Try other words, or pick a section on the left.";
            empty(ui, Icon::Search, "No settings match", text);
        }
    }

    fn page(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
        let theme = Theme::of(ui.ctx());
        let open = SettingsOf::of(self.section);
        if self.goes_there && self.section == open.first() {
            scroll_to(ui, f32::NEG_INFINITY);
        }
        paragraph(ui, open.name, theme::bold(20.0), theme.text, 28.0);
        ui.add_space(4.0);
        paragraph(ui, open.about, theme::sans(14.0), theme.muted, 20.0);
        ui.add_space(28.0);
        for section in open.sections {
            if *section != open.first() {
                if self.goes_there && self.section == *section {
                    scroll_to(ui, ui.cursor().top());
                }
                ui.add_space(32.0);
                let width = ui.max_rect().x_range();
                ui.painter()
                    .hline(width, ui.cursor().top() + 0.5, theme.line());
                ui.add_space(33.0);
            }
            let part = Part::of(*section);
            if open.sections.len() > 1 && part.is_named() {
                name_of(ui, part);
            }
            ui.push_id(part.name, |ui| {
                looking::all(ui, |ui| self.settings_of(ui, cx, settings, *section));
            });
        }
        // The rows may just have found out how high they are.
        if !ui.ctx().will_discard() {
            self.goes_there = false;
        }
    }

    fn settings_of(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        settings: &mut Settings,
        section: Section,
    ) {
        match section {
            Section::Account => account::show(ui, cx, settings),
            Section::Alerts => account::alerts(ui, settings),
            Section::Appearance => appearance::show(ui, settings),
            Section::Playback => playback::show(ui, settings),
            Section::Discord => playback::discord(ui, settings),
            Section::Mpv => mpv::show(ui, cx, settings, &mut self.installed),
            Section::Conversion => conversion::show(ui, cx, settings, &mut self.installed),
            Section::Library => library::show(ui, cx, settings),
            Section::Online => online::show(ui, cx, settings, &mut self.installed),
            Section::Torrents => torrents::show(ui, cx, settings),
            Section::Manga => manga::show(ui, cx, settings),
            Section::Extensions => extensions::show(ui, cx, settings),
            Section::Devices => self.devices.show(ui, cx, settings),
            Section::Network => self.network.show(ui, cx, settings),
            Section::Desktop => desktop::show(ui, cx, settings, &mut self.installed),
            Section::Data => {
                self.backup.show(ui, cx);
                self.data.show(ui, cx);
            }
            Section::Logs => self.logs.show(ui, cx),
            Section::Updates => self.updates.show(ui, cx, settings),
        }
    }
}

/// Scrolls the page to have this right below the bar, or to its top.
fn scroll_to(ui: &Ui, top: f32) {
    let above = BAR_HEIGHT + 24.0;
    let top = (top - above).max(ui.max_rect().top() - 4.0 * above);
    let at = Rect::from_min_size(pos2(ui.max_rect().left(), top), vec2(1.0, 1.0));
    ui.scroll_to_rect_animation(at, Some(Align::Min), ScrollAnimation::none());
}

/// What a part of a page is called, above its settings.
fn name_of(ui: &mut Ui, part: &Part) {
    let theme = Theme::of(ui.ctx());
    let width = ui.available_width() - 24.0;
    let name = words_of(ui, part.name, theme::bold(16.0), theme.text, 24.0, width);
    let size = vec2(name.size().x + 24.0, 24.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let at = rect.left_center() + vec2(8.0, 0.0);
    paint_icon(ui.painter(), at, part.icon, 16.0, theme.muted);
    let at = rect.min + vec2(24.0, 0.0);
    ui.painter().galley(at, name, theme.text);
    ui.add_space(4.0);
    paragraph(ui, part.about, theme::sans(14.0), theme.muted, 20.0);
    ui.add_space(32.0);
}
