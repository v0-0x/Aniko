//! What to do about a video that stops before its end.

use std::time::Duration;

use super::request::Request;
use crate::history::Source;

/// How often a stream whose connection was lost is opened again.
const MOST_RETRIES: u32 = 6;
/// How often one that ends too early is, without another source.
const MOST_REOPENED: u32 = 3;
/// For what ffmpeg reads from the web: a connection that's cut is made again
/// where it was.
pub const RECONNECT: &str =
    "reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,reconnect_delay_max=5";

/// What's over this long before its end, in seconds, may not be at its end.
const EARLY: f64 = 20.0;
/// A file that ends before this share of its length isn't all there.
const MOST_OF_IT: f64 = 0.9;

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

/// Where a video was once there was nothing more of it to play. Neither mpv
/// nor ffmpeg tells a stream that was cut off from one that's over.
pub struct End<'a> {
    pub request: &'a Request,
    pub position: f64,
    pub duration: f64,
    /// The file's kind, as mpv names it.
    pub format: &'a str,
}

impl End<'_> {
    pub fn is_early(&self) -> bool {
        if self.position >= self.duration - EARLY {
            return false;
        }
        let request = self.request;
        if request.source == Source::Online && request.torrent.is_none() {
            return true;
        }
        // One that's opened again there and still ends there wasn't cut off:
        // there's no more of it.
        let went_on = self.position > request.start + GOES_WELL_AFTER;
        if went_on && !request.is_here() {
            return true;
        }
        // These say how long they are; for others it's guessed.
        let says_length = self.format == "mkv" || self.format.starts_with("mov,");
        says_length && self.position < self.duration * MOST_OF_IT
    }

    /// What to tell the user of one that's early.
    pub fn reason(&self) -> &'static str {
        if self.request.is_here() {
            "The file ends before the video does. It may be incomplete, or its drive was disconnected."
        } else {
            "The video stopped early."
        }
    }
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
        if request.is_here() {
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
        // Opening it again after it broke may fail for the same reason.
        let was_lost = self.lost > 0 || (self.early > 0 && !has_other_source);
        match stop.cause {
            Cause::EndedEarly if self.early < most_reopened => {
                self.early += 1;
                Remedy::Again(Duration::ZERO)
            }
            Cause::Broke | Cause::NeverStarted
                if (stop.cause == Cause::Broke || was_lost) && self.lost < MOST_RETRIES =>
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
    use crate::online::{Stream, Via};
    use crate::player::TorrentPlay;
    use crate::providers::TorrentResult;
    use crate::settings::StreamMode;

    fn stop(cause: Cause, at: f64) -> Stop {
        Stop {
            reason: String::new(),
            at,
            cause,
        }
    }

    fn request(source: Source, is_shared: bool, start: f64) -> Request {
        let mut request = Request {
            media: None,
            episode: 1,
            title: String::new(),
            source,
            stream: Stream::default(),
            sources: Vec::new(),
            subtitles: Vec::new(),
            start,
            via: Via {
                provider: String::new(),
                mode: StreamMode::Sub,
            },
            torrent: None,
            previous: None,
            next: None,
            is_elsewhere: false,
        };
        if is_shared {
            let headers = &mut request.stream.headers;
            headers.insert("X-Key".into(), "1".into());
        }
        request
    }

    #[test]
    fn tells_what_was_cut_off_from_what_is_over() {
        let is_early = |request: &Request, position, format| {
            let end = End {
                request,
                position,
                duration: 1440.0,
                format,
            };
            end.is_early()
        };
        const MP4: &str = "mov,mp4,m4a,3gp,3g2,mj2";
        let here = request(Source::Local, false, 0.0);
        let shared = request(Source::Local, true, 0.0);
        let online = request(Source::Online, false, 0.0);
        let mut torrent = request(Source::Online, false, 0.0);
        torrent.torrent = Some(TorrentPlay {
            result: TorrentResult::default(),
            episodes: Vec::new(),
        });
        for request in [&here, &shared, &online, &torrent] {
            // The credits can be a few seconds short.
            assert!(!is_early(request, 1439.9, "mkv"));
            assert!(!is_early(request, 1425.0, "mkv"));
            assert!(is_early(request, 700.0, "mkv"));
            assert!(is_early(request, 700.0, MP4));
        }
        // A length that's guessed can be far off, or a subtitle be longer.
        assert!(!is_early(&here, 700.0, "mpegts"));
        assert!(!is_early(&here, 700.0, "avi"));
        assert!(!is_early(&here, 1380.0, "mkv"));
        // Others' files are tried again there first.
        for mut request in [shared, torrent] {
            assert!(is_early(&request, 700.0, "mpegts"));
            assert!(is_early(&request, 1380.0, "mkv"));
            request.start = 700.0;
            assert!(!is_early(&request, 700.5, "mpegts"));
            assert!(is_early(&request, 700.5, "mkv"));
            request.start = 1380.0;
            assert!(!is_early(&request, 1380.5, "mkv"));
        }
    }

    #[test]
    fn a_file_elsewhere_is_waited_for_after_it_was_cut_off() {
        let mut recovery = Recovery::default();
        let shared = request(Source::Local, true, 0.0);
        let mut remedy = |cause| recovery.remedy(&stop(cause, 100.0), &shared);
        assert_eq!(remedy(Cause::EndedEarly), Remedy::Again(Duration::ZERO));
        let wait = |seconds| Remedy::Again(Duration::from_secs(seconds));
        assert_eq!(remedy(Cause::NeverStarted), wait(1));
        assert_eq!(remedy(Cause::NeverStarted), wait(2));

        let here = request(Source::Local, false, 0.0);
        let early = stop(Cause::EndedEarly, 100.0);
        assert_eq!(Recovery::default().remedy(&early, &here), Remedy::GiveUp);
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
