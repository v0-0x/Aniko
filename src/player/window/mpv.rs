//! A safe handle on one mpv instance.
//!
//! Everything it's asked is asked asynchronously: mpv can be busy with a slow
//! network, and the caller is the thread that draws the window.

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::ptr;

use image::RgbaImage;

use super::ffi::{self, Lib};
use super::{picture, source};
use crate::util::{Error, Result};

/// A property's value, in the form it was observed in.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Number(f64),
    Flag(bool),
    Text(String),
    /// It has none now: nothing is playing, say.
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Number,
    Flag,
    /// Structured properties (`track-list`) come as JSON.
    Text,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    FileLoaded,
    /// It played to its end.
    Finished,
    /// It couldn't be played, for this reason.
    Failed(String),
    Property(&'static str, Value),
    /// What [`Mpv::ask_for_picture`] asked for, if there is one.
    Picture(Option<RgbaImage>),
    /// What [`Mpv::ask`] asked for was done, or can't be.
    Done(u64),
}

/// Told, from any thread, when something is new.
pub type Notify = Box<dyn Fn() + Send + Sync>;

/// The number the answers to commands come with that nobody waits for, and the
/// one of `screenshot-raw`.
const NOTHING: u64 = 0;
const PICTURE: u64 = 1;
/// The first one for [`Mpv::ask`].
pub const FIRST_ASKED: u64 = 2;

pub struct Mpv {
    pub(super) lib: &'static Lib,
    pub(super) handle: *mut ffi::Handle,
    /// The properties observed, by the number mpv tells them by.
    observed: Vec<&'static str>,
    /// What the last error message said; `end-file` only has a code.
    last_error: String,
    /// Boxed twice: mpv holds a thin pointer to it.
    _wakeup: Box<Notify>,
    #[expect(clippy::vec_box, reason = "mpv holds pointers to them, too")]
    protocols: Vec<Box<source::Open>>,
}

impl Mpv {
    pub fn new(options: &[(&str, &str)], wakeup: Notify) -> Result<Self> {
        let lib = ffi::lib().map_err(Error::new)?;
        // mpv refuses to start in a locale that writes decimals with a comma.
        #[cfg(unix)]
        // SAFETY: called on the main thread, before mpv starts any of its own.
        unsafe {
            libc::setlocale(libc::LC_NUMERIC, c"C".as_ptr());
        }
        // SAFETY: no requirements.
        let handle = unsafe { (lib.create)() };
        if handle.is_null() {
            return Err(Error::new("mpv couldn't be started."));
        }
        let wakeup = Box::new(wakeup);
        // From here on, dropping it destroys the handle.
        let mpv = Self {
            lib,
            handle,
            observed: Vec::new(),
            last_error: String::new(),
            _wakeup: wakeup,
            protocols: Vec::new(),
        };
        for (name, value) in options {
            let (c_name, c_value) = (c_string(name), c_string(value));
            // SAFETY: a live handle and two strings mpv copies.
            let code =
                unsafe { (lib.set_option_string)(handle, c_name.as_ptr(), c_value.as_ptr()) };
            // An option this version doesn't know isn't worth failing for.
            if code < 0 {
                crate::log!("mpv: {name}={value}: {}", mpv.error(code));
            }
        }
        // SAFETY: a live handle that isn't initialized yet.
        mpv.check(unsafe { (lib.initialize)(handle) })?;
        let context = ptr::from_ref::<Notify>(&mpv._wakeup).cast_mut().cast();
        // SAFETY: a live handle; `context` lives until after it's destroyed.
        unsafe {
            (lib.request_log_messages)(handle, c"error".as_ptr());
            (lib.set_wakeup_callback)(handle, Some(notify), context);
        }
        Ok(mpv)
    }

    fn error(&self, code: c_int) -> String {
        // SAFETY: mpv has a static string for every code.
        text(unsafe { (self.lib.error_string)(code) })
    }

    pub(super) fn check(&self, code: c_int) -> Result<()> {
        if code < 0 {
            Err(Error(format!("mpv: {}", self.error(code))))
        } else {
            Ok(())
        }
    }

    fn log_failure(&self, what: &str, code: c_int) {
        if code < 0 {
            crate::log!("mpv: {what}: {}", self.error(code));
        }
    }

