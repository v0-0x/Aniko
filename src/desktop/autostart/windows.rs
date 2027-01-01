//! An entry in the registry, under what starts when this user logs in.

use std::{env, io};

use windows_sys::Win32::System::Registry::HKEY_CURRENT_USER;

use crate::desktop::IN_BACKGROUND;
use crate::util::windows::{registry_value, remove_from_registry, set_registry_text};

const NAME: &str = "Aniko";
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// Where Windows notes what the user turned off in its own settings.
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// The name of the Electron Aniko's entry.
const ELECTRON: &str = "app.kumo.desktop";

pub fn is_on() -> bool {
    is_on_as(NAME)
}

fn is_on_as(name: &str) -> bool {
    let approved = registry_value(HKEY_CURRENT_USER, APPROVED, name);
    // An odd first byte says it's turned off.
    let is_off = approved.is_some_and(|value| value.first().is_some_and(|byte| byte % 2 == 1));
    !is_off && registry_value(HKEY_CURRENT_USER, RUN, name).is_some()
}

/// Goes on with what the Electron Aniko, whose place this one took, was set to.
pub fn take_over() -> io::Result<()> {
    if registry_value(HKEY_CURRENT_USER, RUN, ELECTRON).is_none() {
        return Ok(());
    }
    if is_on_as(ELECTRON) {
        set(true)?;
    }
    remove_from_registry(RUN, ELECTRON)?;
    remove_from_registry(APPROVED, ELECTRON)
}

pub fn set(on: bool) -> io::Result<()> {
    remove_from_registry(APPROVED, NAME)?;
    if !on {
        return remove_from_registry(RUN, NAME);
    }
    let program = env::current_exe()?;
    let command = format!("\"{}\" {IN_BACKGROUND}", program.display());
    set_registry_text(RUN, NAME, command)
}
