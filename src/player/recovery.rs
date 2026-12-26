//! What to do about a video that stops before its end.

use std::time::Duration;

use super::request::Request;
use crate::history::Source;

/// How often a stream whose connection was lost is opened again.
const MOST_RETRIES: u32 = 6;
/// How often one that ends too early is, without another source.
const MOST_REOPENED: u32 = 3;
/// The longest wait before trying again, in seconds.
const LONGEST_WAIT: u64 = 16;
/// Once it played on for this long, in seconds, it's as if nothing happened.
const GOES_WELL_AFTER: f64 = 10.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cause {
    /// It couldn't be opened.
    NeverStarted,
    Broke,
    /// The stream is over long before the video is.
    EndedEarly,
}

/// A video that stopped before its end.
#[derive(Debug, Clone, PartialEq)]
pub struct Stop {
    pub reason: String,
    /// Where it was, in seconds.
    pub at: f64,
    pub cause: Cause,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Remedy {
    /// Open the same again after a while.
    Again(Duration),
    OtherSource,
    /// Only the user can do something about it.
    GiveUp,
}

/// Keeps count of what was tried.
#[derive(Debug, Default)]
pub struct Recovery {
    at: f64,
    lost: u32,
    early: u32,
}

impl Recovery {
    pub fn remedy(&mut self, stop: &Stop, request: &Request) -> Remedy {
        let is_here = request.source == Source::Local && !request.is_shared();
        if is_here || request.torrent.is_some() {
            return Remedy::GiveUp;
        }
        self.remedy_for_stream(stop, request.next_source().is_some())
    }

    fn remedy_for_stream(&mut self, stop: &Stop, has_other_source: bool) -> Remedy {
        if stop.at > self.at + GOES_WELL_AFTER {
            *self = Self {
                at: stop.at,
                ..Self::default()
            };
        }
        // Another source is the better bet once that didn't help.
        let most_reopened = if has_other_source { 1 } else { MOST_REOPENED };
        match stop.cause {
            Cause::EndedEarly if self.early < most_reopened => {
                self.early += 1;
                Remedy::Again(Duration::ZERO)
            }
            // Opening it again after it broke may fail for the same reason.
            Cause::Broke | Cause::NeverStarted
                if (stop.cause == Cause::Broke || self.lost > 0) && self.lost < MOST_RETRIES =>
            {
                let wait = (1 << self.lost).min(LONGEST_WAIT);
                self.lost += 1;
                Remedy::Again(Duration::from_secs(wait))
            }
            _ if has_other_source => {
                *self = Self::default();
                Remedy::OtherSource
            }
            _ => Remedy::GiveUp,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stop(cause: Cause, at: f64) -> Stop {
        Stop {
            reason: String::new(),
            at,
            cause,
        }
    }

    #[test]
    fn waits_longer_each_time() {
        let mut recovery = Recovery::default();
        let mut waits = Vec::new();
        let mut last = recovery.remedy_for_stream(&stop(Cause::Broke, 100.0), true);
        while let Remedy::Again(wait) = last {
            waits.push(wait.as_secs());
            last = recovery.remedy_for_stream(&stop(Cause::NeverStarted, 100.0), true);
        }
        assert_eq!(waits, [1, 2, 4, 8, 16, 16]);
        assert_eq!(last, Remedy::OtherSource);
    }

    #[test]
    fn forgets_trouble_once_it_went_on() {
        let mut recovery = Recovery::default();
        for at in [100.0, 101.0, 102.0] {
            let remedy = recovery.remedy_for_stream(&stop(Cause::EndedEarly, at), false);
            assert_eq!(remedy, Remedy::Again(Duration::ZERO));
        }
        let mut again = |at| recovery.remedy_for_stream(&stop(Cause::EndedEarly, at), false);
        assert_eq!(again(102.0), Remedy::GiveUp);
        assert_eq!(again(300.0), Remedy::Again(Duration::ZERO));
        let early = stop(Cause::EndedEarly, 301.0);
        assert_eq!(
            recovery.remedy_for_stream(&early, true),
            Remedy::OtherSource
        );
    }

    #[test]
    fn what_never_started_isnt_tried_again() {
        let mut recovery = Recovery::default();
        let stop = stop(Cause::NeverStarted, 0.0);
        assert_eq!(recovery.remedy_for_stream(&stop, true), Remedy::OtherSource);
        assert_eq!(recovery.remedy_for_stream(&stop, false), Remedy::GiveUp);
    }
}
