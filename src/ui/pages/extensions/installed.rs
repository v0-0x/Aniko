//! The extensions that are installed, by what they're for.

use std::sync::Arc;

use egui::{Rect, Sense, Ui, vec2};
use lucide_icons::Icon;

use super::row::{Note, Row, columns, noted_height, plain_height, why_height};
use super::{Dialog, ExtensionsPage, Tab};
use crate::extensions::{Extension, Kind};
use crate::ui::cx::Cx;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{
    Item, Look, button, context_menu, empty, icon_button, menu, menu_item, menu_line, paint_icon,
    paint_in_line, switch,
};

/// How wide a row's switch and menu are.
pub const BUTTONS: f32 = 80.0;
/// How high a line of notes is.
const NOTES: f32 = 16.0;

/// What a kind of extensions looks like.
fn icon_of(kind: Kind) -> Icon {
    match kind {
        Kind::Plugin | Kind::Unknown => Icon::Puzzle,
        Kind::Online => Icon::Tv,
        Kind::Torrents => Icon::Magnet,
        Kind::Manga => Icon::BookOpen,
        Kind::CustomSource => Icon::Globe,
    }
}

impl ExtensionsPage {
    pub fn show_installed(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, installed: &[Arc<Extension>]) {
        if installed.is_empty() {
            empty(ui, Icon::Puzzle, "No extensions installed", "");
            ui.vertical_centered(|ui| {
                if button(ui, Look::Filled, None, "Browse the marketplace").clicked() {
                    self.tab = Tab::Marketplace;
                }
            });
            return;
        }
        let mut is_first = true;
        for kind in Kind::ALL {
            let of_kind = installed.iter().filter(|e| e.manifest.kind == kind);
            let of_kind: Vec<_> = of_kind.collect();
            if of_kind.is_empty() {
                continue;
            }
            if !is_first {
                ui.add_space(32.0);
            }
            is_first = false;
            show_kind(ui, kind);
            let height = |ui: &Ui, index: usize| self.height(ui, of_kind[index]);
            let heights: Vec<_> = (0..of_kind.len()).map(|index| height(ui, index)).collect();
            columns(
                ui,
                of_kind.len(),
                |_, index| heights[index],
                |ui, index, rect| {
                    let extension = of_kind[index];
                    ui.push_id(&extension.manifest.id, |ui| {
                        self.installed_row(ui, cx, extension, rect);
                    });
                },
            );
        }
    }

    fn is_allowed(&self, extension: &Extension) -> bool {
        !extension.is_plugin() || self.allowed.1.contains(&extension.manifest.id)
    }

    fn height(&self, ui: &Ui, extension: &Extension) -> f32 {
        let has_about = !extension.manifest.description.is_empty();
        if let Some(why) = extension.failure() {
            let why = why_height(ui, &why, ui.available_width());
            return noted_height(has_about, why.max(NOTES));
        }
        if self.is_allowed(extension) && extension.config_error().is_none() {
            plain_height(has_about)
        } else {
            noted_height(has_about, NOTES)
        }
    }

    /// The newer version of one there is.
    fn update_of(&self, extension: &Extension) -> Option<String> {
        let manifest = &extension.manifest;
        let update = self.updates.get()?.get(&manifest.id)?;
        (*update != manifest.version).then(|| update.clone())
    }

