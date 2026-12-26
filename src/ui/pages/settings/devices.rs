//! The other computers and TVs at home: what each gets from this one, and
//! what this one uses of theirs.

use std::cmp::Ordering;

use egui::{Key, RichText, Ui, vec2};
use lucide_icons::Icon;

use super::{committed_field, looking, setting, setting_row, toggle};
use crate::backend::NoticeKind;
use crate::jobs::Task;
use crate::settings::{Settings, SharingSettings};
use crate::share::{Device, Grant, VERSION};
use crate::ui::cx::Cx;
use crate::ui::devices::{Around, wake};
use crate::ui::parental::{ParentalDialog, ParentalHere};
use crate::ui::theme::Theme;
use crate::ui::upload::UploadDialog;
use crate::ui::widgets::{
    Look, button, dialog, dropdown, heading, icon_button, line, list_row, muted, name_and_facts,
    rows, switch, text_field,
};
use crate::util::format::{ago, count, time_of_day};

/// What a device is looked for by.
const ABOUT: &str = "other computers tv devices on this network share my library with \
                     use its library upload wake remove download here anilist account \
                     parental controls pin genres 18+ hub send everything login";

#[derive(Default)]
pub struct DevicesSection {
    around: Around,
    here: ParentalHere,
    address: String,
    /// The one that's being added by its address, or a hub given something.
    working: Option<Task<bool>>,
    dialog: Option<Dialog>,
}

enum Dialog {
    Parental(Box<ParentalDialog>),
    Upload(UploadDialog),
    Remove(Device),
}

/// What's asked for on the page.
enum Act {
    Grant(Grant, bool),
    Use,
    Wake,
    UseAccount(bool),
    SendEverything,
    GiveLogin,
    Open(Dialog),
}