    /// Has mpv read addresses that start with `name://` through `open`.
    pub fn add_protocol(&mut self, name: &str, open: source::Open) -> Result<()> {
        let open = Box::new(open);
        let context = ptr::from_ref::<source::Open>(&open).cast_mut().cast();
        self.protocols.push(open);
        let c_name = c_string(name);
        // SAFETY: a live handle and a string it copies; `context` lives until
        // after the handle is destroyed.
        self.check(unsafe {
            (self.lib.stream_cb_add_ro)(self.handle, c_name.as_ptr(), context, source::open)
        })
    }

    pub fn command(&self, args: &[&str]) {
        self.send(args, NOTHING);
    }

    /// Like [`Self::command`], and says when it's done: as an
    /// [`Event::Done`] with that number, from [`FIRST_ASKED`] on.
    pub fn ask(&self, args: &[&str], number: u64) {
        self.send(args, number);
    }

    /// Has the picture that's shown now, with its subtitles, come as an
    /// [`Event::Picture`].
    pub fn ask_for_picture(&self) {
        self.send(&["screenshot-raw", "subtitles"], PICTURE);
    }

    /// `number` is what the answer comes with.
    fn send(&self, args: &[&str], number: u64) {
        let args: Vec<CString> = args.iter().map(|a| c_string(a)).collect();
        let mut pointers: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        pointers.push(ptr::null());
        // SAFETY: a null-terminated array of strings, which mpv copies.
        let code = unsafe { (self.lib.command_async)(self.handle, number, pointers.as_ptr()) };
        self.log_failure("command", code);
    }

    pub fn set(&self, name: &str, value: &str) {
        let c_value = c_string(value);
        let mut pointer = c_value.as_ptr();
        self.set_raw(name, ffi::FORMAT_STRING, ptr::from_mut(&mut pointer).cast());
    }

    pub fn set_number(&self, name: &str, mut value: f64) {
        self.set_raw(name, ffi::FORMAT_DOUBLE, ptr::from_mut(&mut value).cast());
    }

    pub fn set_flag(&self, name: &str, value: bool) {
        let mut value = c_int::from(value);
        self.set_raw(name, ffi::FORMAT_FLAG, ptr::from_mut(&mut value).cast());
    }

    /// `data` points to a value of `format`, which mpv copies.
    fn set_raw(&self, name: &str, format: c_int, data: *mut c_void) {
        let c_name = c_string(name);
        // SAFETY: a live handle, a string, and data as the callers promise.
        let code =
            unsafe { (self.lib.set_property_async)(self.handle, 0, c_name.as_ptr(), format, data) };
        self.log_failure(name, code);
    }

    /// A number as it is now. Waits for mpv: only for when it's sure to
    /// answer at once.
    pub fn number(&self, name: &str) -> Option<f64> {
        let mut value = 0.0_f64;
        self.get(name, ffi::FORMAT_DOUBLE, ptr::from_mut(&mut value).cast())
            .then_some(value)
    }

    /// Like [`Self::number`], for text.
    pub fn text(&self, name: &str) -> Option<String> {
        let mut value: *mut c_char = ptr::null_mut();
        if !self.get(name, ffi::FORMAT_STRING, ptr::from_mut(&mut value).cast()) {
            return None;
        }
        let copy = text(value);
        // SAFETY: a string mpv made for this call.
        unsafe { (self.lib.free)(value.cast()) };
        Some(copy)
    }

    /// `data` points to where a value of `format` goes.
    fn get(&self, name: &str, format: c_int, data: *mut c_void) -> bool {
        let c_name = c_string(name);
        // SAFETY: a live handle, a string, and data as the callers promise.
        unsafe { (self.lib.get_property)(self.handle, c_name.as_ptr(), format, data) >= 0 }
    }

    /// Has every change of a property come as an [`Event::Property`].
    pub fn observe(&mut self, name: &'static str, format: Format) {
        let format = match format {
            Format::Number => ffi::FORMAT_DOUBLE,
            Format::Flag => ffi::FORMAT_FLAG,
            Format::Text => ffi::FORMAT_STRING,
        };
        let c_name = c_string(name);
        let number = self.observed.len() as u64;
        // SAFETY: a live handle and a string, which mpv copies.
        let code =
            unsafe { (self.lib.observe_property)(self.handle, number, c_name.as_ptr(), format) };
        self.observed.push(name);
        self.log_failure(name, code);
    }