    fn installed_row(
        &mut self,
        ui: &mut Ui,
        cx: &mut Cx<'_>,
        extension: &Arc<Extension>,
        rect: Rect,
    ) {
        let theme = Theme::of(ui.ctx());
        let manifest = &extension.manifest;
        let update = self.update_of(extension);
        let is_allowed = self.is_allowed(extension);
        let is_on = extension.is_on && is_allowed;
        let language = match manifest.language.as_str() {
            "typescript" => "TS",
            _ => "JS",
        };
        let note = |text: &str| Note {
            symbol: None,
            font: theme::sans(12.0),
            text: text.to_owned(),
            color: theme.warning(),
            hint: String::new(),
        };
        let needs_settings = extension.config_error().is_some();
        let notes = [
            (!is_allowed).then(|| note("Permissions needed")),
            needs_settings.then(|| note("Needs configuration")),
        ];
        let is_running = extension.is_running();
        let row = Row {
            icon: &manifest.icon,
            name: &manifest.name,
            facts: vec![
                format!("v{}", manifest.version),
                manifest.author.clone(),
                language.to_owned(),
                manifest.lang.to_uppercase(),
                is_running.then(|| "Running".to_owned()).unwrap_or_default(),
                update
                    .as_ref()
                    .map(|update| format!("{update} available"))
                    .unwrap_or_default(),
            ],
            color: theme.muted,
            about: &manifest.description,
            notes: notes.into_iter().flatten().collect(),
            note_height: NOTES,
            why: extension.failure(),
            is_pale: !is_on,
        };
        let update = update.as_deref();
        let is_free = self.acting.is_none();
        let shown = row.show(ui, cx, rect, |ui, cx| {
            ui.spacing_mut().item_spacing.x = 8.0;
            let more = icon_button(ui, Icon::EllipsisVertical, "More");
            menu(&more).show(|ui| self.installed_menu(ui, cx, extension, update));
            let mut turned = is_on;
            let slot = ui.add_enabled_ui(is_free, |ui| switch(ui, &mut turned));
            if !slot.inner.changed() {
                return;
            }
            if turned && !is_allowed {
                self.dialog = Some(Dialog::Permissions(Arc::clone(extension)));
                return;
            }
            let id = manifest.id.clone();
            self.act(cx, move |b| b.extensions.turn(&id, turned));
        });
        context_menu(&shown).show(|ui| self.installed_menu(ui, cx, extension, update));
    }

    fn installed_menu(
        &mut self,
        ui: &mut Ui,
        cx: &Cx<'_>,
        extension: &Arc<Extension>,
        update: Option<&str>,
    ) {
        let manifest = &extension.manifest;
        if let Some(update) = update
            && menu_item(ui, Icon::CircleArrowUp, &format!("Update to {update}"))
        {
            self.install(cx, manifest.manifest_uri.clone());
        }
        let permissions = if self.is_allowed(extension) {
            "Permissions"
        } else {
            "Review permissions"
        };
        if extension.is_plugin() && menu_item(ui, Icon::ShieldCheck, permissions) {
            self.dialog = Some(Dialog::Permissions(Arc::clone(extension)));
        }
        if extension.has_settings() && menu_item(ui, Icon::Settings2, "Configure") {
            let values = extension.values();
            self.dialog = Some(Dialog::Settings(Arc::clone(extension), values));
        }
        if menu_item(ui, Icon::FileText, "Logs") {
            self.dialog = Some(Dialog::Log(extension.log_lines()));
        }
        if !manifest.website.is_empty() && menu_item(ui, Icon::ExternalLink, "Website") {
            ui.open_url(egui::OpenUrl::new_tab(&manifest.website));
        }
        if manifest.readme.starts_with("http") && menu_item(ui, Icon::BookOpen, "Read more") {
            ui.open_url(egui::OpenUrl::new_tab(&manifest.readme));
        }
        menu_line(ui);
        let uninstall = Item::new("Uninstall").with(Icon::Trash2).danger();
        if uninstall.show(ui) {
            self.dialog = Some(Dialog::Remove(Arc::clone(extension)));
        }
    }
}

/// What the extensions below it are for.
fn show_kind(ui: &mut Ui, kind: Kind) {
    const ICON: f32 = 14.0;
    let theme = Theme::of(ui.ctx());
    let size = vec2(ui.available_width(), 17.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    let center = rect.left_center() + vec2(ICON / 2.0, 0.0);
    let painter = ui.painter();
    paint_icon(painter, center, icon_of(kind), ICON, theme.muted);
    let at = rect.min + vec2(ICON + 8.0, 0.0);
    let (font, room) = (theme::medium(12.0), size.x);
    paint_in_line(painter, at, 17.0, kind.name(), font, theme.muted, room);
    ui.add_space(4.0);
}
