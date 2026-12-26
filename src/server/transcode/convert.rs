//! A video converted while it's played.

use std::io::{self, Read};
use std::process::{ChildStdout, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use super::plan::Plan;
use super::probe::Probe;
use super::{Input, complaint, ffmpeg, read_complaints};
use crate::settings::TranscodeSettings;
use crate::util::process::Running;
use crate::util::{Error, Result};

/// How long ffmpeg gets for the start of a video that may never come.
const FIRST_OUTPUT: Duration = Duration::from_secs(20);

/// An MP4 as ffmpeg writes it. Dropping it stops ffmpeg.
pub struct Conversion {
    /// What was read to see whether anything comes.
    first: io::Cursor<Vec<u8>>,
    /// Until it's over.
    rest: Option<ChildStdout>,
    complaints: Option<JoinHandle<Vec<u8>>>,
    running: Running,
}

/// Starts converting a video from `start` seconds, which has to be one
/// [`start_of`](super::start_of) gave. Must be read on the thread that calls
/// this: ffmpeg ends with it.
pub fn convert(
    settings: &TranscodeSettings,
    plan: Plan,
    probe: &Probe,
    input: &Input,
    start: f64,
) -> Result<Conversion> {
    crate::log!("video from {start:.0}s: {}", plan.describe());
    let within = plan.may_stall(start).then_some(FIRST_OUTPUT);
    match run(settings, &plan, probe, input, start, within)? {
        Some(conversion) => Ok(conversion),
        None => {
            let plan = plan.without_preroll();
            run(settings, &plan, probe, input, start, None)?
                .ok_or_else(|| Error::new("ffmpeg gave nothing."))
        }
    }
}

/// `None` when nothing came in time.
fn run(
    settings: &TranscodeSettings,
    plan: &Plan,
    probe: &Probe,
    input: &Input,
    start: f64,
    within: Option<Duration>,
) -> Result<Option<Conversion>> {
    let mut command = ffmpeg(settings)?;
    command
        .args(plan.arguments(settings, probe, input, start))
        .args(plan.as_stream(settings))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut running = Running::start(&mut command)
        .map_err(|e| Error(format!("ffmpeg couldn't be started: {e}")))?;
    let nothing = || Error::new("ffmpeg gave nothing.");
    let mut out = running.child().stdout.take().ok_or_else(nothing)?;
    let err = running.child().stderr.take().ok_or_else(nothing)?;
    let complaints = thread::spawn(move || read_complaints(err));

    let (sender, first) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut start = vec![0; 32 << 10];
        let read = out.read(&mut start).map(|n| {
            start.truncate(n);
            start
        });
        // Nobody waits for it once it took too long.
        let _ = sender.send((read, out));
    });
    let came = match within {
        Some(within) => first.recv_timeout(within),
        None => first.recv().map_err(|_| RecvTimeoutError::Disconnected),
    };
    let (first, rest) = match came {
        Ok((first, rest)) => (first?, rest),
        Err(RecvTimeoutError::Timeout) => {
            running.wait(|| true)?;
            return Ok(None);
        }
        Err(RecvTimeoutError::Disconnected) => return Err(nothing()),
    };
    if first.is_empty() {
        let said = complaints.join().unwrap_or_default();
        return Err(Error(format!(
            "ffmpeg couldn't convert the video: {}",
            complaint(&said)
        )));
    }
    Ok(Some(Conversion {
        first: io::Cursor::new(first),
        rest: Some(rest),
        complaints: Some(complaints),
        running,
    }))
}

impl Read for Conversion {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        match self.first.read(buffer)? {
            0 => self.rest.as_mut().map_or(Ok(0), |rest| rest.read(buffer)),
            n => Ok(n),
        }
    }
}

impl Drop for Conversion {
    fn drop(&mut self) {
        // It's over, or nobody watches any more: then ffmpeg waits for
        // someone to read, and wouldn't hear that it's to stop.
        self.rest = None;
        let is_over = matches!(self.running.wait(|| true), Ok(Some(_)));
        let said = self.complaints.take().and_then(|c| c.join().ok());
        let said = complaint(&said.unwrap_or_default());
        if is_over && !said.is_empty() {
            crate::log!("ffmpeg: {said}");
        }
    }
}
