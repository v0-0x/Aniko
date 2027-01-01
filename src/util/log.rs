//! What goes wrong without the user having to know at once: on the terminal,
//! and in Settings.

use std::collections::VecDeque;
use std::io::Write;
use std::sync::{Mutex, PoisonError};

/// How many lines are kept.
const KEEP: usize = 400;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// Like `eprintln!`, but kept to be looked at later too.
#[macro_export]
macro_rules! log {
    ($($text:tt)*) => { $crate::util::log::add(format!($($text)*)) };
}

pub fn add(text: String) {
    // The terminal may be closed by now; `eprintln!` would panic.
    let _ = writeln!(std::io::stderr(), "{text}");
    let mut lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    if lines.len() == KEEP {
        lines.pop_front();
    }
    let time = chrono::Local::now().format("%H:%M:%S");
    lines.push_back(format!("{time}  {text}"));
}

/// Everything kept, the oldest first.
pub fn lines() -> Vec<String> {
    let lines = LINES.lock().unwrap_or_else(PoisonError::into_inner);
    lines.iter().cloned().collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn keeps_the_newest() {
        for n in 0..=super::KEEP {
            crate::log!("line {n} of the test");
        }
        let lines = super::lines();
        assert_eq!(lines.len(), super::KEEP);
        assert!(!lines.iter().any(|l| l.ends_with(" line 0 of the test")));
    }
}
