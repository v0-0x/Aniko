//! The other computers and TVs at home: what each gets from this one, and
//! what this one uses of theirs.

use egui::{Key, Rect, RichText, Sense, Ui, UiBuilder, vec2};
use lucide_icons::Icon;

use super::fields::Typed;
use super::looking;
use super::rows::{Row, careful, note, paragraph, setting, setting_below, toggle};
use crate::backend::NoticeKind;
use crate::jobs::Task;
use crate::settings::{Settings, SharingSettings};
use crate::share::{Device, Grant};
use crate::ui::cx::{Action, Cx};
use crate::ui::devices::{Around, wake};
use crate::ui::dialogs::Question;
use crate::ui::parental::ParentalHere;
use crate::ui::theme::{self, Theme};
use crate::ui::widgets::{Button, Look, Size, dropdown_of, line, switch, text_field};
use crate::util::format::time_of_day;

/// What a device is looked for by.
const ABOUT: &str = "aniko apps other computers tv devices on this network share my library with \
                     use its library upload wake remove download here anilist account \
                     parental controls pin genres 18+ hub send everything login my device history";

#[derive(Default)]
pub struct DevicesSection {
    around: Around,
    here: ParentalHere,
    address: String,
    /// The one that's being added by its address, or a hub given something.
    working: Option<Task<bool>>,
}

/// What's asked for on the page.
enum Act {
    Grant(Grant, bool),
    Use,
    Wake,
    UseAccount(bool),
    SendEverything,
    GiveLogin,
    /// Asks something over the page.
    Ask(Action),
}

impl DevicesSection {
    pub fn show(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, settings: &mut Settings) {
        if self.working.as_ref().and_then(Task::take).is_some() {
            self.working = None;
            self.around.look_again();
        }
        let sharing = &mut settings.sharing;
        let about = "Watch the libraries of Aniko on your other computers at home, and share yours. Watching updates the list of the computer you watch on.";
        looking::group(ui, "Library sharing", about, |ui| {
            let controls = cx.backend.sharing.controls();
            if let Some(controls) = &controls
                && looking::shows(ui, &["Parental controls lift pin"])
            {
                self.here.show(ui, cx, controls);
            }
            setting(
                ui,
                "Library sharing",
                "Turn it on on both computers.",
                |ui| {
                    // It stays on while someone keeps things away here.
                    ui.add_enabled_ui(controls.is_none(), |ui| switch(ui, &mut sharing.enabled));
                },
            );
            if !sharing.enabled {
                return;
            }
            let devices = self.around.devices(ui, cx);
            let has_hub = devices.iter().any(|d| d.is_hub);
            sharing_settings(ui, cx, sharing, has_hub);
            if cx.settings.sharing.enabled {
                self.devices(ui, cx, &devices);
            }
            goes_to(ui, sharing, &devices);
            self.add_by_address(ui, cx);
        });
        looking::group(ui, "While other devices watch", "", |ui| {
            let help = if cx.backend.sharing.is_kept_awake() {
                "Staying awake now. Another device is playing from it, or just did."
            } else {
                "While another device plays from it, and for 15 minutes after."
            };
            let name = "Keep this computer awake";
            toggle(ui, name, help, &mut sharing.keep_awake);
        });
    }

    fn devices(&mut self, ui: &mut Ui, cx: &mut Cx<'_>, devices: &[Device]) {
        let theme = Theme::of(ui.ctx());
        if looking::shows(ui, &[ABOUT]) {
            self.about(ui, cx);
            if devices.is_empty() {
                let text = if cx.backend.sharing.is_findable() {
                    "Looking for Aniko apps… Turn on library sharing on the other computer too."
                } else {
                    "Another program uses the network port. Add the others by address below."
                };
                ui.add_space(12.0);
                paragraph(ui, text, theme::sans(14.0), theme.muted, 20.0);
                ui.add_space(12.0);
            }
        }
        let mut act = None;
        for device in devices {
            if !looking::shows(ui, &[ABOUT, &device.name]) {
                continue;
            }
            ui.push_id(&device.id, |ui| {
                ui.add_space(14.0);
                if let Some(asked) = self.device(ui, cx, device) {
                    act = Some((device.clone(), asked));
                }
                ui.add_space(14.0);
            });
        }
        if let Some((device, act)) = act {
            self.act(cx, device, act);
            self.around.look_again();
        }
    }

