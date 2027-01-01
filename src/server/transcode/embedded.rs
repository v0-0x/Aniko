//! The subtitles in videos. All of a file has to be read for them, which takes
//! as long as it plays when it's a torrent or far away: what there is so far
//! can be had meanwhile.

use std::collections::VecDeque;
use std::fs;
use std::io::Read;
use std::process::{Command, Stdio};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use super::{Input, complaint, ffmpeg, read_complaints};
use crate::settings::TranscodeSettings;
use crate::util::process::Running;
use crate::util::{Error, Result};

/// How many tracks are remembered.
const KEEP: usize = 8;
/// Reading goes on for this long without anyone asking for it.
const IDLE: Duration = Duration::from_secs(60);
/// It starts this many seconds before what's asked for, as lines that began
/// earlier may still be shown.
const BEFORE: f64 = 15.0;
/// It's waited for what's this many seconds after what was read. What's
/// further is there sooner when it's started from anew.
const NEAR: f64 = 60.0;
/// How long a player waits at first: there may be no line for a while.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long it's waited for all of a track.
const WHOLE: Duration = Duration::from_secs(120);
/// The most that's read, in bytes.
const MAX_TEXT: u64 = 64 << 20;

/// A track of a video, in the form that's wanted.
#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    input: Input,
    /// The file's size and when it changed: another one isn't the same.
    version: Option<(u64, SystemTime)>,
    index: usize,
    /// As ASS, with its styles. Otherwise it's WebVTT.
    is_styled: bool,
}

impl Track {
    pub fn new(input: Input, index: usize, is_styled: bool) -> Self {
        let about = (!input.is_web()).then(|| fs::metadata(&input.address).ok());
        let version = about
            .flatten()
            .and_then(|about| Some((about.len(), about.modified().ok()?)));
        Self {
            input,
            version,
            index,
            is_styled,
        }
    }

    /// What has ffmpeg write it, from some seconds on.
    fn command(&self, settings: &TranscodeSettings, from: f64) -> Result<Command> {
        let mut command = ffmpeg(settings)?;
        let from = from.to_string();
        command
            .args(["-ss", &from])
            .args(self.input.arguments())
            .args(["-map", &format!("0:s:{}", self.index)])
            .args(["-output_ts_offset", &from, "-flush_packets", "1"]);
        if self.is_styled {
            // In the order they're in the file: that of the script is only
            // known at its end.
            command.args(["-ignore_readorder", "1", "-f", "ass", "pipe:1"]);
        } else {
            command.args(["-f", "webvtt", "pipe:1"]);
        }
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
        Ok(command)
    }
}

/// What there is of a track.
#[derive(Debug, Clone, PartialEq)]
pub struct Part {
    pub text: String,
    /// What starts before this many seconds isn't in it.
    pub from: f64,
    pub has_more: bool,
}

#[derive(Default)]
struct SoFar {
    text: Vec<u8>,
    /// How much of it are whole lines.
    lines: usize,
    /// When the last subtitle starts, in seconds.
    reached: Option<f64>,
    /// How it ended, with what went wrong if something did.
    ended: Option<Result<(), String>>,
}

impl SoFar {
    fn add(&mut self, piece: &[u8]) {
        self.text.extend_from_slice(piece);
        let Some(end) = piece.iter().rposition(|b| *b == b'\n') else {
            return;
        };
        let end = self.text.len() - piece.len() + end + 1;
        let new = String::from_utf8_lossy(&self.text[self.lines..end]);
        if let Some(last) = new.lines().rev().find_map(starts_at) {
            self.reached = Some(last);
        }
        self.lines = end;
    }
}

/// When a subtitle starts, if a line of ASS or WebVTT says so.
fn starts_at(line: &str) -> Option<f64> {
    let time = match line.strip_prefix("Dialogue:") {
        Some(event) => event.split(',').nth(1)?,
        None => line.split_once(" --> ")?.0,
    };
    time.split(':').try_fold(0.0, |all, part| {
        Some(all * 60.0 + part.parse::<f64>().ok()?)
    })
}

/// A track that's being read, or was.
struct Reading {
    track: Track,
    from: f64,
    so_far: Mutex<SoFar>,
    /// Told whenever there's more.
    news: Condvar,
    used: Mutex<Instant>,
}