impl DevicesSection {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
        if self.working.as_ref().and_then(Task::take).is_some() {
            self.working = None;
            self.around.look_again();
        }
        let sharing = &mut settings.sharing;
        let controls = cx.backend.sharing.controls();
        if let Some(controls) = &controls {
            self.here.show(ui, cx, controls);
        }
        let help = "Watch the libraries of your other computers with Sabiko or Aniko, and let them and your TV watch this one. Turn it on on each.";
        setting(ui, "Library sharing", help, |ui| {
            // It stays on while someone keeps things away here.
            ui.add_enabled_ui(controls.is_none(), |ui| switch(ui, &mut sharing.enabled));
        });
        if sharing.enabled {
            let devices = self.around.devices(ui, cx);
            let has_hub = devices.iter().any(|d| d.is_hub);
            sharing_settings(ui, cx, sharing, has_hub);
            if cx.settings.sharing.enabled && looking::shows(ui, ABOUT) {
                self.devices(ui, cx, &devices);
            }
            goes_to(ui, sharing, &devices);
            self.add_by_address(ui, cx);
        }
        looking::part(ui, "While other devices watch");
        let help = if cx.backend.sharing.is_kept_awake() {
            "Staying awake now: another device is playing from it."
        } else {
            "While another device plays from it, and for 15 minutes after."
        };
        let name = "Keep this computer awake";
        toggle(ui, name, help, &mut sharing.keep_awake);
        self.show_dialog(ui.ctx(), cx);
    }

    fn devices(&mut self, ui: &mut Ui, cx: &Cx<'_>, devices: &[Device]) {
        ui.add_space(12.0);
        heading(ui, "Devices on this network", None);
        let sharing = &cx.backend.sharing;
        line(ui, |ui| {
            let addresses = sharing.addresses(cx.backend);
            muted(
                ui,
                if addresses.is_empty() {
                    "This computer isn't on a network.".to_owned()
                } else {
                    format!("This computer is at {}.", addresses.join(", "))
                },
            );
            if button(ui, Look::Word, Some(Icon::RefreshCw), "Refresh").clicked() {
                sharing.refresh();
                self.around.look_again();
            }
        });
        if devices.is_empty() {
            muted(
                ui,
                if sharing.is_findable() {
                    "Looking for other devices. Turn on library sharing there too."
                } else {
                    "Another program uses the network port that devices find each other by. Add them by their address."
                },
            );
        }
        let mut act = None;
        rows(ui, |ui| {
            for device in devices {
                ui.push_id(&device.id, |ui| {
                    let asked = self.device(ui, cx, device);
                    if let Some(asked) = asked {
                        act = Some((device.clone(), asked));
                    }
                });
            }
        });
        ui.add_space(20.0);
        if let Some((device, act)) = act {
            self.act(cx, device, act);
            self.around.look_again();
        }
    }

    /// A device, and below it what goes with it.
    fn device(&self, ui: &mut Ui, cx: &Cx<'_>, device: &Device) -> Option<Act> {
        let mut act = None;
        let facts = facts(device);
        let (row, rect) = list_row(ui, 62.0, 400.0, |ui| {
            if !device.is_online && icon_button(ui, Icon::X, "Remove").clicked() {
                act = Some(Act::Open(Dialog::Remove(device.clone())));
            }
            if !device.is_hub {
                let mut is_shared = device.is_allowed;
                switch(ui, &mut is_shared);
                if is_shared != device.is_allowed {
                    act = Some(Act::Grant(Grant::Library, is_shared));
                }
                ui.add_space(8.0);
                muted(ui, "Share my library");
            }
            if device.is_waking {
                muted(ui, "Waking…");
            } else if !device.is_online
                && device.can_wake
                && button(ui, Look::Word, Some(Icon::Moon), "Wake").clicked()
            {
                act = Some(Act::Wake);
            }
            if device.offers && button(ui, Look::Word, None, "Use its library").clicked() {
                act = Some(Act::Use);
            }
            if device.takes_downloads
                && button(ui, Look::Word, Some(Icon::Upload), "Upload").clicked()
            {
                let dialog = UploadDialog::new(cx, &device.id);
                act = Some(Act::Open(Dialog::Upload(dialog)));
            }
        });
        let theme = Theme::of(ui.ctx());
        let color = if device.is_online {
            theme.good()
        } else {
            theme.ink(0.25)
        };
        let center = rect.left_center() + vec2(5.0, -10.0);
        ui.painter().circle_filled(center, 4.0, color);
        let words = rect.with_min_x(rect.left() + 20.0);
        name_and_facts(ui, words, &device.name, &facts, theme.muted);
        row.on_hover_text(facts);
        ui.horizontal(|ui| {
            ui.add_space(20.0);
            ui.vertical(|ui| {
                let given = self.given(ui, cx, device);
                act = act.take().or(given);
            });
        });
        act
    }

    /// What a device gets beside the library, and gives.
    fn given(&self, ui: &mut Ui, cx: &Cx<'_>, device: &Device) -> Option<Act> {
        let mut act = None;
        ui.spacing_mut().item_spacing.y = 0.0;
        ui.add_space(8.0);
        version_note(ui, device);
        if device.is_hub {
            act = self.hub(ui, cx, device);
        } else if device.is_allowed {
            let grants = [
                (
                    Grant::Account,
                    device.may_use_account,
                    "Share my AniList account",
                    "What it watches updates your list and progress.",
                ),
                (
                    Grant::Downloads,
                    device.may_download,
                    "Let it download here",
                    "Its downloads, torrents and uploads go to this computer's library.",
                ),
            ];
            for (grant, is_given, name, help) in grants {
                setting_row(ui, name, help, |ui| {
                    let mut is_on = is_given;
                    switch(ui, &mut is_on);
                    if is_on != is_given {
                        act = Some(Act::Grant(grant, is_on));
                    }
                });
            }
            let help = "Block 18+ anime, genres or titles, and see what it watched.";
            setting_row(ui, "Parental controls", help, |ui| {
                let label = if device.has_rules { "Change" } else { "Set up" };
                if button(ui, Look::Word, Some(Icon::ShieldCheck), label).clicked() {
                    let dialog = Box::new(ParentalDialog::new(cx, &device.id, &device.name));
                    act = Some(Act::Open(Dialog::Parental(dialog)));
                }
                if device.has_rules {
                    ui.label(RichText::new("On").size(13.0).color(theme_good(ui)));
                }
            });
        }
        if device.shares && device.shares_account {
            let name = &device.name;
            let (title, help, label) = if device.is_account_used {
                (
                    format!("Using the AniList account {name} shares"),
                    "Your list and progress here are that account's.",
                    "Stop using it",
                )
            } else {
                (
                    format!("{name} shares its AniList account with you"),
                    "Use it here instead of this computer's own login.",
                    "Use it",
                )
            };
            setting_row(ui, &title, help, |ui| {
                if button(ui, Look::Word, None, label).clicked() {
                    act = Some(Act::UseAccount(!device.is_account_used));
                }
            });
        }
        act
    }

    fn hub(&self, ui: &mut Ui, cx: &Cx<'_>, hub: &Device) -> Option<Act> {
        let note = |ui: &mut Ui, text: &str| {
            muted(ui, text);
            ui.add_space(14.0);
        };
        if !hub.shares {
            let text = match &hub.address {
                Some(address) if hub.is_online => format!(
                    "On its dashboard (http://{address}), turn on Devices › this device › Share the library."
                ),
                _ => "It's off or away.".to_owned(),
            };
            note(ui, &text);
            return None;
        }
        if cx.backend.account() == 0 {
            let text = "Keeps this computer in step with others on the same AniList account.";
            note(ui, text);
            return None;
        }
        let mut act = None;
        let is_free = self.working.is_none();
        let mut ask = |ui: &mut Ui, name, help, label, wanted: Act| {
            setting_row(ui, name, help, |ui| {
                let show = |ui: &mut Ui| button(ui, Look::Word, None, label).clicked();
                if ui.add_enabled_ui(is_free, show).inner {
                    act = Some(wanted);
                }
            });
        };
        ask(
            ui,
            "Send it everything from this computer",
            "Your AniList login, theme, player settings and what you watched.",
            "Send",
            Act::SendEverything,
        );
        ask(
            ui,
            "Give it my AniList login",
            "It can then log in the devices you choose on its dashboard, like a TV.",
            "Give",
            Act::GiveLogin,
        );
        act
    }

    fn act(&mut self, cx: &Cx<'_>, device: Device, act: Act) {
        let Device { id, name, .. } = device.clone();
        match act {
            Act::Grant(grant, is_given) => {
                cx.backend
                    .attempt(move |b| b.sharing.grant(b, &id, grant, is_given));
            }
            Act::Use => {
                cx.backend.attempt(move |b| b.sharing.accept(b, &id));
            }
            Act::Wake => wake(cx, &device),
            Act::UseAccount(true) => {
                cx.backend.attempt(move |b| {
                    b.sharing.use_account_of(b, &id)?;
                    b.notify(
                        NoticeKind::Success,
                        format!("Using {name}'s AniList account"),
                    );
                    Ok(())
                });
            }
            Act::UseAccount(false) => cx.backend.logout(),
            Act::SendEverything => {
                self.working = Some(cx.backend.attempt(move |b| {
                    let done = b.sharing.send_everything(b, &id)?;
                    b.notify(NoticeKind::Success, done);
                    Ok(())
                }));
            }
            Act::GiveLogin => {
                self.working = Some(cx.backend.attempt(move |b| {
                    b.sharing.give_login(b, &id)?;
                    b.notify(
                        NoticeKind::Success,
                        format!("{name} has your AniList login"),
                    );
                    Ok(())
                }));
            }
            Act::Open(dialog) => self.dialog = Some(dialog),
        }
    }

    fn add_by_address(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let help = "For devices that don't find each other. The other one shows its address in these settings.";
        setting(ui, "Add by address", help, |ui| {
            let is_free = self.working.is_none() && !self.address.trim().is_empty();
            let show = |ui: &mut Ui| button(ui, Look::Word, None, "Add").clicked();
            let is_clicked = ui.add_enabled_ui(is_free, show).inner;
            let field = text_field(ui, &mut self.address, "192.168.1.20:43211", 200.0);
            let is_entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            if is_free && (is_clicked || is_entered) {
                let address = self.address.trim().to_owned();
                self.working = Some(cx.backend.attempt(move |b| {
                    let name = b.sharing.connect(b, &address)?;
                    b.notify(NoticeKind::Success, format!("Found {name}"));
                    Ok(())
                }));
            }
        });
    }

    fn show_dialog(&mut self, ui: &egui::Context, cx: &Cx<'_>) {
        let stays = match &mut self.dialog {
            Some(Dialog::Parental(dialog)) => dialog.show(ui, cx),
            Some(Dialog::Upload(dialog)) => dialog.show(ui, cx),
            Some(Dialog::Remove(device)) => remove(ui, cx, device),
            None => return,
        };
        if !stays {
            self.dialog = None;
            self.around.look_again();
        }
    }
}

