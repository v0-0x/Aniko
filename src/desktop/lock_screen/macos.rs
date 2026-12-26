//! The lock screen on macOS, which says so when it's asked.

use std::io::Result;
use std::ptr::NonNull;
use std::thread;
use std::time::Duration;

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2_foundation::{NSDictionary, NSString, ns_string};

const PAUSE: Duration = Duration::from_secs(30);

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    /// What macOS knows of the user's session, for the caller to release.
    /// `CFDictionary` and `NSDictionary` are the same.
    fn CGSessionCopyCurrentDictionary() -> Option<NonNull<NSDictionary<NSString, AnyObject>>>;
}

/// Tells whenever it's locked or unlocked, for as long as that's wanted.
pub fn listen(tell: impl Fn(bool) -> bool) -> Result<()> {
    let mut was_locked = false;
    loop {
        thread::sleep(PAUSE);
        let is_locked = autoreleasepool(|_| is_locked());
        if is_locked != was_locked && !tell(is_locked) {
            return Ok(());
        }
        was_locked = is_locked;
    }
}

fn is_locked() -> bool {
    // SAFETY: a dictionary with names as its keys, which is ours to release.
    let session = unsafe {
        CGSessionCopyCurrentDictionary().and_then(|session| Retained::from_raw(session.as_ptr()))
    };
    // It's only in there while it's locked.
    session.is_some_and(|session| {
        session
            .objectForKey(ns_string!("CGSSessionScreenIsLocked"))
            .is_some()
    })
}
