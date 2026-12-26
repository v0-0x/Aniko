//! Through IOKit, as `caffeinate` does it.

use std::io;

use objc2_foundation::{NSString, ns_string};

/// `kIOPMAssertionLevelOn`.
const ON: u32 = 255;

#[link(name = "IOKit", kind = "framework")]
unsafe extern "C" {
    /// `NSString` and the `CFString` it's declared with are the same.
    fn IOPMAssertionCreateWithName(
        kind: &NSString,
        level: u32,
        why: &NSString,
        number: &mut u32,
    ) -> i32;
    fn IOPMAssertionRelease(number: u32) -> i32;
}

/// The screen stays on as long as this lives.
pub struct Kept(u32);

impl Kept {
    pub fn start() -> io::Result<Self> {
        let mut number = 0;
        // SAFETY: all it's given lives longer than the call.
        let result = unsafe {
            IOPMAssertionCreateWithName(
                ns_string!("PreventUserIdleDisplaySleep"),
                ON,
                ns_string!("Sabiko plays a video"),
                &mut number,
            )
        };
        if result == 0 {
            Ok(Self(number))
        } else {
            Err(io::Error::other(format!("macOS said {result:#x}")))
        }
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        // SAFETY: the number is one macOS gave, and only given back here.
        unsafe { IOPMAssertionRelease(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_screen_on() {
        let kept = Kept::start().unwrap();
        assert_ne!(kept.0, 0);
    }
}
