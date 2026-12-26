//! The lock screen on Windows, which only tells windows when it comes: it's
//! asked now and then instead.

use std::io::Result;
use std::time::Duration;
use std::{ptr, thread};

use windows_sys::Win32::System::RemoteDesktop::{
    WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW,
    WTSQuerySessionInformationW, WTSSessionInfoEx,
};

use crate::util::windows::check;

const PAUSE: Duration = Duration::from_secs(30);

/// Tells whenever it's locked or unlocked, for as long as that's wanted.
pub fn listen(tell: impl Fn(bool) -> bool) -> Result<()> {
    let mut was_locked = false;
    loop {
        thread::sleep(PAUSE);
        let is_locked = is_locked()?;
        if is_locked != was_locked && !tell(is_locked) {
            return Ok(());
        }
        was_locked = is_locked;
    }
}

fn is_locked() -> Result<bool> {
    let mut found = ptr::null_mut();
    let mut size = 0;
    // SAFETY: on success `found` is that kind of information, if it's as large
    // as that; it's copied, then freed the way it has to be.
    unsafe {
        check(WTSQuerySessionInformationW(
            ptr::null_mut(),
            WTS_CURRENT_SESSION,
            WTSSessionInfoEx,
            &raw mut found,
            &raw mut size,
        ))?;
        let is_whole = size as usize >= size_of::<WTSINFOEXW>();
        let state = is_whole.then(|| {
            let session = found.cast::<WTSINFOEXW>().read_unaligned();
            session.Data.WTSInfoExLevel1.SessionFlags
        });
        WTSFreeMemory(found.cast());
        Ok(state == Some(WTS_SESSIONSTATE_LOCK.cast_signed()))
    }
}
