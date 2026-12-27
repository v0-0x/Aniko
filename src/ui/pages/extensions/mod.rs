//! The extensions that are installed, and the marketplace.

mod dialogs;
mod installed;
mod market;
mod permission;
mod row;

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use egui::Ui;
use lucide_icons::Icon;

use crate::backend::{Backend, NoticeKind};
use crate::extensions::{self, Entry, Extension, Kind};
use crate::jobs::{Fetch, Task};
use crate::ui::cx::{Cx, Page};
use crate::ui::pages::content;
use crate::ui::widgets::{Button, chips, icon_button, page_title_with};
use crate::util::Result;
use crate::util::format::count;
use dialogs::Dialog;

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
    /// The marketplace's address in what sorts it, while that's open.
    address: Option<String>,
    /// The newer versions there are, by the extensions' ids.
    updates: Fetch<BTreeMap<String, String>>,
    /// The plugins that are allowed what they ask for, at that revision.
    allowed: (Option<u64>, BTreeSet<String>),
    /// Something being installed or changed: a plugin that has to be allowed
    /// something next comes of it.
    acting: Option<Task<Option<Arc<Extension>>>>,
    /// The one of the marketplace that was to be installed last.
    installing: Option<String>,
    dialog: Option<Dialog>,
}

impl ExtensionsPage {
    pub fn at_marketplace() -> Self {
        Self {
            tab: Tab::Marketplace,
            ..Self::default()
        }
    }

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
                n => format!("{} available", count(n, "update")),
            };
            b.notify(NoticeKind::Success, text);
            Ok(newer.into_iter().collect())
        };
        self.updates.start(cx.backend.run(look));
    }
}

impl Page for ExtensionsPage {
    fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>) {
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
            ui.spacing_mut().item_spacing.y = 0.0;
            page_title_with(ui, "Extensions", |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icon_button(ui, Icon::Link2, "Install from URL").clicked() {
                    self.dialog = Some(Dialog::Address(String::new()));
                }
                if self.tab == Tab::Installed && !installed.is_empty() {
                    let check = Button::icon(Icon::RefreshCw, "Check for updates");
                    let is_checking = self.updates.is_loading();
                    if check.loading(is_checking).show(ui).clicked() {
                        self.look_for_updates(cx);
                    }
                }
                ui.add_space(4.0);
                let pages = [
                    (Tab::Installed, "Installed", Some(installed.len())),
                    (Tab::Marketplace, "Marketplace", None),
                ];
                chips(ui, &mut self.tab, &pages);
            });
            ui.add_space(26.0);
            match self.tab {
                Tab::Installed => self.show_installed(ui, cx, &installed),
                Tab::Marketplace => self.show_market(ui, cx, &installed),
            }
        });
        self.show_dialog(ui.ctx(), cx);
    }
}
