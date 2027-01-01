//! Small pictures of a file's scenes, for looking around on the seek bar.

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;

use egui::{ColorImage, TextureHandle, TextureOptions};

use crate::backend::Backend;
use crate::jobs::Task;
use crate::util::process::{command, find_program};

/// How wide the pictures are, in pixels.
const WIDTH: u32 = 320;

/// Pictures are this many seconds apart at least.
const STEP: f64 = 5.0;

/// How many are kept.
const KEEP: usize = 64;

/// The pictures of one file. Made with ffmpeg, which mpv needs too; without
/// it there are none.
pub struct Previews {
    ffmpeg: Option<PathBuf>,
    file: PathBuf,
    /// By which step they show, the latest last.
    pictures: Vec<(u32, Option<TextureHandle>)>,
    making: Option<(u32, Task<Option<ColorImage>>)>,
}

impl Previews {
    pub fn new(file: &str) -> Self {
        let file = PathBuf::from(file);
        Self {
            ffmpeg: file.is_file().then(|| find_program("ffmpeg")).flatten(),
            file,
            pictures: Vec::new(),
            making: None,
        }
    }

    /// Whether there are pictures of this video: not once a few weren't made.
    pub fn can_be(&self) -> bool {
        const FAILURES: usize = 3;
        let failed = self.pictures.iter().filter(|(_, made)| made.is_none());
        self.ffmpeg.is_some() && failed.count() < FAILURES
    }

    /// The picture at a time, or the closest one there is while it's made.
    pub fn at(
        &mut self,
        ui: &egui::Context,
        backend: &Arc<Backend>,
        time: f64,
    ) -> Option<TextureHandle> {
        let ffmpeg = self.ffmpeg.as_ref()?;
        if let Some((step, task)) = &self.making
            && let Some(picture) = task.take()
        {
            let texture = picture.map(|p| ui.load_texture("preview", p, TextureOptions::LINEAR));
            self.pictures.push((*step, texture));
            self.making = None;
            if self.pictures.len() > KEEP {
                self.pictures.remove(0);
            }
        }
        let wanted = (time / STEP) as u32;
        if self.making.is_none() && !self.pictures.iter().any(|(step, _)| *step == wanted) {
            let (ffmpeg, file) = (ffmpeg.clone(), self.file.clone());
            let make = move |_: &_| picture(&ffmpeg, &file, f64::from(wanted) * STEP);
            self.making = Some((wanted, backend.run(make)));
        }
        self.pictures
            .iter()
            .filter_map(|(step, texture)| Some((step.abs_diff(wanted), texture.as_ref()?)))
            .min_by_key(|(distance, _)| *distance)
            .map(|(_, texture)| texture.clone())
    }
}

fn picture(ffmpeg: &Path, file: &Path, time: f64) -> Option<ColorImage> {
    let output = command(ffmpeg)
        .args(["-v", "error", "-noaccurate_seek", "-ss", &time.to_string()])
        .arg("-i")
        .arg(file)
        .args(["-an", "-sn", "-frames:v", "1"])
        .args(["-vf", &format!("scale={WIDTH}:-2")])
        .args(["-f", "image2pipe", "-c:v", "mjpeg", "-"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let picture = image::load_from_memory(&output.stdout).ok()?.into_rgba8();
    let size = [picture.width() as usize, picture.height() as usize];
    Some(ColorImage::from_rgba_unmultiplied(size, picture.as_raw()))
}
