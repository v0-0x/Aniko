//! Decides what playing an episode means for the list and the history.

use std::time::{Duration, Instant};

/// Playing this far, in seconds, is watching it rather than having a look.
const WATCHING_FROM: f64 = 10.0;

const SAVE_EVERY: Duration = Duration::from_secs(5);

/// What there is to do now.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Due {
    pub save_position: bool,
    /// The episode got going. Once.
    pub started: bool,
    /// Enough of it was watched. Once.
    pub finished: bool,
}

/// Follows one episode.
#[derive(Debug, Default)]
pub struct Tracker {
    saved: Option<Instant>,
    started: bool,
    finished: bool,
}

impl Tracker {
    /// `threshold` is how much of the episode, 0 to 1, counts as all of it.
    pub fn at(&mut self, now: Instant, position: f64, duration: f64, threshold: f64) -> Due {
        // The position means nothing before the file is loaded, and it's
        // that which tells the duration.
        if duration <= 0.0 {
            return Due::default();
        }
        let first_time = |done: &mut bool, reached: bool| reached && !std::mem::replace(done, true);
        let save_position = self
            .saved
            .is_none_or(|at| now.duration_since(at) >= SAVE_EVERY);
        if save_position {
            self.saved = Some(now);
        }
        let watched_enough = position / duration >= threshold;
        Due {
            save_position,
            started: first_time(
                &mut self.started,
                position >= WATCHING_FROM || watched_enough,
            ),
            finished: watched_enough && first_time(&mut self.finished, true),
        }
    }

    /// It played to its end. Says whether that finished it only now.
    pub fn ended(&mut self) -> bool {
        !std::mem::replace(&mut self.finished, true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_each_thing_once() {
        let start = Instant::now();
        let mut tracker = Tracker::default();
        let mut at = |seconds: u64, position, duration| {
            tracker.at(
                start + Duration::from_secs(seconds),
                position,
                duration,
                0.85,
            )
        };
        assert_eq!(at(0, 900.0, 0.0), Due::default());
        let due = at(0, 1.0, 1000.0);
        assert!(due.save_position && !due.started && !due.finished);
        assert!(at(1, 10.0, 1000.0).started);
        let due = at(6, 11.0, 1000.0);
        assert!(due.save_position && !due.started);
        assert!(!at(7, 849.0, 1000.0).finished);
        assert!(at(8, 850.0, 1000.0).finished);
        assert!(!at(9, 851.0, 1000.0).finished);
        assert!(!tracker.ended());
        assert!(Tracker::default().ended());
    }
}
