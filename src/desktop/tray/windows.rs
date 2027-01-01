//! The icon has a thread of its own here, which handles its messages also
//! while there's no window.

use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::{mem, ptr};

use windows_sys::Win32::System::Threading::GetCurrentThreadId;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, PostThreadMessageW, TranslateMessage, WM_QUIT,
};

use super::native::{self, Ask};
use crate::backend::Backend;

/// The icon, there as long as this lives.
pub struct Tray {
    thread: Option<JoinHandle<()>>,
    /// What Windows calls that thread.
    number: u32,
}

impl Tray {
    pub fn show(backend: &Backend) -> Option<Self> {
        let ask: Ask = Arc::new(backend.asker());
        let (sender, started) = mpsc::channel();
        let thread = thread::spawn(move || {
            let _icon = match native::show(&ask) {
                Ok(icon) => icon,
                Err(e) => return crate::log!("the tray icon can't be shown: {e}"),
            };
            // SAFETY: only asks for a number.
            let number = unsafe { GetCurrentThreadId() };
            if sender.send(number).is_ok() {
                handle_messages();
            }
        });
        Some(Self {
            number: started.recv().ok()?,
            thread: Some(thread),
        })
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: the thread is still there, as it only ends with this.
        unsafe { PostThreadMessageW(self.number, WM_QUIT, 0, 0) };
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Until it's told to quit.
fn handle_messages() {
    // SAFETY: a message is only read once Windows has filled it in.
    unsafe {
        let mut message = mem::zeroed();
        while GetMessageW(&raw mut message, ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&raw const message);
            DispatchMessageW(&raw const message);
        }
    }
}