    /// Where this computer is, above the others.
    fn about(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let sharing = &cx.backend.sharing;
        let addresses = sharing.addresses(cx.backend);
        let mut help =
            "Turn on Share my library for those that may watch this computer's anime.".to_owned();
        if !addresses.is_empty() {
            help += &format!(" This computer is at {}.", addresses.join(", "));
        }
        ui.add_space(14.0);
        let row = Row::new("Aniko apps on this network").help(&help);
        row.marked("Share my library").strong().small(ui, |ui| {
            let button = Button::new("Refresh").look(Look::Quiet).size(Size::Small);
            if button.with(Icon::RefreshCw).show(ui).clicked() {
                sharing.refresh();
                self.around.look_again();
            }
        });
        ui.add_space(4.0);
    }

    /// A device, and below it what goes with it.
    fn device(&self, ui: &mut Ui, cx: &Cx<'_>, device: &Device) -> Option<Act> {
        let theme = Theme::of(ui.ctx());
        let mut act = None;
        let facts = device.facts();
        let color = if device.is_online {
            theme::rgb(0x00_d4_92)
        } else {
            theme.ink(0.2)
        };
        let row = Row::new(&device.name).help(&facts).dot(color);
        row.strong().small(ui, |ui| {
            ui.spacing_mut().item_spacing.x = 12.0;
            act = beside(ui, device);
        });
        if let Some(text) = device.version_note() {
            ui.add_space(4.0);
            paragraph(ui, &text, theme::sans(12.0), careful(theme), 16.0);
        }
        let given = indented(ui, |ui| self.given(ui, cx, device));
        act.or(given)
    }

