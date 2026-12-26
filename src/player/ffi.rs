//! The part of libmpv's C interface Sabiko uses, loaded when it starts: the
//! app runs, and can say what's missing, on a computer without mpv.
//!
//! Names and values are those of mpv's `client.h` and `render_gl.h`.

use std::ffi::{c_char, c_double, c_int, c_void};
use std::sync::OnceLock;

use libloading::Library;

#[repr(C)]
pub struct Handle {
    _private: [u8; 0],
}

#[repr(C)]
pub struct RenderContext {
    _private: [u8; 0],
}

pub const FORMAT_STRING: c_int = 1;
pub const FORMAT_FLAG: c_int = 3;
pub const FORMAT_INT64: c_int = 4;
pub const FORMAT_DOUBLE: c_int = 5;
pub const FORMAT_NODE_MAP: c_int = 8;
pub const FORMAT_BYTE_ARRAY: c_int = 9;

pub const EVENT_NONE: c_int = 0;
pub const EVENT_LOG_MESSAGE: c_int = 2;
pub const EVENT_COMMAND_REPLY: c_int = 5;
pub const EVENT_END_FILE: c_int = 7;
pub const EVENT_FILE_LOADED: c_int = 8;
pub const EVENT_PROPERTY_CHANGE: c_int = 22;

pub const ERROR_LOADING_FAILED: c_int = -13;
pub const ERROR_GENERIC: c_int = -20;

pub const END_FILE_REASON_EOF: c_int = 0;
pub const END_FILE_REASON_ERROR: c_int = 4;