fn theme_good(ui: &Ui) -> egui::Color32 {
    Theme::of(ui.ctx()).good()
}

/// Asks whether to forget a device. Says whether it stays open.
fn remove(ui: &egui::Context, cx: &Cx<'_>, device: &Device) -> bool {
    let mut is_done = false;
    let title = format!("Remove {}?", device.name);
    let shown = dialog(ui, "remove device", &title, 420.0, |ui| {
        muted(
            ui,
            "What it may have is forgotten too. It's back on this list when it's back on the network.",
        );
        ui.add_space(12.0);
        line(ui, |ui| {
            if button(ui, Look::Filled, None, "Remove").clicked() {
                let id = device.id.clone();
                cx.backend.run(move |b| b.sharing.forget(b, &id));
                is_done = true;
            }
            is_done |= button(ui, Look::Word, None, "Cancel").clicked();
        });
    });
    !is_done && !shown.should_close()
}

fn sharing_settings(ui: &mut Ui, cx: &Cx<'_>, sharing: &mut SharingSettings, has_hub: bool) {
    let help = "What the other devices call this one.";
    setting(ui, "Name on the network", help, |ui| {
        let usual = if sharing.name.is_empty() {
            cx.backend.sharing.name(cx.backend)
        } else {
            "This computer's name".to_owned()
        };
        let name = &mut sharing.name;
        committed_field(ui, "network-name", name, &usual, 220.0, false);
    });
    let help =
        "When a device you share with is back on the network. The button on Home does it at once.";
    let name = "Sync what you watched by itself";
    toggle(ui, name, help, &mut sharing.auto_sync);
    if !has_hub {
        return;
    }
    let help = "Colors, look and player settings, on devices using your AniList account.";
    let name = "Same theme on all my devices";
    toggle(ui, name, help, &mut sharing.sync_prefs);
    let help = match cx.backend.sharing.lists_synced() {
        _ if !sharing.sync_lists => {
            "Off, each device's list, watch order and playlists stay as they are.".to_owned()
        }
        Some((at, with)) => format!(
            "What you remove on one is removed on all. Last synced with {with} at {}.",
            time_of_day(at)
        ),
        None => "What you remove on one is removed on all. Not synced yet: waiting for the hub."
            .to_owned(),
    };
    let name = "Same list and watch order on all my devices (experimental)";
    toggle(ui, name, &help, &mut sharing.sync_lists);
}

