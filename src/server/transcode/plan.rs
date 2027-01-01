//! How a video gets to a player: as it is, packed anew, or converted.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::Input;
use super::probe::{Probe, Stream};
use crate::settings::{HwAccel, TranscodeMode, TranscodeSettings};
use crate::util::{Error, Result};

/// Copied video starts this much after the keyframe it's to start at, for
/// ffmpeg to land on that one: it looks for one some way before.
pub(super) const SEEK_MARGIN: f64 = 0.4;

/// How far before its start a video with subtitles drawn on it is read, for
/// a line that's shown since then.
const PREROLL: f64 = 10.0;

/// How long the parts of a video that's asked for in parts are.
pub(super) const SEGMENT: u32 = 4;

/// The video a player can decode, like `h264`, `hevc` or `hevc-10`, and `mkv`
/// if it opens such files.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caps(BTreeSet<String>);

impl Caps {
    /// What Chromium plays.
    const USUAL: [&str; 7] = ["h264", "vp8", "vp9", "vp9-10", "av1", "av1-10", "mkv"];

    /// Reads a list with commas; none stands for what's usual.
    pub fn parse(list: &str) -> Self {
        let named = list.split(',').map(|name| name.trim().to_lowercase());
        let mut caps: BTreeSet<String> = named.filter(|name| !name.is_empty()).collect();
        if caps.is_empty() {
            caps.extend(Self::USUAL.map(String::from));
        }
        // Everything plays that.
        caps.insert("h264".into());
        Self(caps)
    }

    fn has(&self, name: &str) -> bool {
        self.0.contains(name)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// The file as it is.
    Direct,
    /// Its tracks as they are, packed as MP4: nothing's lost.
    Remux,
    /// What the player can't decode is converted.
    Transcode,
}

fn is_playable_audio(audio: &Stream) -> bool {
    match audio.codec.as_str() {
        "aac" | "opus" => true,
        "mp3" | "vorbis" | "flac" => audio.channels <= 2,
        _ => false,
    }
}

fn format_name(format: &str) -> String {
    let (codec, is_deep) = match format.strip_suffix("-10") {
        Some(codec) => (codec, true),
        None => (format, false),
    };
    let name = match codec {
        "h264" => "H.264".to_owned(),
        "hevc" => "HEVC".to_owned(),
        codec => codec.to_uppercase(),
    };
    format!("{}{name}", if is_deep { "10-bit " } else { "" })
}

/// How a player gets a video, and why. `audio` is which of its audio tracks
/// is wanted.
pub fn decide(probe: &Probe, mode: TranscodeMode, audio: usize, caps: &Caps) -> (Method, String) {
    let because = |method, why: &str| (method, why.to_owned());
    let is_forced = mode == TranscodeMode::Direct;
    if mode == TranscodeMode::Transcode {
        return because(Method::Transcode, "the settings say to always convert");
    }
    if is_forced {
        return because(Method::Direct, "the settings say to never convert");
    }
    let Some(video) = probe.video.first() else {
        return because(Method::Transcode, "it has no video");
    };
    let format = video.format();
    if !caps.has(&format) {
        let why = format!("this device can't play {} video", format_name(&format));
        return (Method::Transcode, why);
    }
    let last = probe.audio.len().saturating_sub(1);
    let wanted = probe.audio.get(audio.min(last));
    if !wanted.is_none_or(is_playable_audio) {
        return because(Method::Transcode, "this device can't play its audio");
    }
    // ffprobe has one name for both.
    let container = &probe.container;
    let is_mkv = container.contains("matroska") && probe.extension != "webm";
    let is_mp4 = ["mp4", "mov"].iter().any(|name| container.contains(name));
    let opens = is_mp4 || container.contains("webm") && (!is_mkv || caps.has("mkv"));
    // Browsers have no choice of tracks: a file with several is packed with
    // the one that's wanted.
    if opens && probe.audio.len() <= 1 {
        return because(Method::Direct, "this device plays it");
    }
    because(Method::Remux, "nothing is lost")
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Video {
    Copied,
    Converted,
    /// By the processor, whatever the settings say.
    ConvertedInSoftware,
}

/// How a video is to be sent, as the player asks for it.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct How {
    pub caps: String,
    /// Which of the audio tracks, from 0.
    pub audio: usize,
    pub method: Option<Method>,
    /// Subtitles to draw on the picture, from 0.
    pub burn: Option<usize>,
    /// Without the computer's own encoder.
    pub software: bool,
    /// The video is converted too, even if the player says it can decode it:
    /// it doesn't always, and copied video only starts at some places.
    pub full: bool,
}

impl How {
    /// How ffmpeg makes what's asked for.
    pub fn plan(
        &self,
        settings: &TranscodeSettings,
        probe: &Probe,
        in_parts: bool,
    ) -> Result<Plan> {
        let caps = Caps::parse(&self.caps);
        let plan = Plan::new(probe, settings, self.method, self.audio, &caps, in_parts);
        let plan = if self.full { plan.converted() } else { plan };
        let plan = match self.burn {
            Some(track) => plan.with_burnt(probe, track)?,
            None => plan,
        };
        Ok(if self.software {
            plan.in_software()
        } else {
            plan
        })
    }
}

/// How ffmpeg makes a video for one player.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    video: Video,
    is_audio_copied: bool,
    /// Which audio track.
    audio: usize,
    /// The subtitles that are drawn on the picture: pictures themselves,
    /// which players don't show.
    burn: Option<usize>,
    has_preroll: bool,
}

