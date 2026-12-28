//! What Home says about the other computers and TVs: that one is asleep, is
//! new, or runs another version.

use std::cmp::Ordering;
use std::sync::Arc;

use super::devices::here;
use super::{Device, Grant, Question, Sharing};
use crate::backend::Backend;
use crate::util::Result;

/// Those that were put away, as `id@version`.
const PUT_AWAY: &str = "share:notes-put-away";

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
                (!put_away.contains(&mark(device))).then_some(Self::Differs(age))
            }
        }
    }

    /// What it says, and what that means.
    pub fn text(&self, device: &Device) -> (String, String) {
        let Device { name, version, .. } = device;
        let here = here();
        let app = match device.platform.as_str() {
            "android" => "'s TV app",
            _ => "",
        };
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
                format!("Aniko{app} on {name} can then play this computer's anime."),
            ),
            Self::Asks(Question::Use) => (
                format!("Use {name}'s library?"),
                "It offers its anime to this device. Say yes only if it's one of yours.".to_owned(),
            ),
            Self::Asks(Question::Own) => (
                format!("Is {name} yours?"),
                "It says it uses your AniList account. If it's yours, what you watch on one goes on on the other.".to_owned(),
            ),
            Self::Differs(Ordering::Less) => (
                format!("{name} runs an older Aniko"),
                format!("{version} there, {here} here. Update it on {name}, from its Home page."),
            ),
            Self::Differs(_) => (
                format!("{name} runs a newer Aniko"),
                format!(
                    "{version} there, {here} here. Update this one in Settings › Updates & about."
                ),
            ),
        }
    }
}

fn mark(device: &Device) -> String {
    format!("{}@{}", device.id, device.version)
}

impl Sharing {
    pub fn notes(&self, b: &Backend, devices: &[Device]) -> Vec<(Device, Note)> {
        let put_away: Vec<String> = b.db.get_kv(PUT_AWAY).unwrap_or_default();
        let library = &b.settings().library;
        let has_library = !library.off && !library.folders.is_empty();
        let note = |d: &Device| Some((d.clone(), Note::of(d, &put_away, has_library)?));
        devices.iter().filter_map(note).collect()
    }

    /// Doesn't say again that a device runs the version it has now.
    pub fn put_note_away(&self, b: &Backend, id: &str) -> Result<()> {
        let mut put_away: Vec<String> = b.db.get_kv(PUT_AWAY).unwrap_or_default();
        put_away.retain(|note| note.split('@').next() != Some(id));
        let devices = self.devices(b);
        put_away.extend(devices.iter().filter(|d| d.id == id).map(mark));
        b.db.set_kv(PUT_AWAY, &put_away)
    }

    /// Does what the user says to a question about a device. Says what was
    /// done, unless that's nothing.
    pub fn answer(
        &self,
        b: &Arc<Backend>,
        id: &str,
        question: Question,
        is_yes: bool,
    ) -> Result<Option<String>> {
        if !is_yes {
            match question {
                Question::Own => self.grant(b, id, Grant::Own, false)?,
                _ => self.decline(b, id)?,
            }
            return Ok(None);
        }
        let name = self.name_of(id)?;
        Ok(Some(match question {
            Question::Share => {
                self.grant(b, id, Grant::Library, true)?;
                format!("Sharing this library with {name}. More in Settings › Devices & network.")
            }
            Question::Use => {
                self.accept(b, id)?;
                format!("Using {name}'s library. More in Settings › Devices & network.")
            }
            Question::Own => {
                self.grant(b, id, Grant::Own, true)?;
                format!("What you watch is kept in step with {name}.")
            }
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn says_what_matters_about_a_device() {
        let mut device = Device {
            id: "a".to_owned(),
            version: "Sabiko 0.0.1".to_owned(),
            is_online: true,
            ..Device::default()
        };
        let of = |device: &Device, has_library| Note::of(device, &[], has_library);
        assert_eq!(of(&device, true), Some(Note::Asks(Question::Share)));
        assert_eq!(of(&device, false), None);
        device.is_allowed = true;
        assert_eq!(of(&device, true), None);
        // It's asked about also when its library was declined.
        (device.is_own_unknown, device.is_declined) = (true, true);
        assert_eq!(of(&device, false), Some(Note::Asks(Question::Own)));
        (device.is_own_unknown, device.is_declined) = (false, false);
        device.age = Some(Ordering::Less);
        assert_eq!(of(&device, true), Some(Note::Differs(Ordering::Less)));
        assert_eq!(Note::of(&device, &[mark(&device)], true), None);
        device.is_asleep = true;
        assert_eq!(of(&device, true), Some(Note::Asleep));
    }
}
