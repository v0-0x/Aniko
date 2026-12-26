//! Named pipes, used like sockets.

use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Read, Result, Write};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;
use std::{mem, ptr};

use windows_sys::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_PIPE_NOT_CONNECTED, HANDLE, WAIT_OBJECT_0,
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OVERLAPPED, ReadFile, WriteFile};
use windows_sys::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows_sys::Win32::System::Threading::{CreateEventW, INFINITE, WaitForSingleObject};

use crate::util::windows::check;

/// Where a program that Sabiko starts can listen, with a folder only it uses.
pub fn address(dir: &Path) -> PathBuf {
    let name = dir.file_name().unwrap_or_default();
    Path::new(r"\\.\pipe").join(name)
}

/// One end of a pipe. Its copies can be read and written at the same time,
/// which a pipe that's opened like any file can't.
pub struct Socket {
    pipe: Arc<File>,
    patience: Option<Duration>,
}

/// Connects to a program that listens. Reading and writing fail after waiting
/// for longer than `patience`.
pub fn connect(address: &Path, patience: Option<Duration>) -> Result<Socket> {
    let mut options = OpenOptions::new();
    options.read(true).write(true);
    let pipe = options.custom_flags(FILE_FLAG_OVERLAPPED).open(address)?;
    Ok(Socket {
        pipe: Arc::new(pipe),
        patience,
    })
}

impl Socket {
    pub fn try_clone(&self) -> Result<Self> {
        Ok(Self {
            pipe: Arc::clone(&self.pipe),
            patience: self.patience,
        })
    }

    /// Starts something, and waits for how many bytes it was done with.
    fn wait_for(&self, start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> i32) -> Result<usize> {
        let pipe = self.pipe.as_raw_handle();
        let limit = self.patience.map_or(INFINITE, |p| p.as_millis() as u32);
        // SAFETY: the handles are open, and `work` stays where it is until
        // Windows is done with it: that's waited for, also after canceling.
        unsafe {
            let event = CreateEventW(ptr::null(), 1, 0, ptr::null());
            if event.is_null() {
                return Err(io::Error::last_os_error());
            }
            let event = OwnedHandle::from_raw_handle(event);
            let mut work: OVERLAPPED = mem::zeroed();
            work.hEvent = event.as_raw_handle();
            if let Err(e) = check(start(pipe, &raw mut work))
                && e.raw_os_error() != Some(ERROR_IO_PENDING.cast_signed())
            {
                return Err(e);
            }
            let is_late = WaitForSingleObject(event.as_raw_handle(), limit) != WAIT_OBJECT_0;
            if is_late {
                CancelIoEx(pipe, &raw const work);
            }
            let mut count = 0;
            let done = check(GetOverlappedResult(
                pipe,
                &raw const work,
                &raw mut count,
                1,
            ));
            if is_late && done.is_err() {
                return Err(ErrorKind::TimedOut.into());
            }
            done.map(|()| count as usize)
        }
    }
}

impl Read for Socket {
    fn read(&mut self, buffer: &mut [u8]) -> Result<usize> {
        let (to, size) = (buffer.as_mut_ptr(), buffer.len() as u32);
        // SAFETY: there's room for that much, until it's done.
        let read =
            self.wait_for(|pipe, work| unsafe { ReadFile(pipe, to, size, ptr::null_mut(), work) });
        match read {
            // The other end is closed.
            Err(e) if is_closed(&e) => Ok(0),
            read => read,
        }
    }
}

impl Write for Socket {
    fn write(&mut self, bytes: &[u8]) -> Result<usize> {
        let (from, size) = (bytes.as_ptr(), bytes.len() as u32);
        // SAFETY: that much is there, until it's done.
        self.wait_for(|pipe, work| unsafe { WriteFile(pipe, from, size, ptr::null_mut(), work) })
    }

    fn flush(&mut self) -> Result<()> {
        Ok(())
    }
}

fn is_closed(e: &io::Error) -> bool {
    let closed = [ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED];
    closed
        .iter()
        .any(|code| e.raw_os_error() == Some(code.cast_signed()))
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader};
    use std::thread;

    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::{ConnectNamedPipe, CreateNamedPipeW};

    use super::*;
    use crate::util::windows::wide;

    fn listen(address: &Path) -> File {
        let name = wide(address);
        // SAFETY: a name that ends in a zero, and a handle that's then owned.
        unsafe {
            let pipe = CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_DUPLEX,
                0,
                1,
                512,
                512,
                0,
                ptr::null(),
            );
            File::from(OwnedHandle::from_raw_handle(pipe))
        }
    }

    #[test]
    fn writes_while_it_reads() {
        let address = PathBuf::from(format!(r"\\.\pipe\sabiko-test-{}", std::process::id()));
        let mut there = listen(&address);
        let mut here = connect(&address, None).unwrap();
        // SAFETY: the handle is open.
        unsafe { ConnectNamedPipe(there.as_raw_handle(), ptr::null_mut()) };
        let lines = BufReader::new(here.try_clone().unwrap()).lines();
        let reading = thread::spawn(move || lines.map_while(Result::ok).collect::<Vec<_>>());
        thread::sleep(Duration::from_millis(50));
        here.write_all(b"hello\n").unwrap();
        let mut said = [0; 6];
        there.read_exact(&mut said).unwrap();
        assert_eq!(&said, b"hello\n");
        there.write_all(b"one\ntwo\n").unwrap();
        there.sync_all().unwrap();
        drop(there);
        assert_eq!(reading.join().unwrap(), ["one", "two"]);
    }

    #[test]
    fn gives_up_waiting() {
        let address = PathBuf::from(format!(r"\\.\pipe\sabiko-late-{}", std::process::id()));
        let _there = listen(&address);
        let mut here = connect(&address, Some(Duration::from_millis(50))).unwrap();
        let error = here.read(&mut [0; 4]).unwrap_err();
        assert_eq!(error.kind(), ErrorKind::TimedOut);
    }
}
