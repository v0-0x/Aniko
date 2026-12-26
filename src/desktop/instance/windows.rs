//! Calling the Sabiko that runs through an event of Windows'.

use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Result};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::{fs, ptr};

use windows_sys::Win32::Foundation::WAIT_OBJECT_0;
use windows_sys::Win32::System::Threading::{
    CreateEventW, INFINITE, SetEvent, WaitForSingleObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use super::Call;
use crate::util::windows::wide;

pub struct Calls(OwnedHandle);

impl Calls {
    pub fn listen(dir: &Path) -> Result<Self> {
        event(dir).map(Self)
    }

    /// Does `on_call` for each, for as long as Sabiko runs.
    pub fn answer(self, on_call: impl Fn(Call)) {
        // SAFETY: the handle is open.
        while unsafe { WaitForSingleObject(self.0.as_raw_handle(), INFINITE) } == WAIT_OBJECT_0 {
            on_call(Call::default());
        }
    }
}

/// Asks the Sabiko that runs to show its window.
pub fn call(dir: &Path, _: &Call) {
    // It may not come to the front by itself, but this one was just started
    // by the user and can let it.
    // SAFETY: only says so.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    // An event that's set stays so until the other looks.
    // SAFETY: the handle is open.
    let called = event(dir).map(|event| unsafe { SetEvent(event.as_raw_handle()) });
    if !matches!(called, Ok(is_set) if is_set != 0) {
        crate::log!("Sabiko runs already, but doesn't answer");
    }
}

/// The event of the Sabiko with this data folder. Whoever asks first makes it.
fn event(dir: &Path) -> Result<OwnedHandle> {
    let mut hasher = DefaultHasher::new();
    fs::canonicalize(dir)?.hash(&mut hasher);
    let name = wide(format!(r"Local\Sabiko-{:016x}", hasher.finish()));
    // SAFETY: a name that ends in a zero; the handle is checked, then owned.
    unsafe {
        let event = CreateEventW(ptr::null(), 0, 0, name.as_ptr());
        if event.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(OwnedHandle::from_raw_handle(event))
    }
}