#[repr(C)]
pub struct Event {
    pub event_id: c_int,
    pub error: c_int,
    pub reply_userdata: u64,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct EventProperty {
    pub name: *const c_char,
    pub format: c_int,
    pub data: *mut c_void,
}

#[repr(C)]
pub struct EventEndFile {
    pub reason: c_int,
    pub error: c_int,
}

#[repr(C)]
pub struct EventLogMessage {
    pub prefix: *const c_char,
    pub level: *const c_char,
    pub text: *const c_char,
}

/// A value of any kind; `format` says which one `data` has.
#[repr(C)]
pub struct Node {
    pub data: NodeData,
    pub format: c_int,
}

#[repr(C)]
pub union NodeData {
    pub number: i64,
    pub list: *mut NodeList,
    pub bytes: *mut ByteArray,
}

#[repr(C)]
pub struct NodeList {
    pub num: c_int,
    pub values: *mut Node,
    pub keys: *mut *const c_char,
}

#[repr(C)]
pub struct ByteArray {
    pub data: *mut c_void,
    pub size: usize,
}

/// What a command answered: `data` of its event.
#[repr(C)]
pub struct EventCommand {
    pub result: Node,
}

pub const RENDER_PARAM_INVALID: c_int = 0;
pub const RENDER_PARAM_API_TYPE: c_int = 1;
pub const RENDER_PARAM_OPENGL_INIT_PARAMS: c_int = 2;
pub const RENDER_PARAM_OPENGL_FBO: c_int = 3;
pub const RENDER_PARAM_X11_DISPLAY: c_int = 8;
pub const RENDER_PARAM_WL_DISPLAY: c_int = 9;
pub const RENDER_PARAM_BLOCK_FOR_TARGET_TIME: c_int = 12;

pub const RENDER_UPDATE_FRAME: u64 = 1;

#[repr(C)]
pub struct RenderParam {
    pub kind: c_int,
    pub data: *mut c_void,
}

pub type GetProcAddress = unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void;

#[repr(C)]
pub struct OpenGlInitParams {
    pub get_proc_address: GetProcAddress,
    pub get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
pub struct OpenGlFbo {
    pub fbo: c_int,
    pub w: c_int,
    pub h: c_int,
    pub internal_format: c_int,
}

/// Something other than a file or an address for mpv to read.
#[repr(C)]
pub struct StreamInfo {
    pub cookie: *mut c_void,
    pub read: Option<unsafe extern "C" fn(*mut c_void, *mut c_char, u64) -> i64>,
    pub seek: Option<unsafe extern "C" fn(*mut c_void, i64) -> i64>,
    pub size: Option<unsafe extern "C" fn(*mut c_void) -> i64>,
    pub close: Option<unsafe extern "C" fn(*mut c_void)>,
    pub cancel: Option<unsafe extern "C" fn(*mut c_void)>,
}

pub type OpenStream = unsafe extern "C" fn(*mut c_void, *mut c_char, *mut StreamInfo) -> c_int;

pub type Callback = unsafe extern "C" fn(*mut c_void);

/// Declares the functions once, for both the struct and loading it.
macro_rules! functions {
    ($($name:ident = $symbol:literal: fn($($arg:ty),*) $(-> $ret:ty)?;)+) => {
        pub struct Lib {
            $(pub $name: unsafe extern "C" fn($($arg),*) $(-> $ret)?,)+
            /// Must outlive the functions above.
            _library: Library,
        }

        impl Lib {
            fn from_library(library: Library) -> Result<Self, libloading::Error> {
                // SAFETY: the types are those `client.h`, `render.h` and
                // `render_gl.h` declare for these names.
                unsafe {
                    Ok(Self {
                        $($name: *library.get(concat!($symbol, "\0").as_bytes())?,)+
                        _library: library,
                    })
                }
            }
        }
    };
}

functions! {
    create = "mpv_create": fn() -> *mut Handle;
    initialize = "mpv_initialize": fn(*mut Handle) -> c_int;
    terminate_destroy = "mpv_terminate_destroy": fn(*mut Handle);
    error_string = "mpv_error_string": fn(c_int) -> *const c_char;
    request_log_messages = "mpv_request_log_messages": fn(*mut Handle, *const c_char) -> c_int;
    set_option_string = "mpv_set_option_string": fn(*mut Handle, *const c_char, *const c_char) -> c_int;
    set_property_async = "mpv_set_property_async": fn(*mut Handle, u64, *const c_char, c_int, *mut c_void) -> c_int;
    get_property = "mpv_get_property": fn(*mut Handle, *const c_char, c_int, *mut c_void) -> c_int;
    free = "mpv_free": fn(*mut c_void);
    observe_property = "mpv_observe_property": fn(*mut Handle, u64, *const c_char, c_int) -> c_int;
    command_async = "mpv_command_async": fn(*mut Handle, u64, *const *const c_char) -> c_int;
    wait_event = "mpv_wait_event": fn(*mut Handle, c_double) -> *mut Event;
    set_wakeup_callback = "mpv_set_wakeup_callback": fn(*mut Handle, Option<Callback>, *mut c_void);
    stream_cb_add_ro = "mpv_stream_cb_add_ro": fn(*mut Handle, *const c_char, *mut c_void, OpenStream) -> c_int;
    render_context_create = "mpv_render_context_create": fn(*mut *mut RenderContext, *mut Handle, *mut RenderParam) -> c_int;
    render_context_set_update_callback = "mpv_render_context_set_update_callback": fn(*mut RenderContext, Option<Callback>, *mut c_void);
    render_context_update = "mpv_render_context_update": fn(*mut RenderContext) -> u64;
    render_context_render = "mpv_render_context_render": fn(*mut RenderContext, *mut RenderParam) -> c_int;
    render_context_free = "mpv_render_context_free": fn(*mut RenderContext);
}

#[cfg(target_os = "windows")]
const LIBRARY_NAMES: &[&str] = &["libmpv-2.dll", "mpv-2.dll"];
#[cfg(target_os = "macos")]
const LIBRARY_NAMES: &[&str] = &[
    // The app's own.
    "@executable_path/../Frameworks/libmpv.2.dylib",
    "libmpv.2.dylib",
    "/opt/homebrew/lib/libmpv.2.dylib",
    "/usr/local/lib/libmpv.2.dylib",
];
#[cfg(not(any(target_os = "windows", target_os = "macos")))]
const LIBRARY_NAMES: &[&str] = &["libmpv.so.2", "libmpv.so"];

#[cfg(target_os = "linux")]
const MISSING: &str = "Install mpv (with its library, libmpv) to play videos";
/// There it comes with Sabiko.
#[cfg(not(target_os = "linux"))]
const MISSING: &str = "Install Sabiko again: the part that plays videos is missing";

/// libmpv, loaded the first time it's needed.
pub fn lib() -> Result<&'static Lib, &'static str> {
    static LIB: OnceLock<Result<Lib, String>> = OnceLock::new();
    LIB.get_or_init(|| {
        let mut error = String::new();
        for name in LIBRARY_NAMES {
            // SAFETY: libmpv's initializers have no requirements.
            match unsafe { Library::new(*name) }.and_then(Lib::from_library) {
                Ok(lib) => return Ok(lib),
                Err(e) => error = e.to_string(),
            }
        }
        Err(format!("{MISSING}: {error}"))
    })
    .as_ref()
    .map_err(String::as_str)
}