/// Where what's downloaded from here goes.
fn goes_to(ui: &mut Ui, sharing: &mut SharingSettings, devices: &[Device]) {
    let is_chosen = |d: &&Device| d.takes_downloads || d.id == sharing.download_to;
    let hosts: Vec<_> = devices.iter().filter(is_chosen).collect();
    if hosts.is_empty() && sharing.download_to.is_empty() {
        return;
    }
    let help = "Episodes, torrents and what the auto downloader takes.";
    setting(ui, "Downloads from this computer go to", help, |ui| {
        let mut options = vec![(String::new(), "This computer")];
        options.extend(hosts.iter().map(|d| (d.id.clone(), d.name.as_str())));
        if hosts.is_empty() {
            options.push((sharing.download_to.clone(), "A device that's gone"));
        }
        dropdown(ui, "download to", &mut sharing.download_to, &options);
    });
}

fn facts(device: &Device) -> String {
    let mut facts = Vec::new();
    facts.extend(device.address.clone());
    if device.is_hub {
        facts.push("Hub".to_owned());
    } else if !device.version.is_empty() {
        let on = match device.platform.as_str() {
            "android" => " for Android",
            _ => "",
        };
        facts.push(format!("{}{on}", device.version));
    }
    if !device.is_online && device.seen > 0 {
        facts.push(format!("seen {}", ago(device.seen)));
    }
    if device.shares {
        facts.push(match device.files {
            0 => "shares its library with you".to_owned(),
            n => format!("shares its library with you ({})", count(n, "file")),
        });
    }
    if device.offers {
        facts.push("offers its library".to_owned());
    }
    if device.is_silent {
        facts.push("doesn't answer".to_owned());
    } else if device.has_no_beacons {
        facts.push(
            "found by its address only: check its firewall, or a network set to Public".to_owned(),
        );
    }
    facts.join(" · ")
}

/// Another version of Sabiko than this one: some things need both up to date.
fn version_note(ui: &mut Ui, device: &Device) {
    let here = VERSION.trim_end_matches("-sabiko");
    let text = match device.age {
        Some(Ordering::Less) => format!(
            "Older than this one ({here}). Update Sabiko on {}.",
            device.name
        ),
        Some(Ordering::Greater) => {
            format!("Newer than this one ({here}). Update here in Settings › Updates.")
        }
        _ => return,
    };
    muted(ui, text);
    ui.add_space(12.0);
}