impl Plan {
    /// `method` is what the player asks for, if anything: one for which this
    /// can't be right is changed. In parts, only AAC is sure to play.
    pub fn new(
        probe: &Probe,
        settings: &TranscodeSettings,
        method: Option<Method>,
        audio: usize,
        caps: &Caps,
        in_parts: bool,
    ) -> Self {
        let method = method
            .filter(|method| *method != Method::Direct)
            .unwrap_or_else(|| decide(probe, settings.mode, audio, caps).0);
        // What can be decoded is copied, also when the audio can't be.
        let may_copy = settings.mode != TranscodeMode::Transcode;
        let video = match probe.video.first() {
            Some(video) if may_copy && caps.has(&video.format()) => Video::Copied,
            _ => Video::Converted,
        };
        let audio = audio.min(probe.audio.len().saturating_sub(1));
        let is_audio_copied = probe.audio.get(audio).is_none_or(|audio| {
            let plays = audio.codec == "aac" || !in_parts && is_playable_audio(audio);
            // Copied audio starts with the keyframe before a seek: next to
            // converted video, which starts where it's to, it'd be off.
            plays && video == Video::Copied && method != Method::Transcode
        });
        Self {
            video,
            is_audio_copied,
            audio,
            burn: None,
            has_preroll: true,
        }
    }

    /// The same with a track of picture subtitles drawn on the video.
    pub fn with_burnt(self, probe: &Probe, track: usize) -> Result<Self> {
        let is_picture = probe.subtitles.get(track).is_some_and(Stream::is_picture);
        if !is_picture || probe.video.is_empty() {
            return Err(Error::new("These subtitles can't be drawn on the video."));
        }
        let video = match self.video {
            Video::Copied => Video::Converted,
            other => other,
        };
        Ok(Self {
            video,
            is_audio_copied: false,
            burn: Some(track),
            ..self
        })
    }

    /// The same without reading from before its start, which some files
    /// can't take.
    pub fn without_preroll(self) -> Self {
        Self {
            has_preroll: false,
            ..self
        }
    }

    /// The same without the computer's own encoder: the last thing to try
    /// for a player that showed no picture.
    pub fn in_software(self) -> Self {
        Self {
            video: Video::ConvertedInSoftware,
            is_audio_copied: false,
            ..self
        }
    }

    /// The same with the video converted, which starts anywhere.
    pub fn converted(self) -> Self {
        let video = match self.video {
            Video::Copied => Video::Converted,
            other => other,
        };
        Self {
            video,
            is_audio_copied: false,
            ..self
        }
    }

    pub fn copies_video(&self) -> bool {
        self.video == Video::Copied
    }

    pub fn method(&self) -> Method {
        if self.copies_video() && self.is_audio_copied {
            Method::Remux
        } else {
            Method::Transcode
        }
    }

    /// Whether it may come to nothing, for which [`Self::without_preroll`]
    /// is the way out.
    pub(super) fn may_stall(&self, start: f64) -> bool {
        self.burn.is_some() && self.has_preroll && start > 0.0
    }

    /// What it does, for the log.
    pub fn describe(&self) -> String {
        let video = match self.video {
            Video::Copied => "video copied",
            Video::Converted => "video converted",
            Video::ConvertedInSoftware => "video converted in software",
        };
        let subtitles = self.burn.map_or("", |_| ", subtitles drawn on it");
        let audio = if self.is_audio_copied {
            "audio copied"
        } else {
            "audio converted"
        };
        format!("{video}{subtitles}, {audio}")
    }

