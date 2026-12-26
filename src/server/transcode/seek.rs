//! Where in a video a player that asks for a time really starts.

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