    /// What a device gets beside the library, and gives.
    fn given(&self, ui: &mut Ui, cx: &Cx<'_>, device: &Device) -> Option<Act> {
        let mut act = None;
        if device.is_on_my_account {
            let help = "It says it uses your AniList account. What you watch is kept in step with it when it's yours.";
            Row::new("This is my device").help(help).small(ui, |ui| {
                let mut is_own = device.is_own;
                if switch(ui, &mut is_own).changed() {
                    act = Some(Act::Grant(Grant::Own, is_own));
                }
            });
            ui.add_space(12.0);
        }
        if device.is_hub {
            act = act.or(self.hub(ui, cx, device));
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
                Row::new(name).help(help).small(ui, |ui| {
                    let mut is_on = is_given;
                    if switch(ui, &mut is_on).changed() {
                        act = Some(Act::Grant(grant, is_on));
                    }
                });
                ui.add_space(12.0);
            }
            let help = "Block 18+ anime, genres or titles, and see what it watched.";
            let is_on = device.has_rules.then(|| ("On", Theme::of(ui.ctx()).good()));
            let row = Row::new("Parental controls").help(help).badge(is_on);
            row.small(ui, |ui| {
                let label = if device.has_rules { "Change" } else { "Set up" };
                let button = Button::new(label).size(Size::Small);
                if button.with(Icon::ShieldCheck).show(ui).clicked() {
                    let (id, name) = (device.id.clone(), device.name.clone());
                    act = Some(Act::Ask(Action::Control(id, name)));
                }
            });
            ui.add_space(12.0);
        }
        if device.shares && device.shares_account {
            let name = &device.name;
            let (title, help, label, look) = if device.is_account_used {
                (
                    format!("Using {name}'s AniList account"),
                    "Your list and progress here are that account's.",
                    "Stop using it",
                    Look::Quiet,
                )
            } else {
                (
                    format!("{name} shares its AniList account with you"),
                    "Use it here instead of this device's own login.",
                    "Use it",
                    Look::Filled,
                )
            };
            Row::new(&title).help(help).small(ui, |ui| {
                let button = Button::new(label).look(look).size(Size::Small);
                if button.show(ui).clicked() {
                    act = Some(Act::UseAccount(!device.is_account_used));
                }
            });
            ui.add_space(12.0);
        }
        act
    }

    fn hub(&self, ui: &mut Ui, cx: &Cx<'_>, hub: &Device) -> Option<Act> {
        let note = |ui: &mut Ui, text: &str| {
            let color = Theme::of(ui.ctx()).faint;
            paragraph(ui, text, theme::sans(12.0), color, 19.5);
            ui.add_space(12.0);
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
            let text = "Keeps this device in sync with others on the same AniList account.";
            note(ui, text);
            return None;
        }
        let mut act = None;
        let is_free = self.working.is_none();
        let mut ask = |ui: &mut Ui, name, help, label, look, wanted: Act| {
            Row::new(name).help(help).small(ui, |ui| {
                let button = Button::new(label).look(look).size(Size::Small);
                let show = |ui: &mut Ui| button.show(ui).clicked();
                if ui.add_enabled_ui(is_free, show).inner {
                    act = Some(wanted);
                }
            });
            ui.add_space(12.0);
        };
        ask(
            ui,
            "Send it everything from this device",
            "Your AniList login, theme, player settings and watch positions.",
            "Send",
            Look::Filled,
            Act::SendEverything,
        );
        ask(
            ui,
            "Give it my AniList login",
            "Lets it log in devices you choose on its dashboard, like a TV.",
            "Give",
            Look::Word,
            Act::GiveLogin,
        );
        act
    }

    fn act(&mut self, cx: &mut Cx<'_>, device: Device, act: Act) {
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
            Act::Ask(action) => cx.actions.push(action),
        }
    }

    fn add_by_address(&mut self, ui: &mut Ui, cx: &Cx<'_>) {
        let help = "For computers that don't find each other. The address is in the other computer's settings.";
        setting_below(ui, "Add by address", help, |ui| {
            line(ui, |ui| {
                let is_working = self.working.is_some();
                let has_one = !self.address.trim().is_empty();
                let width = ui.available_width() - 70.0;
                let field = text_field(ui, &mut self.address, "192.168.1.20:43211", width);
                let show = |ui: &mut Ui| Button::new("Add").show(ui).clicked();
                let is_clicked = ui.add_enabled_ui(has_one && !is_working, show).inner;
                let is_entered = field.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if has_one && !is_working && (is_clicked || is_entered) {
                    let address = std::mem::take(&mut self.address);
                    self.working = Some(cx.backend.attempt(move |b| {
                        let name = b.sharing.connect(b, address.trim())?;
                        b.notify(NoticeKind::Success, format!("Found {name}"));
                        Ok(())
                    }));
                }
            });
        });
    }
}

/// What can be done with a device, from the right.
fn beside(ui: &mut Ui, device: &Device) -> Option<Act> {
    let mut act = None;
    let button = |ui: &mut Ui, symbol: Option<Icon>, label: &str| {
        let button = Button::new(label).look(Look::Quiet).size(Size::Small);
        let button = button.with(symbol).loading(label == "Waking…");
        button.show(ui).clicked()
    };
    if !device.is_online {
        let remove = Button::icon(Icon::X, "Remove").size(Size::Small);
        if remove.show(ui).clicked() {
            let question = Question::RemoveDevice(device.id.clone(), device.name.clone());
            act = Some(Act::Ask(Action::Ask(question)));
        }
    }
    if !device.is_hub {
        let mut is_shared = device.is_allowed;
        if switch(ui, &mut is_shared).changed() {
            act = Some(Act::Grant(Grant::Library, is_shared));
        }
        let color = Theme::of(ui.ctx()).muted;
        let font = theme::sans(12.0);
        ui.label(RichText::new("Share my library").font(font).color(color));
    }
    if !device.is_online && device.can_wake {
        let label = if device.is_waking {
            "Waking…"
        } else {
            "Wake"
        };
        if button(ui, Some(Icon::Moon), label) {
            act = Some(Act::Wake);
        }
    }
    if device.offers && button(ui, None, "Use its library") {
        act = Some(Act::Use);
    }
    if device.takes_downloads && button(ui, Some(Icon::Upload), "Upload") {
        act = Some(Act::Ask(Action::Upload(Some(device.id.clone()))));
    }
    act
}

