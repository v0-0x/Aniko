//! What can be taken from what's playing: a picture of it, and how it plays.

use std::path::PathBuf;

use image::RgbaImage;

use super::session::Player;
use crate::history;
use crate::paths;
use crate::util::format::{clock, count};
use crate::util::text::file_name;
use crate::util::{Error, Result};

impl Player {
    /// Saves what's shown as a picture, and says where.
    pub fn take_screenshot(&mut self) -> Result<PathBuf> {
        let Some(request) = self.request() else {
            return Err(Error::new("Nothing is playing."));
        };
        let dir = paths::pictures_dir().join("Sabiko");
        std::fs::create_dir_all(&dir)?;
        let anime = request.media.as_ref().map_or(&*request.title, |media| {
            media.title(self.backend.settings().ui.title_language)
        });
        let time = clock(self.state.position).replace(':', ".");
        let name = match request.episode {
            0 => format!("{anime} {time}"),
            episode => format!("{anime} {episode} {time}"),
        };
        let path = dir.join(format!("{}.png", file_name(&name)));
        // The mpv in Sabiko's app for macOS can't write pictures.
        if cfg!(target_os = "macos") {
            self.mpv.ask_for_picture();
            self.screenshot = Some(path.clone());
        } else {
            self.mpv
                .command(&["screenshot-to-file", &path.to_string_lossy()]);
        }
        Ok(path)
    }

    pub(super) fn save_screenshot(&mut self, picture: Option<RgbaImage>) {
        let Some(path) = self.screenshot.take() else {
            return;
        };
        self.backend.attempt(move |_| {
            let picture = picture.ok_or(Error::new("There's no picture to save."))?;
            picture
                .save(&path)
                .map_err(|e| Error(format!("The screenshot couldn't be saved: {e}")))
        });
    }

    /// How the video is being played, as names and values. Asks mpv: not for
    /// every frame.
    pub fn stats(&self) -> Vec<(&'static str, String)> {
        let text = |name| self.mpv.text(name).unwrap_or_default();
        let number = |name| self.mpv.number(name).unwrap_or_default();
        let source = self.request().map_or_else(String::new, |request| {
            match (&request.torrent, request.source) {
                (Some(torrent), _) => torrent.result.name.clone(),
                (None, history::Source::Online) => request.via.provider.clone(),
                (None, history::Source::Local) => text("filename"),
            }
        });
        let decoder = match text("hwdec-current").as_str() {
            "" | "no" => "in software".to_owned(),
            decoder => decoder.to_owned(),
        };
        let bitrate = match number("video-bitrate") {
            // Not known yet, or never.
            0.0 => number("file-size") * 8.0 / self.state.duration.max(1.0),
            bitrate => bitrate,
        };
        let dropped = number("frame-drop-count") + number("decoder-frame-drop-count");
        let mut stats = vec![
            ("Source", source),
            (
                "Picture",
                format!(
                    "{}×{} · {:.3} fps",
                    number("width"),
                    number("height"),
                    number("container-fps")
                ),
            ),
            ("Video", format!("{} · {decoder}", text("video-format"))),
            (
                "Audio",
                format!(
                    "{} · {} · {} Hz",
                    text("audio-codec-name"),
                    count(number("audio-params/channel-count") as usize, "channel"),
                    number("audio-params/samplerate")
                ),
            ),
            ("Bitrate", format!("{:.1} Mbit/s", bitrate / 1e6)),
            ("Dropped", count(dropped as usize, "frame")),
            (
                "Buffer",
                format!("{:.0} s", number("demuxer-cache-duration")),
            ),
        ];
        if self.state.volume > 100.0 {
            stats.push(("Volume", format!("{:.0}%", self.state.volume)));
        }
        stats
    }
}
