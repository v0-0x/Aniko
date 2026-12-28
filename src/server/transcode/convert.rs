//! A video converted while it's played.

use std::io::{self, Read};
use std::process::{ChildStdout, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use super::plan::Plan;
use super::probe::Probe;
use super::{Input, complaint, ffmpeg, read_complaints};
use crate::settings::TranscodeSettings;
use crate::util::process::Running;
use crate::util::{Error, Result};

/// How long ffmpeg gets for the start of a video that may never come.
const FIRST_OUTPUT: Duration = Duration::from_secs(20);

/// How often it's looked meanwhile whether someone still waits for it.
const LOOK_EVERY: Duration = Duration::from_millis(100);

/// An MP4 as ffmpeg writes it. Dropping it stops ffmpeg.
pub struct Conversion {
    /// All it writes, until someone reads it.
    output: Option<Output>,
    complaints: Option<JoinHandle<Vec<u8>>>,
    running: Running,
}

/// What was read to see whether anything comes, and the rest.
pub type Output = io::Chain<io::Cursor<Vec<u8>>, ChildStdout>;

/// Starts converting a video from `start` seconds, which has to be one
/// [`start`](super::start) gave. `left` tells when nobody waits for it any
/// more. Must be kept on the thread that calls this: ffmpeg ends with it.
pub fn convert(
    settings: &TranscodeSettings,
    plan: Plan,
    probe: &Probe,
    input: &Input,
    start: f64,
    left: &Receiver<()>,
) -> Result<Conversion> {
    crate::log!("video from {start:.0}s: {}", plan.describe());
    let within = plan.may_stall(start).then_some(FIRST_OUTPUT);
    match run(settings, &plan, probe, input, start, within, left)? {
        Some(conversion) => Ok(conversion),
        None => {
            let plan = plan.without_preroll();
            run(settings, &plan, probe, input, start, None, left)?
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
    left: &Receiver<()>,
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
    let asked = Instant::now();
    let (first, rest) = loop {
        match first.recv_timeout(LOOK_EVERY) {
            Ok((first, rest)) => break (first?, rest),
            Err(RecvTimeoutError::Disconnected) => return Err(nothing()),
            Err(RecvTimeoutError::Timeout) => {}
        }
        if left.try_recv() != Err(TryRecvError::Empty) {
            running.wait(|| true)?;
            return Err(Error::new("Nobody waits for the video any more."));
        }
        if within.is_some_and(|within| asked.elapsed() > within) {
            running.wait(|| true)?;
            return Ok(None);
        }
    };
    if first.is_empty() {
        let said = complaints.join().unwrap_or_default();
        return Err(Error(format!(
            "ffmpeg couldn't convert the video: {}",
            complaint(&said)
        )));
    }
    Ok(Some(Conversion {
        output: Some(io::Cursor::new(first).chain(rest)),
        complaints: Some(complaints),
        running,
    }))
}

impl Conversion {
    /// What there is to read, on any thread. Only the first gets it.
    pub fn output(&mut self) -> Option<Output> {
        self.output.take()
    }
}

impl Drop for Conversion {
    fn drop(&mut self) {
        // It's over, or nobody watches any more: then ffmpeg waits for
        // someone to read, and wouldn't hear that it's to stop.
        self.output = None;
        let is_over = matches!(self.running.wait(|| true), Ok(Some(_)));
        let said = self.complaints.take().and_then(|c| c.join().ok());
        let said = complaint(&said.unwrap_or_default());
        if is_over && !said.is_empty() {
            crate::log!("ffmpeg: {said}");
        }
    }
}