    /// The next thing that happened, if anything did.
    pub fn next_event(&mut self) -> Option<Event> {
        loop {
            // SAFETY: a live handle, used by this thread only. What it returns
            // stays valid until the next call; it's all copied before that.
            let event = unsafe { &*(self.lib.wait_event)(self.handle, 0.0) };
            match event.event_id {
                ffi::EVENT_NONE => return None,
                ffi::EVENT_FILE_LOADED => return Some(Event::FileLoaded),
                ffi::EVENT_END_FILE => {
                    // SAFETY: what `data` is for this event.
                    let end = unsafe { &*event.data.cast::<ffi::EventEndFile>() };
                    match end.reason {
                        ffi::END_FILE_REASON_EOF => return Some(Event::Finished),
                        ffi::END_FILE_REASON_ERROR => {
                            let reason = std::mem::take(&mut self.last_error);
                            let code = self.error(end.error);
                            return Some(Event::Failed(if reason.is_empty() {
                                code
                            } else {
                                format!("{code} ({reason})")
                            }));
                        }
                        // Stopped, or replaced by another file.
                        _ => {}
                    }
                }
                ffi::EVENT_COMMAND_REPLY if event.reply_userdata == PICTURE => {
                    let picture = (event.error >= 0).then(|| {
                        // SAFETY: what `data` is for this event.
                        let answer = unsafe { &*event.data.cast::<ffi::EventCommand>() };
                        // SAFETY: mpv's, until the next event.
                        unsafe { picture::read(&answer.result) }
                    });
                    return Some(Event::Picture(picture.flatten()));
                }
                ffi::EVENT_COMMAND_REPLY if event.reply_userdata >= FIRST_ASKED => {
                    return Some(Event::Done(event.reply_userdata));
                }
                ffi::EVENT_LOG_MESSAGE => {
                    // SAFETY: what `data` is for this event.
                    let message = unsafe { &*event.data.cast::<ffi::EventLogMessage>() };
                    self.last_error = text(message.text).trim().to_owned();
                    crate::log!("mpv: {}: {}", text(message.prefix), self.last_error);
                }
                ffi::EVENT_PROPERTY_CHANGE => {
                    let name = usize::try_from(event.reply_userdata)
                        .ok()
                        .and_then(|i| self.observed.get(i));
                    if let Some(name) = name {
                        // SAFETY: what `data` is for this event.
                        let property = unsafe { &*event.data.cast::<ffi::EventProperty>() };
                        return Some(Event::Property(name, value_of(property)));
                    }
                }
                _ => {}
            }
        }
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // SAFETY: the last use of the handle; the callback's data, freed after
        // this, isn't used once it returns.
        unsafe { (self.lib.terminate_destroy)(self.handle) };
    }
}

fn value_of(property: &ffi::EventProperty) -> Value {
    if property.data.is_null() {
        return Value::None;
    }
    // SAFETY: `data` is a pointer to a value of `format`.
    unsafe {
        match property.format {
            ffi::FORMAT_DOUBLE => Value::Number(*property.data.cast::<f64>()),
            ffi::FORMAT_FLAG => Value::Flag(*property.data.cast::<c_int>() != 0),
            ffi::FORMAT_STRING => Value::Text(text(*property.data.cast::<*const c_char>())),
            _ => Value::None,
        }
    }
}

/// mpv's callbacks: `context` points to a [`Notify`].
pub(super) unsafe extern "C" fn notify(context: *mut c_void) {
    // SAFETY: that's what every caller of the setters passes.
    let notify = unsafe { &*context.cast::<Notify>() };
    notify();
}

pub(super) fn text(pointer: *const c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: mpv's strings are null-terminated.
    unsafe { CStr::from_ptr(pointer) }
        .to_string_lossy()
        .into_owned()
}

/// A string for C: what comes after a null character would be lost anyway.
fn c_string(text: &str) -> CString {
    let text = text.split('\0').next().unwrap_or("");
    CString::new(text).unwrap_or_default()
}
