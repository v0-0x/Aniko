//! Drives on macOS: the system has a list, and says when it changes.

use std::collections::HashSet;
use std::ffi::{CStr, OsStr};
use std::io;
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
use std::ptr;

/// The list is looked at as often as this in any case. It's in memory.
static AT_LEAST_EVERY: libc::timespec = libc::timespec {
    tv_sec: 30,
    tv_nsec: 0,
};

pub struct Drives(OwnedFd);

impl Drives {
    pub fn new() -> io::Result<Self> {
        // SAFETY: what it gives is a new file, unless it's below zero.
        let queue = unsafe {
            let queue = libc::kqueue();
            if queue < 0 {
                return Err(io::Error::last_os_error());
            }
            OwnedFd::from_raw_fd(queue)
        };
        let change = libc::kevent {
            ident: 0,
            filter: libc::EVFILT_FS,
            flags: libc::EV_ADD | libc::EV_CLEAR,
            fflags: 0,
            data: 0,
            udata: ptr::null_mut(),
        };
        let fd = queue.as_raw_fd();
        // SAFETY: an open queue, and one change as said.
        let added =
            unsafe { libc::kevent(fd, &raw const change, 1, ptr::null_mut(), 0, ptr::null()) };
        if added < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(queue))
    }

    pub fn list(&mut self) -> io::Result<HashSet<(PathBuf, String)>> {
        // SAFETY: without room it only counts them. It fills in at most as
        // many as there's room for, and says how many it did. Their paths end
        // in a zero.
        unsafe {
            let count = libc::getfsstat(ptr::null_mut(), 0, libc::MNT_NOWAIT);
            // One may come meanwhile.
            let mut drives: Vec<libc::statfs> = Vec::with_capacity(count.max(0) as usize + 8);
            let room = drives.capacity() * size_of::<libc::statfs>();
            let count = libc::getfsstat(drives.as_mut_ptr(), room as i32, libc::MNT_NOWAIT);
            if count < 0 {
                return Err(io::Error::last_os_error());
            }
            drives.set_len(count as usize);
            let place = |drive: &libc::statfs| {
                let place = CStr::from_ptr(drive.f_mntonname.as_ptr());
                let from = CStr::from_ptr(drive.f_mntfromname.as_ptr());
                let from = from.to_string_lossy().into_owned();
                (OsStr::from_bytes(place.to_bytes()).into(), from)
            };
            Ok(drives.iter().map(place).collect())
        }
    }

    pub fn wait(&self) -> io::Result<()> {
        let mut news = libc::kevent {
            ident: 0,
            filter: 0,
            flags: 0,
            fflags: 0,
            data: 0,
            udata: ptr::null_mut(),
        };
        let fd = self.0.as_raw_fd();
        // SAFETY: an open queue, room for one event, and a time that stays.
        let got = unsafe {
            let every = &raw const AT_LEAST_EVERY;
            libc::kevent(fd, ptr::null(), 0, &raw mut news, 1, every)
        };
        let e = io::Error::last_os_error();
        if got < 0 && e.kind() != io::ErrorKind::Interrupted {
            return Err(e);
        }
        Ok(())
    }
}
