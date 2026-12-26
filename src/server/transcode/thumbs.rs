//! Pictures of what's at a time of a video, to show over the seek bar.

use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use super::{Input, ffmpeg, output};
use crate::settings::TranscodeSettings;
use crate::util::{Error, Result};

/// Seconds between two pictures.
const EVERY: u32 = 10;
/// How many are kept: about 3 MB.
const KEEP: usize = 400;
const TIMEOUT: Duration = Duration::from_secs(20);

type Key = (String, u32);

#[derive(Default)]
struct Kept {
    pictures: HashMap<Key, Arc<Vec<u8>>>,
    /// The oldest first.
    order: VecDeque<Key>,
}

/// The pictures made last.
#[derive(Default)]
pub struct Thumbs {
    kept: Mutex<Kept>,
    /// Held while one is made: a seek bar that's moved fast asks for many.
    making: [Mutex<()>; 2],
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Thumbs {
    /// The picture at `at` seconds of a file, as JPEG.
    pub fn get(&self, settings: &TranscodeSettings, path: &str, at: f64) -> Result<Arc<Vec<u8>>> {
        let at = (at.max(0.0) as u32) / EVERY * EVERY;
        let key = (path.to_owned(), at);
        let known = || lock(&self.kept).pictures.get(&key).cloned();
        if let Some(picture) = known() {
            return Ok(picture);
        }
        let turn = (at / EVERY) as usize % self.making.len();
        let _making = lock(&self.making[turn]);
        // It may have been made while this waited.
        if let Some(picture) = known() {
            return Ok(picture);
        }
        let picture = Arc::new(make(settings, path, at)?);
        let mut kept = lock(&self.kept);
        kept.pictures.insert(key.clone(), Arc::clone(&picture));
        kept.order.push_back(key);
        if kept.order.len() > KEEP
            && let Some(oldest) = kept.order.pop_front()
        {
            kept.pictures.remove(&oldest);
        }
        Ok(picture)
    }
}

fn make(settings: &TranscodeSettings, path: &str, at: u32) -> Result<Vec<u8>> {
    let mut command = ffmpeg(settings)?;
    // Only the keyframe before it is read.
    command.args(["-skip_frame", "nokey", "-noaccurate_seek"]);
    command.args(["-ss", &at.to_string()]);
    command.args(Input::file(path).arguments());
    command.args(["-map", "0:V:0", "-an", "-sn", "-frames:v", "1"]);
    command.args(["-vf", "scale=240:-2", "-f", "image2"]);
    command.args(["-c:v", "mjpeg", "-q:v", "6", "pipe:1"]);
    let picture = output(&mut command, TIMEOUT)?;
    if picture.is_empty() {
        return Err(Error::new("There's no picture there."));
    }
    Ok(picture)
}
