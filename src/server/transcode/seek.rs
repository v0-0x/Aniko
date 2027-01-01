//! Where in a video a player that asks for a time really starts.

use std::collections::VecDeque;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::plan::{Plan, SEEK_MARGIN};
use super::{Input, ffprobe, output};
use crate::settings::TranscodeSettings;

/// How long the keyframes may take to be found: a disk may have to wake up.
const TIMEOUT: Duration = Duration::from_secs(40);

/// A keyframe this soon after the time that's asked for is better than one
/// further back: it's mostly the end of a scene that's skipped to.
const AHEAD: f64 = 1.5;

/// Where a video starts when it's asked for from `at`, and how it's made then.
/// `clock` is what the video's clock says at its start.
pub fn start(
    settings: &TranscodeSettings,
    plan: Plan,
    input: &Input,
    clock: f64,
    at: f64,
) -> (f64, Plan) {
    match start_of(settings, &plan, input, clock, at) {
        Some(start) => (start, plan),
        None => (at, plan.converted()),
    }
}

/// How many of [`Unsure`] are remembered.
const KEEP: usize = 64;

/// Where videos were said to start without a keyframe being known there.
/// Other computers ask for the start first and then for the video, and have
/// no word for that it has to be converted then.
#[derive(Default)]
pub struct Unsure(Mutex<VecDeque<(String, i64)>>);

impl Unsure {
    fn starts(&self) -> MutexGuard<'_, VecDeque<(String, i64)>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// They say it back with three decimals.
    fn key(video: &str, start: f64) -> (String, i64) {
        (video.to_owned(), (start * 1000.0).round() as i64)
    }

    pub fn add(&self, video: &str, start: f64) {
        let mut starts = self.starts();
        starts.push_back(Self::key(video, start));
        if starts.len() > KEEP {
            starts.pop_front();
        }
    }

    pub fn has(&self, video: &str, start: f64) -> bool {
        self.starts().contains(&Self::key(video, start))
    }
}

/// The time a plan starts at when asked for `at`. Copied video only starts at
/// a keyframe; `None` when it isn't known which, and converting is needed.
fn start_of(
    settings: &TranscodeSettings,
    plan: &Plan,
    input: &Input,
    clock: f64,
    at: f64,
) -> Option<f64> {
    if at <= 0.0 {
        return Some(0.0);
    }
    if !plan.copies_video() {
        return Some(at);
    }
    let started = Instant::now();
    for window in [20.0, 120.0] {
        let from = (at - window).max(0.0);
        let left = TIMEOUT.saturating_sub(started.elapsed());
        // Online streams can't be asked to go to their very start.
        let after = if from > 0.0 {
            format!("{:.3}", clock + from)
        } else {
            String::new()
        };
        let part = format!("{after}%{:.3}", clock + at + AHEAD + 1.0);
        let mut keys = keyframes(settings, input, &part, left)?;
        keys.iter_mut().for_each(|key| *key -= clock);
        keys.sort_by(f64::total_cmp);
        match pick(&keys, at) {
            Some(key) => return Some(key),
            None if from <= 0.0 => return Some(0.0),
            None => {}
        }
    }
    None
}

fn keyframes(
    settings: &TranscodeSettings,
    input: &Input,
    part: &str,
    within: Duration,
) -> Option<Vec<f64>> {
    let mut command = ffprobe(settings).ok()?;
    command.args(["-select_streams", "v:0"]);
    command.args(["-show_entries", "packet=pts_time,flags", "-of", "csv=p=0"]);
    command.args(["-read_intervals", part]);
    let lines = output(command.args(input.arguments()), within)
        .inspect_err(|e| crate::log!("video: {e}"))
        .ok()?;
    let lines = String::from_utf8_lossy(&lines).into_owned();
    let key = |line: &str| {
        let (time, flags) = line.trim().split_once(',')?;
        flags.starts_with('K').then(|| time.parse().ok())?
    };
    Some(lines.lines().filter_map(key).collect())
}

/// The keyframe to start at: the last one, or the next if that's close.
fn pick(keys: &[f64], at: f64) -> Option<f64> {
    let last = keys.iter().rposition(|key| *key <= at + 0.0005);
    let next = last.map_or(0, |last| last + 1);
    let is_next_better = keys.get(next).is_some_and(|key| key - at <= AHEAD)
        && last.is_none_or(|last| at - keys[last] > 0.5);
    let mut picked = if is_next_better { next } else { last? };
    // ffmpeg would land on one that follows this closely instead.
    while keys
        .get(picked + 1)
        .is_some_and(|key| key - keys[picked] < SEEK_MARGIN + 0.05)
    {
        picked += 1;
    }
    Some(keys[picked])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remembers_where_it_isnt_sure() {
        let unsure = Unsure::default();
        unsure.add("a", 12.345_678);
        assert!(unsure.has("a", 12.346));
        assert!(!unsure.has("a", 12.0) && !unsure.has("b", 12.346));
        for n in 0..KEEP {
            unsure.add("b", n as f64);
        }
        assert!(!unsure.has("a", 12.346));
    }

    #[test]
    fn starts_at_a_keyframe() {
        let keys = [0.0, 10.0, 20.0, 20.2, 30.0];
        assert_eq!(pick(&keys, 15.0), Some(10.0));
        assert_eq!(pick(&keys, 10.0), Some(10.0));
        // The next scene is about to start.
        assert_eq!(pick(&keys, 29.0), Some(30.0));
        // One right after it would be taken for it.
        assert_eq!(pick(&keys, 20.1), Some(20.2));
        assert_eq!(pick(&keys, 19.0), Some(20.2));
        assert_eq!(pick(&[40.0], 12.0), None);
        assert_eq!(pick(&[], 12.0), None);
    }
}
