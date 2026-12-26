//! Calling the Sabiko that runs through a pipe of its own.

use std::ffi::{OsStr, OsString};
use std::fs::{self, File, OpenOptions};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read, Result, Write};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{ERROR_PIPE_CONNECTED, INVALID_HANDLE_VALUE};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_FIRST_PIPE_INSTANCE, PIPE_ACCESS_INBOUND};
use windows_sys::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_REJECT_REMOTE_CLIENTS,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{ASFW_ANY, AllowSetForegroundWindow};

use crate::util::windows::{check, wide};

/// Paths aren't longer than this, in bytes.
const LONGEST: u32 = 64 << 10;

pub struct Calls(File);

impl Calls {
    pub fn listen(dir: &Path) -> Result<Self> {
        let name = wide(name(dir)?);
        // SAFETY: a name that ends in a zero; the handle is checked, then
        // owned. Without more, only this user can write to it.
        unsafe {
            let pipe = CreateNamedPipeW(
                name.as_ptr(),
                PIPE_ACCESS_INBOUND | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_REJECT_REMOTE_CLIENTS,
                1,
                0,
                LONGEST,
                0,
                ptr::null(),
            );
            if pipe == INVALID_HANDLE_VALUE {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(OwnedHandle::from_raw_handle(pipe).into()))
        }
    }

    /// Waits for a call, and returns what it says.
    pub fn next(&self) -> Result<OsString> {
        let pipe = self.0.as_raw_handle();
        // SAFETY: the handle is open, here and below.
        let connected = check(unsafe { ConnectNamedPipe(pipe, ptr::null_mut()) });
        // It may have called before it was waited for.
        let is_early = |e: &io::Error| e.raw_os_error() == Some(ERROR_PIPE_CONNECTED.cast_signed());
        let mut said = Vec::new();
        let read = match connected {
            Err(e) if !is_early(&e) => Err(e),
            _ => (&self.0).take(LONGEST.into()).read_to_end(&mut said),
        };
        unsafe { DisconnectNamedPipe(pipe) };
        read?;
        let (pairs, _) = said.as_chunks();
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        Ok(OsString::from_wide(&units))
    }
}

/// Says something to the Sabiko that runs.
pub fn call(dir: &Path, text: &OsStr) -> Result<()> {
    // It may not come to the front by itself, but this one was just started
    // by the user and can let it.
    // SAFETY: only says so.
    unsafe { AllowSetForegroundWindow(ASFW_ANY) };
    let bytes: Vec<u8> = text.encode_wide().flat_map(u16::to_le_bytes).collect();
    let mut pipe = OpenOptions::new().write(true).open(name(dir)?)?;
    pipe.write_all(&bytes)
}

/// The pipe of the Sabiko with this data folder.
fn name(dir: &Path) -> Result<String> {
    let mut hasher = DefaultHasher::new();
    fs::canonicalize(dir)?.hash(&mut hasher);
    Ok(format!(r"\\.\pipe\sabiko-{:016x}", hasher.finish()))
}