    /// ffmpeg's arguments up to the kind of output, from `start` seconds.
    pub(super) fn arguments(
        &self,
        settings: &TranscodeSettings,
        probe: &Probe,
        input: &Input,
        start: f64,
    ) -> Vec<String> {
        let mut all: Vec<String> = Vec::new();
        let hardware = settings.hw_accel;
        if self.video == Video::Converted && hardware == HwAccel::Vaapi {
            all.extend(["-vaapi_device".into(), settings.vaapi_node.clone()]);
        }
        let preroll = if self.may_stall(start) {
            start.min(PREROLL)
        } else {
            0.0
        };
        let margin = if self.copies_video() && start > 0.0 {
            SEEK_MARGIN
        } else {
            0.0
        };
        let from = start + margin - preroll;
        if from > 0.0 {
            all.extend(["-ss".into(), format!("{from:.3}")]);
        }
        all.extend(input.arguments());
        if preroll > 0.0 {
            // What was read from before the start isn't kept.
            all.extend(["-ss".into(), format!("{preroll:.3}")]);
        }

        let (filter, codec) = self.encoder(settings);
        match self.burn {
            Some(track) => {
                let size = probe.video.first().map_or((0, 0), |v| (v.width, v.height));
                let fit = match size {
                    (0, _) | (_, 0) => "copy".to_owned(),
                    (width, height) => format!("scale={width}:{height}"),
                };
                let then = if filter.is_empty() { "" } else { "," };
                let graph = format!(
                    "[0:s:{track}]{fit}[s];[0:v:0][s]overlay=eof_action=pass{then}{filter}[out]"
                );
                all.extend(["-filter_complex".into(), graph]);
                all.extend(["-map".into(), "[out]".into()]);
            }
            None => {
                all.extend(["-map".into(), "0:v:0?".into()]);
                if !filter.is_empty() {
                    all.extend(["-vf".into(), filter.into()]);
                }
            }
        }
        if !probe.audio.is_empty() {
            all.extend(["-map".into(), format!("0:a:{}?", self.audio)]);
        }
        all.extend(codec);
        if self.copies_video() && probe.video.first().is_some_and(|v| v.codec == "hevc") {
            // The name Apple's players know it by.
            all.extend(["-tag:v".into(), "hvc1".into()]);
        }
        let audio: &[&str] = if self.is_audio_copied {
            &["-c:a", "copy"]
        } else {
            &["-c:a", "aac", "-ac", "2", "-b:a", "192k"]
        };
        all.extend(audio.iter().map(|a| (*a).to_owned()));
        all.extend(["-sn".into(), "-dn".into()]);
        all
    }

    /// The filter the video needs first, and the arguments of its encoder.
    fn encoder(&self, settings: &TranscodeSettings) -> (&'static str, Vec<String>) {
        let own = |all: &[&str]| all.iter().map(|a| (*a).to_owned()).collect::<Vec<_>>();
        let on_processor = || {
            let mut all = own(&["-c:v", "libx264", "-preset", &settings.preset]);
            all.extend(own(&["-crf", "21", "-pix_fmt", "yuv420p"]));
            all.extend(own(&["-profile:v", "high"]));
            ("", all)
        };
        match (self.video, settings.hw_accel) {
            (Video::Copied, _) => ("", own(&["-c:v", "copy"])),
            // A Raspberry Pi's processor needs all the help it can get.
            (Video::ConvertedInSoftware, HwAccel::V4l2m2m) => (
                "scale='min(1280,iw)':-2,format=yuv420p",
                own(&[
                    "-c:v",
                    "libx264",
                    "-preset",
                    "ultrafast",
                    "-crf",
                    "23",
                    "-profile:v",
                    "high",
                    "-g",
                    "48",
                ]),
            ),
            (Video::ConvertedInSoftware, _) | (_, HwAccel::Off) => on_processor(),
            (_, HwAccel::Vaapi) => (
                "format=nv12,hwupload",
                own(&["-c:v", "h264_vaapi", "-qp", "23"]),
            ),
            (_, HwAccel::Nvenc) => (
                "",
                own(&["-c:v", "h264_nvenc", "-preset", "p4", "-cq", "23"]),
            ),
            (_, HwAccel::Qsv) => ("", own(&["-c:v", "h264_qsv", "-global_quality", "23"])),
            (_, HwAccel::Amf) => (
                "format=nv12",
                own(&[
                    "-c:v", "h264_amf", "-rc", "cqp", "-qp_i", "23", "-qp_p", "23",
                ]),
            ),
            (_, HwAccel::Videotoolbox) => (
                "format=nv12",
                own(&["-c:v", "h264_videotoolbox", "-b:v", "8M"]),
            ),
            (_, HwAccel::V4l2m2m) => (
                "scale='min(1920,iw)':-2,format=yuv420p",
                own(&[
                    "-c:v",
                    "h264_v4l2m2m",
                    "-b:v",
                    "6M",
                    "-maxrate",
                    "8M",
                    "-bufsize",
                    "12M",
                    "-g",
                    "48",
                ]),
            ),
        }
    }