impl Reading {
    fn has_failed(&self) -> bool {
        matches!(lock(&self.so_far).ended, Some(Err(_)))
    }

    /// Whether what's at a time comes soon, if it isn't there yet. Without
    /// one all of it is wanted.
    fn has(&self, at: Option<f64>) -> bool {
        let Some(at) = at else {
            return self.from == 0.0;
        };
        let so_far = lock(&self.so_far);
        let reached = so_far.reached.unwrap_or(self.from);
        self.from <= at && (so_far.ended.is_some() || at - reached < NEAR)
    }

    /// Runs ffmpeg to its end, or until nobody asks for it any more.
    fn run(&self, command: &mut Command) -> Result<(), String> {
        let failed = |e: std::io::Error| format!("ffmpeg couldn't be started: {e}");
        let mut running = Running::start(command).map_err(failed)?;
        let (out, err) = (running.child().stdout.take(), running.child().stderr.take());
        let is_idle = || lock(&self.used).elapsed() > IDLE;
        let (ended, said) = thread::scope(|scope| {
            let complaints = scope.spawn(|| err.map(read_complaints).unwrap_or_default());
            scope.spawn(|| out.map(|out| self.take(out)));
            (running.wait(is_idle), complaints.join())
        });
        match ended.map_err(failed)? {
            None => Err("Nobody asked for the subtitles any more.".to_owned()),
            // Of a file that breaks off, there's what came before that.
            Some(status) if !status.success() && lock(&self.so_far).reached.is_none() => {
                let said = complaint(&said.unwrap_or_default());
                Err(format!("ffmpeg couldn't read the subtitles: {said}"))
            }
            Some(_) => Ok(()),
        }
    }

    fn take(&self, from: impl Read) {
        let mut from = from.take(MAX_TEXT);
        let mut buffer = [0; 16 << 10];
        while let Ok(n @ 1..) = from.read(&mut buffer) {
            lock(&self.so_far).add(&buffer[..n]);
            self.news.notify_all();
        }
    }

    /// What there is once that's enough, or after a while.
    fn wait(&self, within: Duration, is_enough: impl Fn(&SoFar) -> bool) -> Result<Part> {
        let asked = Instant::now();
        let mut so_far = lock(&self.so_far);
        loop {
            *lock(&self.used) = Instant::now();
            let left = within.saturating_sub(asked.elapsed());
            if so_far.ended.is_some() || is_enough(&so_far) || left.is_zero() {
                break;
            }
            let waited = self.news.wait_timeout(so_far, left.min(IDLE / 2));
            so_far = waited.unwrap_or_else(PoisonError::into_inner).0;
        }
        if let Some(Err(e)) = &so_far.ended {
            return Err(Error(e.clone()));
        }
        let has_more = so_far.ended.is_none();
        let mut text = String::from_utf8_lossy(&so_far.text).into_owned();
        if has_more {
            // Not a line that's only half there.
            let end = if self.track.is_styled { "\n" } else { "\n\n" };
            text.truncate(text.rfind(end).map_or(0, |at| at + end.len()));
        }
        Ok(Part {
            text,
            from: self.from,
            has_more,
        })
    }
}

