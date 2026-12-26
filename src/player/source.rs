//! Videos that are neither files nor on the web: mpv reads them through here.

use std::ffi::{c_char, c_int, c_void};
use std::io;

use super::ffi;
use super::mpv::text;

pub trait Source: Send + Sync {
    fn read(&self, buffer: &mut [u8]) -> io::Result<usize>;
    fn seek(&self, to: u64) -> io::Result<u64>;
    fn size(&self) -> u64;
    /// Makes a read that's waiting end, from another thread.
    fn cancel(&self);
}

/// Opens an address of the protocol it's for.
pub type Open = Box<dyn Fn(&str) -> Option<Box<dyn Source>> + Send + Sync>;

/// `context` points to an [`Open`].
pub(super) unsafe extern "C" fn open(
    context: *mut c_void,
    address: *mut c_char,
    info: *mut ffi::StreamInfo,
) -> c_int {
    // SAFETY: that's what it was registered with, and it's still there.
    let open = unsafe { &*context.cast::<Open>() };
    let Some(source) = open(&text(address)) else {
        return ffi::ERROR_LOADING_FAILED;
    };
    // Boxed again for a thin pointer.
    let cookie: *mut Box<dyn Source> = Box::into_raw(Box::new(source));
    // SAFETY: mpv gives a place for this to be written to.
    unsafe {
        info.write(ffi::StreamInfo {
            cookie: cookie.cast(),
            read: Some(read),
            seek: Some(seek),
            size: Some(size),
            close: Some(close),
            cancel: Some(cancel),
        });
    }
    0
}

/// # Safety
///
/// `cookie` has to be one that [`open`] gave mpv and wasn't closed yet.
unsafe fn source<'a>(cookie: *mut c_void) -> &'a dyn Source {
    // SAFETY: as above.
    unsafe { &**cookie.cast::<Box<dyn Source>>() }
}

unsafe extern "C" fn read(cookie: *mut c_void, buffer: *mut c_char, size: u64) -> i64 {
    // SAFETY: mpv's buffer is that large, and the cookie is one of ours.
    let (source, buffer) = unsafe {
        // It has to be set to something before Rust may see it.
        buffer.write_bytes(0, size as usize);
        let buffer = std::slice::from_raw_parts_mut(buffer.cast::<u8>(), size as usize);
        (source(cookie), buffer)
    };
    source.read(buffer).map_or(-1, |n| n as i64)
}

unsafe extern "C" fn seek(cookie: *mut c_void, to: i64) -> i64 {
    // SAFETY: the cookie is one of ours.
    let source = unsafe { source(cookie) };
    let at = u64::try_from(to).ok().and_then(|to| source.seek(to).ok());
    at.map_or(i64::from(ffi::ERROR_GENERIC), |at| at as i64)
}

unsafe extern "C" fn size(cookie: *mut c_void) -> i64 {
    // SAFETY: the cookie is one of ours.
    unsafe { source(cookie) }.size() as i64
}

unsafe extern "C" fn cancel(cookie: *mut c_void) {
    // SAFETY: the cookie is one of ours.
    unsafe { source(cookie) }.cancel();
}

unsafe extern "C" fn close(cookie: *mut c_void) {
    // SAFETY: made by `open`, and mpv doesn't use it after this.
    drop(unsafe { Box::from_raw(cookie.cast::<Box<dyn Source>>()) });
}