    /// The arguments for an MP4 that's played while it's written.
    pub(super) fn as_stream(&self, settings: &TranscodeSettings) -> Vec<String> {
        let mut flags = "frag_keyframe+empty_moov+default_base_moof".to_owned();
        if self.video == Video::Converted && settings.hw_accel == HwAccel::V4l2m2m {
            // It tells how to decode its video only with the first picture.
            flags.push_str("+delay_moov");
        }
        // Players start once they have a piece, and keyframes can be far
        // apart: a second's worth is enough.
        let pieces = ["-frag_duration", "1000000"];
        let kind = ["-movflags", &flags, "-f", "mp4", "pipe:1"];
        pieces.into_iter().chain(kind).map(String::from).collect()
    }

    /// The arguments for parts and a list of them in the folder `dir`.
    pub(super) fn as_parts(&self, dir: &str) -> Vec<String> {
        let mut all = Vec::new();
        if !self.copies_video() {
            // Each part starts with one, to play without the ones before.
            let every = format!("expr:gte(t,n_forced*{SEGMENT})");
            all.extend(["-force_key_frames".into(), every]);
        }
        let options = [
            ("-f", "hls"),
            ("-hls_time", &SEGMENT.to_string()),
            ("-hls_playlist_type", "event"),
            ("-hls_segment_type", "fmp4"),
            ("-hls_fmp4_init_filename", "init.mp4"),
            ("-hls_segment_filename", &format!("{dir}/seg_%05d.m4s")),
            ("-hls_flags", "independent_segments+temp_file"),
        ];
        let options = options.map(|(name, value)| [name.to_owned(), value.to_owned()]);
        all.extend(options.into_iter().flatten());
        all.push(format!("{dir}/index.m3u8"));
        all
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stream(codec: &str) -> Stream {
        Stream {
            codec: codec.into(),
            channels: 2,
            width: 1920,
            height: 1080,
            ..Stream::default()
        }
    }

    fn file(container: &str, video: &str, audio: &[&str]) -> Probe {
        Probe {
            container: container.into(),
            video: vec![stream(video)],
            audio: audio.iter().map(|a| stream(a)).collect(),
            subtitles: vec![stream("ass"), stream("hdmv_pgs_subtitle")],
            ..Probe::default()
        }
    }

    fn method(probe: &Probe, caps: &str) -> Method {
        decide(probe, TranscodeMode::Auto, 0, &Caps::parse(caps)).0
    }

    const MKV: &str = "matroska,webm";
    const MP4: &str = "mov,mp4,m4a,3gp,3g2,mj2";

    #[test]
    fn plays_directly_what_the_player_can() {
        assert_eq!(method(&file(MP4, "h264", &["aac"]), "h264"), Method::Direct);
        let mkv = file(MKV, "h264", &["opus"]);
        assert_eq!(method(&mkv, "h264,mkv"), Method::Direct);
        assert_eq!(method(&mkv, "h264"), Method::Remux);
        assert_eq!(method(&mkv, ""), Method::Direct);
        let dual = file(MKV, "h264", &["aac", "aac"]);
        assert_eq!(method(&dual, "h264,mkv"), Method::Remux);
        let hevc = file(MP4, "hevc", &["aac"]);
        assert_eq!(method(&hevc, "h264"), Method::Transcode);
        assert_eq!(method(&hevc, "hevc"), Method::Direct);
        let dts = file(MP4, "h264", &["dts"]);
        assert_eq!(method(&dts, "h264"), Method::Transcode);
        let mut surround = file(MP4, "h264", &["flac"]);
        surround.audio[0].channels = 6;
        assert_eq!(method(&surround, "h264"), Method::Transcode);
        let mut deep = file(MP4, "h264", &["aac"]);
        deep.video[0].profile = "High 10".into();
        assert_eq!(method(&deep, "h264"), Method::Transcode);
    }

    #[test]
    fn does_as_the_settings_say() {
        let hevc = file(MKV, "hevc", &["dts"]);
        let caps = Caps::parse("");
        let decided = |probe, mode| decide(probe, mode, 0, &caps).0;
        assert_eq!(decided(&hevc, TranscodeMode::Direct), Method::Direct);
        let mp4 = file(MP4, "h264", &["aac"]);
        assert_eq!(decided(&mp4, TranscodeMode::Transcode), Method::Transcode);
    }

    fn plan(probe: &Probe, method: Option<Method>, caps: &str, in_parts: bool) -> Plan {
        let settings = TranscodeSettings::default();
        Plan::new(probe, &settings, method, 0, &Caps::parse(caps), in_parts)
    }

    fn line(plan: &Plan, probe: &Probe, settings: &TranscodeSettings, start: f64) -> String {
        let input = Input::file("/v.mkv");
        plan.arguments(settings, probe, &input, start).join(" ")
    }

    #[test]
    fn copies_what_it_can() {
        let probe = file(MKV, "hevc", &["opus"]);
        let settings = TranscodeSettings::default();
        let copied = plan(&probe, None, "hevc", false);
        assert_eq!(copied.method(), Method::Remux);
        assert_eq!(
            line(&copied, &probe, &settings, 100.0),
            "-ss 100.400 -i file:/v.mkv -map 0:v:0? -map 0:a:0? -c:v copy -tag:v hvc1 -c:a copy -sn -dn"
        );
        // Only AAC in parts, and only the audio is converted for it.
        let parts = plan(&probe, None, "hevc", true);
        assert!(parts.copies_video() && parts.method() == Method::Transcode);
        let asked = plan(&probe, Some(Method::Transcode), "hevc", false);
        assert!(asked.copies_video() && !asked.is_audio_copied);
        let other = plan(&probe, None, "h264", false);
        assert!(!other.copies_video() && !other.is_audio_copied);
    }

    #[test]
    fn converts_all_when_its_asked_to() {
        let probe = file(MKV, "h264", &["aac"]);
        let mut settings = TranscodeSettings::default();
        let how = |full| How {
            method: Some(Method::Transcode),
            full,
            ..How::default()
        };
        let plan = |how: &How, settings: &_| how.plan(settings, &probe, false).unwrap();
        assert!(plan(&how(false), &settings).copies_video());
        assert!(!plan(&how(true), &settings).copies_video());
        settings.mode = TranscodeMode::Transcode;
        assert!(!plan(&How::default(), &settings).copies_video());
    }

    #[test]
    fn converts_with_what_the_settings_say() {
        let probe = file(MKV, "hevc", &["aac"]);
        let mut settings = TranscodeSettings {
            hw_accel: HwAccel::Vaapi,
            ..TranscodeSettings::default()
        };
        let converted = plan(&probe, None, "h264", false);
        assert_eq!(
            line(&converted, &probe, &settings, 0.0),
            "-vaapi_device /dev/dri/renderD128 -i file:/v.mkv -map 0:v:0? -vf format=nv12,hwupload -map 0:a:0? -c:v h264_vaapi -qp 23 -c:a aac -ac 2 -b:a 192k -sn -dn"
        );
        let software = line(&converted.clone().in_software(), &probe, &settings, 5.0);
        assert!(software.starts_with("-ss 5.000 -i") && software.contains("libx264"));
        settings.hw_accel = HwAccel::V4l2m2m;
        let waits = |plan: &Plan| plan.as_stream(&settings).join(" ").contains("delay_moov");
        assert!(waits(&converted) && !waits(&converted.clone().in_software()));
    }

    #[test]
    fn draws_picture_subtitles() {
        let probe = file(MKV, "h264", &["aac"]);
        let settings = TranscodeSettings::default();
        let copied = plan(&probe, None, "h264", false);
        assert!(copied.clone().with_burnt(&probe, 0).is_err());
        assert!(copied.clone().with_burnt(&probe, 7).is_err());
        let burnt = copied.with_burnt(&probe, 1).unwrap();
        assert_eq!(burnt.method(), Method::Transcode);
        let expected = "-ss 90.000 -i file:/v.mkv -ss 10.000 -filter_complex [0:s:1]scale=1920:1080[s];[0:v:0][s]overlay=eof_action=pass[out] -map [out] -map 0:a:0?";
        assert!(line(&burnt, &probe, &settings, 100.0).starts_with(expected));
        assert!(burnt.may_stall(100.0) && !burnt.may_stall(0.0));
        let plain = burnt.without_preroll();
        assert!(
            line(&plain, &probe, &settings, 100.0)
                .starts_with("-ss 100.000 -i file:/v.mkv -filter")
        );
    }
}