/// The tracks that were asked for last.
#[derive(Default)]
pub struct Embedded(Mutex<VecDeque<Arc<Reading>>>);

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Embedded {
    /// What there is of a track for a player that's at some second of it.
    pub fn at(&self, settings: &TranscodeSettings, track: Track, at: f64) -> Result<Part> {
        let reading = self.reading(settings, track, Some(at))?;
        reading.wait(PATIENCE, |so_far| so_far.reached.is_some_and(|r| r > at))
    }

    /// All of a track, or as much as there is after two minutes.
    pub fn whole(&self, settings: &TranscodeSettings, track: Track) -> Result<String> {
        let reading = self.reading(settings, track, None)?;
        Ok(reading.wait(WHOLE, |_| false)?.text)
    }

    /// One that has what's wanted, started if there's none.
    fn reading(
        &self,
        settings: &TranscodeSettings,
        track: Track,
        at: Option<f64>,
    ) -> Result<Arc<Reading>> {
        let mut all = lock(&self.0);
        all.retain(|reading| !reading.has_failed());
        let fitting = all.iter().enumerate();
        let fitting = fitting.filter(|(_, r)| r.track == track && r.has(at));
        // The one with the most of it.
        let best = fitting.min_by(|(_, a), (_, b)| a.from.total_cmp(&b.from));
        if let Some(reading) = best.map(|(place, _)| place).and_then(|p| all.remove(p)) {
            *lock(&reading.used) = Instant::now();
            all.push_back(Arc::clone(&reading));
            return Ok(reading);
        }
        let from = at.map_or(0.0, |at| (at - BEFORE).floor());
        let from = if from < BEFORE { 0.0 } else { from };
        let mut command = track.command(settings, from)?;
        let reading = Arc::new(Reading {
            track,
            from,
            so_far: Mutex::default(),
            news: Condvar::new(),
            used: Mutex::new(Instant::now()),
        });
        let work = {
            let reading = Arc::clone(&reading);
            move || {
                let ended = reading.run(&mut command);
                lock(&reading.so_far).ended = Some(ended);
                reading.news.notify_all();
            }
        };
        // A thread of its own: ffmpeg ends with the one that started it.
        thread::Builder::new()
            .name("subtitles".into())
            .spawn(work)?;
        all.push_back(Arc::clone(&reading));
        if all.len() > KEEP {
            all.pop_front();
        }
        Ok(reading)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knows_how_far_it_is() {
        let mut so_far = SoFar::default();
        so_far.add(b"[Events]\nDialogue: 0,0:01:02.50,0:01:03.00,Default,,a\nDialogue: 0,0:09");
        assert_eq!(so_far.reached, Some(62.5));
        so_far.add(b":00.00,0:09:01.00,Default,,b\n");
        assert_eq!(so_far.reached, Some(540.0));
        assert_eq!(starts_at("10:00.023 --> 10:03.023"), Some(600.023));
        assert_eq!(starts_at("01:00:00.000 --> 01:00:01.000"), Some(3600.0));
        assert_eq!(starts_at("Well, hello"), None);
    }

    #[cfg(unix)]
    #[test]
    fn gives_what_there_is_so_far() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        let (program, starts) = (dir.path().join("ffmpeg"), dir.path().join("starts"));
        let go_on = dir.path().join("go-on");
        // Writes two lines, and the last once it's let.
        let script = format!(
            "#!/bin/sh\necho \"$6\" >> '{}'\n\
             printf 'WEBVTT\\n\\n00:01.000 --> 00:02.000\\none\\n\\n00:50.000 --> 00:51.000\\ntwo\\n\\n01:'\n\
             while [ ! -e '{}' ]; do sleep 0.05; done\n\
             printf '40.000 --> 01:41.000\\nthree\\n\\n'\n",
            starts.display(),
            go_on.display(),
        );
        fs::write(&program, script).unwrap();
        fs::set_permissions(&program, PermissionsExt::from_mode(0o700)).unwrap();
        let settings = TranscodeSettings {
            ffmpeg_path: program.to_string_lossy().into_owned(),
            ..TranscodeSettings::default()
        };
        let embedded = Embedded::default();
        let track = || Track::new(Input::file("a.mkv"), 0, false);
        let first = embedded.at(&settings, track(), 10.0).unwrap();
        // The one after that may still be on its way, but isn't there in parts.
        let (one, two) = ("one\n\n", "two\n\n");
        let is_whole = first.text.ends_with(one) || first.text.ends_with(two);
        assert!(first.has_more && is_whole, "{first:?}");
        assert!(first.text.contains(one), "{first:?}");
        // Far from there it's started again, a bit before.
        let far = embedded.at(&settings, track(), 1000.0).unwrap();
        assert_eq!(far.from, 985.0);
        fs::write(&go_on, "").unwrap();
        let whole = embedded.whole(&settings, track()).unwrap();
        assert!(whole.ends_with("three\n\n"), "{whole}");
        // What's known isn't read again.
        let again = embedded.at(&settings, track(), 1000.0).unwrap();
        assert_eq!(
            (again.text, again.from, again.has_more),
            (whole, 0.0, false)
        );
        let starts = fs::read_to_string(&starts).unwrap();
        assert_eq!(starts, "0\n985\n");
    }
}
