//! Installing programs that are missing, for Sabiko alone: into its own
//! folder, without a password. On Linux its packages do that instead, and
//! Android has none.

#[cfg(any(windows, target_os = "macos"))]
mod download;
#[cfg_attr(any(target_os = "linux", target_os = "android"), path = "linux.rs")]
#[cfg_attr(target_os = "macos", path = "macos.rs")]
#[cfg_attr(windows, path = "windows.rs")]
mod system;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;

use serde::Serialize;
pub use system::can_install;

use crate::backend::{Backend, NoticeKind};
use crate::util::{Result, http};

/// How far installing a program is.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub message: String,
    /// 0 to 1, if it's known.
    pub done: Option<f32>,
    pub has_failed: bool,
}

#[derive(Default)]
struct State {
    /// Those to install, and those that couldn't be.
    programs: Vec<(&'static str, Progress)>,
    is_working: bool,
}

/// Installs programs, one after the other.
#[derive(Default)]
pub struct Installer(Mutex<State>);

impl Installer {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn progress(&self, program: &str) -> Option<Progress> {
        let state = self.lock();
        let of = state.programs.iter().find(|(name, _)| *name == program);
        of.map(|(_, progress)| progress.clone())
    }

    pub fn is_working(&self) -> bool {
        self.lock().is_working
    }

    /// Adds those that aren't on their way. Says whether work has to begin.
    fn add(&self, programs: impl IntoIterator<Item = &'static str>) -> bool {
        let mut state = self.lock();
        for program in programs {
            let mut on_the_way = state.programs.iter().filter(|(_, p)| !p.has_failed);
            if on_the_way.any(|(name, _)| *name == program) {
                continue;
            }
            state.programs.retain(|(name, _)| *name != program);
            let waits = Progress {
                message: "Waiting…".into(),
                ..Progress::default()
            };
            state.programs.push((program, waits));
        }
        !std::mem::replace(&mut state.is_working, true)
    }

    /// The next one to install. Without one, work ends.
    fn next(&self) -> Option<&'static str> {
        let mut state = self.lock();
        let next = state.programs.iter().find(|(_, p)| !p.has_failed);
        let next = next.map(|(name, _)| *name);
        state.is_working = next.is_some();
        next
    }

    fn set(&self, program: &str, progress: Progress) {
        let mut state = self.lock();
        let of = state.programs.iter_mut().find(|(name, _)| *name == program);
        if let Some((_, old)) = of {
            *old = progress;
        }
    }

    fn end(&self, program: &'static str, result: &Result<()>) {
        let Err(e) = result else {
            return self.lock().programs.retain(|(name, _)| *name != program);
        };
        let failed = Progress {
            message: e.to_string(),
            has_failed: true,
            done: None,
        };
        self.set(program, failed);
    }
}

/// Installs programs by their names, on a thread of its own.
pub fn install(backend: &Arc<Backend>, programs: impl IntoIterator<Item = &'static str>) {
    if !backend.installer.add(programs) {
        return;
    }
    let backend = Arc::clone(backend);
    thread::spawn(move || {
        while let Some(program) = backend.installer.next() {
            let result = http::check_online().and_then(|()| system::install(&backend, program));
            backend.installer.end(program, &result);
            match result {
                Ok(()) => backend.notify(NoticeKind::Success, format!("{program} is installed")),
                Err(e) => crate::log!("installing {program}: {e}"),
            }
            backend.redraw();
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util::Error;

    #[test]
    fn goes_through_them_one_by_one() {
        let installer = Installer::default();
        assert!(installer.add(["a", "b"]));
        assert!(!installer.add(["a", "c"]), "it's on its way");
        assert_eq!(installer.next(), Some("a"));
        installer.end("a", &Err(Error::new("no room")));
        assert_eq!(installer.next(), Some("b"));
        installer.end("b", &Ok(()));
        assert_eq!(installer.next(), Some("c"));
        installer.end("c", &Ok(()));
        assert_eq!(installer.next(), None);

        assert!(!installer.is_working());
        assert_eq!(installer.progress("b"), None);
        let failed = installer.progress("a").unwrap();
        assert_eq!(
            (failed.message.as_str(), failed.has_failed),
            ("no room", true)
        );
        assert!(installer.add(["a"]), "it can be tried again");
        assert!(!installer.progress("a").unwrap().has_failed);
    }
}
