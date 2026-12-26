//! What calls into Windows have in common.

use std::ffi::OsStr;
use std::os::windows::ffi::OsStrExt;
use std::{io, ptr};

use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, REG_SZ, RRF_RT_ANY, RegDeleteKeyValueW, RegGetValueW, RegSetKeyValueW,
};

/// Text as Windows takes it: in UTF-16, with a zero at its end.
pub fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// The error of a call that says whether it went well.
pub fn check(is_done: i32) -> io::Result<()> {
    if is_done == 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// What the registry has under a key and a name, as its bytes. Text in it that
/// stands for a folder is replaced by that.
pub fn registry_value(root: HKEY, key: &str, name: &str) -> Option<Vec<u8>> {
    let mut value = vec![0; 64 << 10];
    let mut size = value.len() as u32;
    // SAFETY: strings that end in a zero, and room for as much as said.
    let answer = unsafe {
        RegGetValueW(
            root,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            RRF_RT_ANY,
            ptr::null_mut(),
            value.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    value.truncate(size as usize);
    (answer == ERROR_SUCCESS).then_some(value)
}

/// The same where it's text.
pub fn registry_text(root: HKEY, key: &str, name: &str) -> Option<String> {
    let value = registry_value(root, key, name)?;
    let (pairs, _) = value.as_chunks();
    let words = pairs.iter().map(|pair| u16::from_le_bytes(*pair));
    let words: Vec<u16> = words.take_while(|word| *word != 0).collect();
    Some(String::from_utf16_lossy(&words))
}

/// Sets it, for this user.
pub fn set_registry_text(key: &str, name: &str, text: impl AsRef<OsStr>) -> io::Result<()> {
    let text = wide(text);
    // SAFETY: strings that end in a zero, and as many bytes as there are.
    code(unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            REG_SZ,
            text.as_ptr().cast(),
            size_of_val(text.as_slice()) as u32,
        )
    })
}

pub fn remove_from_registry(key: &str, name: &str) -> io::Result<()> {
    // SAFETY: strings that end in a zero.
    match unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, wide(key).as_ptr(), wide(name).as_ptr()) }
    {
        ERROR_FILE_NOT_FOUND => Ok(()),
        answer => code(answer),
    }
}

/// The error of a call that gives its number.
fn code(answer: u32) -> io::Result<()> {
    match answer {
        ERROR_SUCCESS => Ok(()),
        error => Err(io::Error::from_raw_os_error(error.cast_signed())),
    }
}
