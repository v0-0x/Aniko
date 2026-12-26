//! A request to Windows, which stands until it's closed.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

use windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows_sys::Win32::System::Power::{
    PowerCreateRequest, PowerRequestDisplayRequired, PowerRequestSystemRequired, PowerSetRequest,
};
use windows_sys::Win32::System::SystemServices::{
    POWER_REQUEST_CONTEXT_SIMPLE_STRING, POWER_REQUEST_CONTEXT_VERSION,
};
use windows_sys::Win32::System::Threading::{REASON_CONTEXT, REASON_CONTEXT_0};

use crate::util::windows::{check, wide};

/// The screen stays on as long as this lives.
pub struct Kept(#[expect(dead_code, reason = "closing it ends the request")] OwnedHandle);

impl Kept {
    pub fn start() -> io::Result<Self> {
        let mut reason = wide("Playing a video");
        let context = REASON_CONTEXT {
            Version: POWER_REQUEST_CONTEXT_VERSION,
            Flags: POWER_REQUEST_CONTEXT_SIMPLE_STRING,
            Reason: REASON_CONTEXT_0 {
                SimpleReasonString: reason.as_mut_ptr(),
            },
        };
        // SAFETY: Windows copies the reason; the handle is checked, and owned
        // from then on.
        unsafe {
            let request = PowerCreateRequest(&raw const context);
            if request.is_null() || request == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            let request = OwnedHandle::from_raw_handle(request);
            for kind in [PowerRequestDisplayRequired, PowerRequestSystemRequired] {
                check(PowerSetRequest(request.as_raw_handle(), kind))?;
            }
            Ok(Self(request))
        }
    }
}
