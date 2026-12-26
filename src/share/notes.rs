//! What's said of the other devices: a line about each, and what the user is
//! to know or to answer on Home.

use std::cmp::Ordering;
use std::sync::Arc;

use super::devices::{Device, Grant, Question};
use super::{Sharing, VERSION};
use crate::backend::Backend;
use crate::util::format::{ago, count};
use crate::util::{Error, Result};

/// The notes that were put away, as `id@version`.
const PUT_AWAY: &str = "share:notes-put-away";

/// This version, without which program it's of.
fn here() -> &'static str {
    VERSION.trim_end_matches("-sabiko")
}

/// What Home says about a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Note {
    Asleep,
    Asks(Question),
    /// It runs another version than this one.
    Differs(Ordering),
}

impl Note {
    fn of(device: &Device, put_away: &[String], has_library: bool) -> Option<Self> {
        if device.is_asleep {
            return Some(Self::Asleep);
        }
        match device.question() {
            Some(Question::Share) if !has_library => None,
            Some(question) => Some(Self::Asks(question)),
            None => {
                let is_paired = device.is_allowed || device.shares;
                let age = device.age.filter(|age| age.is_ne() && is_paired)?;
                (!put_away.contains(&device.mark())).then_some(Self::Differs(age))
            }
        }
    }

    /// What it says, and more about that.
    pub fn text(self, device: &Device) -> (String, String) {
        let Device { name, version, .. } = device;
        let here = here();
        match self {
            Self::Asleep if device.is_waking => (
                format!("Waking {name}…"),
                "Its library shows up when it answers.".to_owned(),
            ),
            Self::Asleep => (
                format!("{name} is asleep or off"),
                if device.can_wake {
                    "Wake it to see its library.".to_owned()
                } else {
                    "To wake it from here, turn on Wake-on-LAN in its BIOS.".to_owned()
                },
            ),
            Self::Asks(Question::Share) => (
                format!("Share this library with {name}?"),
                "It can then play this computer's anime.".to_owned(),
            ),
            Self::Asks(Question::Use) => (
                format!("Use {name}'s library?"),
                "It offers its anime to this computer. Say yes only if it's one of yours."
                    .to_owned(),
            ),
            Self::Differs(Ordering::Less) => (
                format!("{name} runs an older Sabiko"),
                format!("{version} there, {here} here. Update it on {name}."),
            ),
            Self::Differs(_) => (
                format!("{name} runs a newer Sabiko"),
                format!("{version} there, {here} here. Update this one in Settings › Updates."),
            ),
        }
    }
}

impl Device {
    fn mark(&self) -> String {
        format!("{}@{}", self.id, self.version)
    }

    /// Where it is, what it runs and what it shares, in a line.
    pub fn facts(&self) -> String {
        let mut facts = Vec::new();
        facts.extend(self.address.clone());
        if self.is_hub {
            facts.push("Hub".to_owned());
        } else if !self.version.is_empty() {
            let on = match self.platform.as_str() {
                "android" => " for Android",
                _ => "",
            };
            facts.push(format!("{}{on}", self.version));
        }
        if !self.is_online && self.seen > 0 {
            facts.push(format!("seen {}", ago(self.seen)));
        }
        if self.shares {
            facts.push(match self.files {
                0 => "shares its library with you".to_owned(),
                n => format!("shares its library with you ({})", count(n, "file")),
            });
        }
        if self.offers {
            facts.push("offers its library".to_owned());
        }
        if self.is_silent {
            facts.push("doesn't answer".to_owned());
        } else if self.has_no_beacons {
            facts.push(
                "found by its address only: check its firewall, or a network set to Public"
                    .to_owned(),
            );
        }
        facts.join(" · ")
    }

    /// That it has another version than this one, if so: some things need
    /// both up to date.
    pub fn version_note(&self) -> Option<String> {
        let here = here();
        match self.age? {
            Ordering::Less => Some(format!(
                "Older than this one ({here}). Update Sabiko on {}.",
                self.name
            )),
            Ordering::Greater => Some(format!(
                "Newer than this one ({here}). Update here in Settings › Updates."
            )),
            Ordering::Equal => None,
        }
    }
}

impl Sharing {
    /// The devices that are asleep, new, or on another version.
    pub fn notes(&self, b: &Backend) -> Vec<(Device, Note)> {
        let settings = b.settings();
        if !settings.sharing.enabled {
            return Vec::new();
        }
        let library = &settings.library;
        let has_library = !library.off && !library.folders.is_empty();
        let put_away: Vec<String> = b.db.get_kv(PUT_AWAY).unwrap_or_default();
        let devices = self.devices(b).into_iter();
        devices
            .filter_map(|device| {
                let note = Note::of(&device, &put_away, has_library)?;
                Some((device, note))
            })
            .collect()
    }

    /// Does what the user answered, and says what that means.
    pub fn answer(&self, b: &Arc<Backend>, id: &str, is_yes: bool) -> Result<Option<String>> {
        let devices = self.devices(b);
        let device = devices.iter().find(|device| device.id == id);
        let device = device.ok_or_else(|| Error::new("That device isn't there any more."))?;
        let Some(question) = device.question() else {
            return Ok(None);
        };
        if !is_yes {
            self.decline(b, id)?;
            return Ok(None);
        }
        let name = &device.name;
        Ok(Some(match question {
            Question::Share => {
                self.grant(b, id, Grant::Library, true)?;
                format!("Sharing this library with {name}. More in Settings › Devices.")
            }
            Question::Use => {
                self.accept(b, id)?;
                format!("Using {name}'s library. More in Settings › Devices.")
            }
        }))
    }

    /// Doesn't say again that its version is another one.
    pub fn put_away_note(&self, b: &Backend, id: &str) -> Result<()> {
        let mut put_away: Vec<String> = b.db.get_kv(PUT_AWAY).unwrap_or_default();
        put_away.retain(|note| note.split('@').next() != Some(id));
        let devices = self.devices(b);
        let device = devices.iter().find(|device| device.id == id);
        put_away.extend(device.map(Device::mark));
        b.db.set_kv(PUT_AWAY, &put_away)
    }
}
