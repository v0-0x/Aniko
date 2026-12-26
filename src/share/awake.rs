//! Keeps this computer from sleeping while other devices play from it: not
//! its screen, which may go off.

use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant};

use super::lock;
use crate::backend::Backend;

/// How long it stays awake after the last one: the next episode comes soon.
const LINGER: Duration = Duration::from_secs(15 * 60);
/// How often it's looked at whether it may sleep again.
const LOOK_EVERY: Duration = Duration::from_secs(20);

#[derive(Default)]
pub struct Awake(Mutex<State>);

#[derive(Default)]
struct State {
    /// How many files are being sent.
    sending: usize,
    last: Option<Instant>,
    kept: Option<inhibitor::Kept>,
}

/// A file that's being sent.
pub struct Sending(Weak<Backend>);

impl Awake {
    /// Keeps the computer awake for as long as this is held, and a while
    /// after.
    pub fn hold(b: &Arc<Backend>) -> Sending {
        let mut state = lock(&b.sharing.awake.0);
        state.sending += 1;
        state.last = Some(Instant::now());
        if state.kept.is_none() && b.settings().sharing.keep_awake {
            match inhibitor::Kept::start() {
                Ok(kept) => {
                    state.kept = Some(kept);
                    let b = Arc::downgrade(b);
                    thread::spawn(move || {
                        loop {
                            thread::sleep(LOOK_EVERY);
                            if b.upgrade().is_none_or(|b| b.sharing.awake.may_sleep(&b)) {
                                return;
                            }
                        }
                    });
                }
                Err(e) => crate::log!("staying awake: {e}"),
            }
        }
        Sending(Arc::downgrade(b))
    }

    /// Lets it sleep again once nobody plays anything any more, or the user
    /// doesn't want it to be kept awake; says whether that's now.
    fn may_sleep(&self, b: &Backend) -> bool {
        let mut state = lock(&self.0);
        let is_recent = state.last.is_some_and(|at| at.elapsed() < LINGER);
        let is_used = state.sending > 0 || is_recent;
        if !is_used || !b.settings().sharing.keep_awake {
            state.kept = None;
        }
        state.kept.is_none()
    }

    /// The same whatever is played: Sabiko ends.
    pub fn stop(&self) {
        lock(&self.0).kept = None;
    }

    /// Whether another device keeps it awake now.
    pub fn is_kept(&self) -> bool {
        lock(&self.0).kept.is_some()
    }
}

impl Drop for Sending {
    fn drop(&mut self) {
        if let Some(b) = self.0.upgrade() {
            let mut state = lock(&b.sharing.awake.0);
            state.sending -= 1;
            state.last = Some(Instant::now());
        }
    }
}

/// A program that keeps the computer awake for as long as it runs.
#[cfg(not(windows))]
mod inhibitor {
    use std::process::{Child, Command, Stdio};

    pub struct Kept(Child);

    impl Kept {
        pub fn start() -> std::io::Result<Self> {
            let mut command = if cfg!(target_os = "macos") {
                let mut command = Command::new("caffeinate");
                command.args(["-i", "cat"]);
                command
            } else {
                let mut command = Command::new("systemd-inhibit");
                command.args([
                    "--what=sleep",
                    "--who=Sabiko",
                    "--why=Another device plays from this computer",
                    "--mode=block",
                    "cat",
                ]);
                command
            };
            // `cat` ends when Sabiko does, however that ends.
            command.stdin(Stdio::piped()).stdout(Stdio::null());
            Ok(Self(command.stderr(Stdio::null()).spawn()?))
        }
    }

    impl Drop for Kept {
        fn drop(&mut self) {
            // Its end is the end of `cat`'s input.
            drop(self.0.stdin.take());
            if let Err(e) = self.0.wait() {
                crate::log!("staying awake: {e}");
            }
        }
    }
}

#[cfg(windows)]
mod inhibitor {
    use std::sync::mpsc::{self, Sender};

    const CONTINUOUS: u32 = 0x8000_0000;
    const SYSTEM_REQUIRED: u32 = 1;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SetThreadExecutionState(state: u32) -> u32;
    }

    /// Windows stays awake for as long as the thread that asked is there.
    pub struct Kept(#[expect(dead_code, reason = "the thread ends with it")] Sender<()>);

    impl Kept {
        pub fn start() -> std::io::Result<Self> {
            let (sender, is_over) = mpsc::channel::<()>();
            std::thread::Builder::new().spawn(move || {
                // Has no other effect than that.
                unsafe { SetThreadExecutionState(CONTINUOUS | SYSTEM_REQUIRED) };
                // Ends when the sender goes.
                let _ = is_over.recv();
                unsafe { SetThreadExecutionState(CONTINUOUS) };
            })?;
            Ok(Self(sender))
        }
    }
}
