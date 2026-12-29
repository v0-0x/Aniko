//! Drives on Linux and Android: the system has a list, and says when it
//! changes.

use std::collections::HashSet;
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Read, Seek};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStringExt;
use std::path::PathBuf;

pub struct Drives(File);

impl Drives {
    pub fn new() -> io::Result<Self> {
        File::open("/proc/self/mountinfo").map(Self)
    }

    pub fn list(&mut self) -> io::Result<HashSet<(PathBuf, String)>> {
        self.0.rewind()?;
        let mut list = Vec::new();
        self.0.read_to_end(&mut list)?;
        Ok(list.split(|b| *b == b'\n').filter_map(read).collect())
    }

    pub fn wait(&self) -> io::Result<()> {
        let mut list = libc::pollfd {
            fd: self.0.as_raw_fd(),
            events: libc::POLLPRI,
            revents: 0,
        };
        // SAFETY: one open file, as said.
        while unsafe { libc::poll(&raw mut list, 1, -1) } < 0 {
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
        Ok(())
    }
}

/// Reads a line: "36 35 98:0 / /mnt/drive rw,noatime - ext4 /dev/sdb1 rw".
/// Its first number is never that of another drive at the same place.
fn read(line: &[u8]) -> Option<(PathBuf, String)> {
    let mut parts = line.split(|b| *b == b' ');
    let id = String::from_utf8_lossy(parts.next()?).into_owned();
    let place = unescaped(parts.nth(3)?);
    Some((OsString::from_vec(place).into(), id))
}

/// Spaces and the like are written as "\040".
fn unescaped(text: &[u8]) -> Vec<u8> {
    let mut plain = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((first, after)) = rest.split_first() {
        let code = after.get(..3).filter(|_| *first == b'\\');
        let code = code.and_then(|code| u8::from_str_radix(str::from_utf8(code).ok()?, 8).ok());
        plain.push(code.unwrap_or(*first));
        rest = if code.is_some() { &after[3..] } else { after };
    }
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_systems_list() {
        let line = br"36 35 98:0 /a /media/me/My\040drive rw,noatime master:1 - ext4 /dev/sdb1 rw";
        let drive = (PathBuf::from("/media/me/My drive"), "36".to_owned());
        assert_eq!(read(line), Some(drive));
        assert_eq!(read(b""), None);
    }
}