/// Has a line at the left of what goes with a device, if anything does.
fn indented<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    const LEFT: f32 = 21.0;
    let whole = ui.available_rect_before_wrap();
    let place = Rect::from_min_max(whole.min + vec2(LEFT, 12.0), whole.max);
    let mut inside = ui.new_child(UiBuilder::new().id_salt("given").max_rect(place));
    let result = add(&mut inside);
    // Each ends with room for the next.
    let bottom = inside.min_rect().bottom() - 12.0;
    if bottom > place.top() {
        let x = whole.left() + 4.5;
        let line = Theme::of(ui.ctx()).line();
        ui.painter().vline(x, place.top()..=bottom, line);
        ui.allocate_rect(whole.with_max_y(bottom), Sense::hover());
    }
    result
}

fn sharing_settings(ui: &mut Ui, cx: &Cx<'_>, sharing: &mut SharingSettings, has_hub: bool) {
    let help = "Shown to the other Aniko apps.";
    setting_below(ui, "Name on the network", help, |ui| {
        let usual = if sharing.name.is_empty() {
            cx.backend.sharing.name(cx.backend)
        } else {
            "This computer's name".to_owned()
        };
        Typed::new(&usual).show(ui, &mut sharing.name);
    });
    let help = "When a paired device comes back on the network. Sync on Home does it at once.";
    let name = "Sync watch history by itself";
    toggle(ui, name, help, &mut sharing.auto_sync);
    if !has_hub {
        return;
    }
    let help = "Colors, look and player settings, on devices using your AniList account.";
    let name = "Same theme on all my devices";
    toggle(ui, name, help, &mut sharing.sync_prefs);
    let theme = Theme::of(ui.ctx());
    let help = "What you remove on one device is removed on all. Turning this off leaves each device's list as it is.";
    let row = Row::new("Same list and watch order on all my devices").help(help);
    let row = row.badge(Some(("Experimental", theme.warning())));
    row.beside(ui, |ui| {
        switch(ui, &mut sharing.sync_lists);
    });
    if sharing.sync_lists {
        let text = match cx.backend.sharing.lists_synced() {
            Some((at, with)) => {
                format!("Lists last synced with {with} at {}.", time_of_day(at))
            }
            None => "Lists not synced yet. Waiting for the hub.".to_owned(),
        };
        note(ui, &text, theme.faint);
    }
}

/// Where what's downloaded from here goes.
fn goes_to(ui: &mut Ui, sharing: &mut SharingSettings, devices: &[Device]) {
    let is_chosen = |d: &&Device| d.takes_downloads || d.id == sharing.download_to;
    let hosts: Vec<_> = devices.iter().filter(is_chosen).collect();
    if hosts.is_empty() && sharing.download_to.is_empty() {
        return;
    }
    setting(ui, "Downloads from this device go to", "", |ui| {
        let mut options = vec![(String::new(), "This device")];
        options.extend(hosts.iter().map(|d| (d.id.clone(), d.name.as_str())));
        if hosts.is_empty() {
            options.push((sharing.download_to.clone(), "A device that's gone"));
        }
        let chosen = &mut sharing.download_to;
        dropdown_of(ui, "download to", 192.0, chosen, &options);
    });
}
