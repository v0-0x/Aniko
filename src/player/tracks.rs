//! Which audio and subtitle track a file plays with.

mod probe;

use std::sync::Arc;

use rusqlite::params;
use serde::{Deserialize, Serialize};

use super::request::Request;
use crate::anilist::MediaId;
use crate::backend::Backend;
use crate::db::Db;
use crate::history::Source;
use crate::providers::Headers;
use crate::settings::{PlaybackSettings, StreamMode};
use crate::util::{Result, unix_now};

pub use probe::dual_audio;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TrackKind {
    Audio,
    Sub,
    Video,
}

/// A track as mpv describes it.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Track {
    pub id: i64,
    #[serde(rename = "type")]
    pub kind: TrackKind,
    #[serde(default)]
    pub lang: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub codec: String,
    #[serde(default, rename = "demux-channel-count")]
    pub channels: u32,
    #[serde(default)]
    pub forced: bool,
    #[serde(default)]
    pub selected: bool,
}

impl Track {
    /// Its language and title, and for audio what it is.
    pub fn label(&self) -> String {
        let mut parts = vec![language_name(&self.lang).to_owned()];
        parts.push(self.title.trim().to_owned());
        parts.retain(|part| !part.is_empty());
        if parts.is_empty() {
            parts.push(format!("Track {}", self.id));
        }
        if self.kind == TrackKind::Audio {
            if !self.codec.is_empty() {
                parts.push(self.codec.to_uppercase());
            }
            if self.channels > 0 {
                parts.push(format!("{}ch", self.channels));
            }
        }
        parts.join(" · ")
    }

    /// Whether its title has one of these in it.
    fn says(&self, words: &[&str]) -> bool {
        let title = self.title.to_lowercase();
        words.iter().any(|w| title.contains(w))
    }

    /// The same for whole words, as short ones are in others too.
    fn says_word(&self, words: &[&str]) -> bool {
        let title = self.title.to_lowercase();
        let mut said = title.split(|c: char| !c.is_alphanumeric());
        said.any(|word| words.contains(&word))
    }

    fn is_commentary(&self) -> bool {
        self.says(&["commentary"])
    }

    /// Only the text on screen, which goes with a dub.
    fn is_signs(&self) -> bool {
        self.forced || self.says(&["sign", "song", "forced"])
    }

    fn is_english(&self) -> bool {
        let is_named = self.says(&["english", "dub"]) || self.says_word(&["eng"]);
        !self.is_commentary() && (speaks(&self.lang, "eng") || is_named)
    }

    fn is_japanese(&self) -> bool {
        let is_named = self.says(&["japanese"]) || self.says_word(&["jpn", "jap"]);
        !self.is_commentary() && (speaks(&self.lang, "jpn") || is_named)
    }
}

/// What watching with this audio track is, in a file with both English and
/// the original.
pub fn mode_of(tracks: &[Track], audio: i64) -> Option<StreamMode> {
    let audios = || tracks.iter().filter(|t| t.kind == TrackKind::Audio);
    let has_both = audios().any(Track::is_english) && audios().any(|t| !t.is_english());
    let chosen = audios().find(|t| t.id == audio)?;
    has_both.then_some(match chosen.is_english() {
        true => StreamMode::Dub,
        false => StreamMode::Sub,
    })
}

/// Codes and names of the languages releases come in, the first being the one
/// mpv's own lists use.
const LANGUAGES: &[(&str, &[&str])] = &[
    ("Japanese", &["jpn", "ja", "jp", "japanese"]),
    (
        "English",
        &["eng", "en", "en-us", "en-gb", "enus", "english"],
    ),
    (
        "Spanish",
        &["spa", "es", "es-la", "es-419", "es-es", "spanish"],
    ),
    ("French", &["fre", "fra", "fr", "fr-fr", "french"]),
    ("German", &["ger", "deu", "de", "de-de", "german"]),
    ("Italian", &["ita", "it", "it-it", "italian"]),
    ("Portuguese", &["por", "pt", "pt-br", "pt-pt", "portuguese"]),
    ("Russian", &["rus", "ru", "ru-ru", "russian"]),
    (
        "Chinese",
        &[
            "chi", "zho", "zh", "zh-hans", "zh-hant", "zh-cn", "zh-tw", "chinese",
        ],
    ),
    ("Korean", &["kor", "ko", "ko-kr", "korean"]),
    ("Arabic", &["ara", "ar", "ar-sa", "ar-me", "arabic"]),
    ("Dutch", &["dut", "nld", "nl", "dutch"]),
    ("Polish", &["pol", "pl", "polish"]),
    ("Turkish", &["tur", "tr", "turkish"]),
    ("Vietnamese", &["vie", "vi", "vietnamese"]),
    ("Indonesian", &["ind", "id", "indonesian"]),
    ("Thai", &["tha", "th", "thai"]),
    ("Malay", &["may", "msa", "ms", "malay"]),
    ("Hindi", &["hin", "hi", "hindi"]),
    ("Tamil", &["tam", "ta", "tamil"]),
    ("Telugu", &["tel", "te", "telugu"]),
    ("Filipino", &["fil", "tgl", "tl", "filipino"]),
    ("Ukrainian", &["ukr", "uk", "ukrainian"]),
    ("Czech", &["cze", "ces", "cs", "czech"]),
    ("Slovak", &["slo", "slk", "sk", "slovak"]),
    ("Hungarian", &["hun", "hu", "hungarian"]),
    ("Romanian", &["rum", "ron", "ro", "romanian"]),
    ("Bulgarian", &["bul", "bg", "bulgarian"]),
    ("Croatian", &["hrv", "hr", "croatian"]),
    ("Serbian", &["srp", "sr", "serbian"]),
    ("Greek", &["gre", "ell", "el", "greek"]),
    ("Hebrew", &["heb", "he", "hebrew"]),
    ("Persian", &["per", "fas", "fa", "persian"]),
    ("Swedish", &["swe", "sv", "swedish"]),
    ("Norwegian", &["nor", "nob", "no", "nb", "norwegian"]),
    ("Danish", &["dan", "da", "danish"]),
    ("Finnish", &["fin", "fi", "finnish"]),
    ("Catalan", &["cat", "ca", "catalan"]),
];

fn language(code: &str) -> Option<&'static str> {
    let code = code.trim().to_lowercase();
    LANGUAGES
        .iter()
        .find(|(_, codes)| codes.contains(&code.as_str()))
        .map(|(name, _)| *name)
}

pub fn language_name(code: &str) -> &str {
    language(code).unwrap_or(match code.trim() {
        "und" => "",
        other => other,
    })
}

fn speaks(code: &str, wanted: &str) -> bool {
    let (code, wanted) = (code.trim(), wanted.trim());
    !code.is_empty()
        && (code.eq_ignore_ascii_case(wanted)
            || language(code).is_some_and(|l| Some(l) == language(wanted)))
}

/// The tracks picked by hand for an anime, for its next episodes.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TrackPrefs {
    pub audio: Option<Remembered>,
    pub sub: Option<Remembered>,
    pub sub_off: bool,
}

/// A track of one file, to find again in the next.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Remembered {
    lang: String,
    title: String,
    /// Its place among the tracks of its kind, from 1.
    index: usize,
}

impl Remembered {
    fn of(tracks: &[Track], kind: TrackKind, id: i64) -> Option<Self> {
        let of_kind = tracks.iter().filter(|t| t.kind == kind);
        let (index, track) = of_kind.enumerate().find(|(_, t)| t.id == id)?;
        Some(Self {
            lang: track.lang.clone(),
            title: track.title.clone(),
            index: index + 1,
        })
    }

    /// The same track in another file: by both, by title, by language, and
    /// only then by its place.
    fn find(&self, tracks: &[&Track]) -> Option<i64> {
        let same = |a: &str, b: &str| a.trim().eq_ignore_ascii_case(b.trim());
        let named = !self.title.trim().is_empty();
        let described = named || !self.lang.trim().is_empty();
        let find = |f: &dyn Fn(&Track) -> bool| tracks.iter().find(|t| f(t)).map(|t| t.id);
        find(&|t| described && same(&t.lang, &self.lang) && same(&t.title, &self.title))
            .or_else(|| find(&|t| named && same(&t.title, &self.title)))
            .or_else(|| find(&|t| speaks(&t.lang, &self.lang) && !t.is_signs()))
            .or_else(|| find(&|t| speaks(&t.lang, &self.lang)))
            .or_else(|| Some(tracks.get(self.index.checked_sub(1)?)?.id))
    }
}

impl TrackPrefs {
    /// These preferences after `id` was picked; no id is subtitles off.
    pub fn with_choice(mut self, tracks: &[Track], kind: TrackKind, id: Option<i64>) -> Self {
        let chosen = id.and_then(|id| Remembered::of(tracks, kind, id));
        match kind {
            TrackKind::Audio => self.audio = chosen,
            TrackKind::Sub => (self.sub, self.sub_off) = (chosen, id.is_none()),
            TrackKind::Video => {}
        }
        self
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SubChoice {
    Off,
    Track(i64),
}

/// The tracks to switch to; mpv's own choice stands for what's `None`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Choice {
    pub audio: Option<i64>,
    pub sub: Option<SubChoice>,
}

/// The tracks for what's played.
pub fn choose_for(backend: &Backend, request: &Request, tracks: &[Track]) -> Choice {
    let settings = backend.settings();
    let id = request.media.as_ref().map(|media| media.id);
    let prefs = id.filter(|_| settings.playback.remember_tracks);
    let prefs = prefs.map(|id| backend.tracks.get(id)).unwrap_or_default();
    let is_stream = request.source == Source::Online && request.torrent.is_none();
    let mode = if is_stream {
        Some(request.via.mode)
    } else {
        let chosen = id.and_then(|id| backend.tracks.stream_mode(id));
        let is_dub = |mode: &StreamMode| *mode == StreamMode::Dub;
        chosen.or(Some(settings.ani_cli.default_mode).filter(is_dub))
    };
    choose(tracks, &prefs, mode, &settings.playback)
}

/// Picks a file's tracks: the ones remembered for its anime, then those that
/// go with watching it subbed or dubbed if that was chosen, then what the
/// settings prefer. Without any of that, some subtitles are better than none.
fn choose(
    tracks: &[Track],
    prefs: &TrackPrefs,
    mode: Option<StreamMode>,
    settings: &PlaybackSettings,
) -> Choice {
    let of_kind = |kind| tracks.iter().filter(|t| t.kind == kind).collect::<Vec<_>>();
    let (audio, subs) = (of_kind(TrackKind::Audio), of_kind(TrackKind::Sub));
    let by_mode = mode.and_then(|mode| audio_for(&audio, mode).map(|track| (mode, track)));

    let none = TrackPrefs::default();
    let remembered = prefs.audio.as_ref().and_then(|p| p.find(&audio));
    // One picked before a choice it doesn't fit gives way, and the subtitles
    // picked with it.
    let is_outdated = |id| {
        let track = audio.iter().find(|t| t.id == id);
        let (Some((mode, _)), Some(track)) = (by_mode, track) else {
            return false;
        };
        track.is_english() != (mode == StreamMode::Dub)
    };
    let (prefs, remembered) = match remembered {
        Some(id) if is_outdated(id) => (&none, None),
        remembered => (prefs, remembered),
    };

    let preferred_audio = in_language(&audio, &settings.preferred_audio_lang, Track::is_commentary);
    let remembered_sub = if prefs.sub_off {
        Some(SubChoice::Off)
    } else {
        let found = prefs.sub.as_ref().and_then(|p| p.find(&subs));
        found.map(SubChoice::Track)
    };
    let is_dubbed = by_mode.is_some_and(|(mode, _)| mode == StreamMode::Dub);
    let default_sub = if remembered.is_none() && is_dubbed {
        // Only what's written on screen goes with a dub.
        let is_english = |t: &Track| t.lang.is_empty() || t.is_english();
        let signs = subs.iter().find(|t| t.is_signs() && is_english(t));
        Some(signs.map_or(SubChoice::Off, |t| SubChoice::Track(t.id)))
    } else {
        let any = || subs.iter().min_by_key(|t| (!t.selected, t.is_signs()));
        in_language(&subs, &settings.preferred_sub_lang, Track::is_signs)
            .or_else(|| any().map(|t| t.id))
            .map(SubChoice::Track)
    };

    Choice {
        audio: remembered
            .or(by_mode.map(|(_, track)| track))
            .or(preferred_audio),
        sub: remembered_sub.or(default_sub),
    }
}

/// The audio that goes with subs (the original) or with a dub, if there's
/// more than one.
fn audio_for(audio: &[&Track], mode: StreamMode) -> Option<i64> {
    if audio.len() < 2 {
        return None;
    }
    let find = |is_it: &dyn Fn(&Track) -> bool| audio.iter().find(|t| is_it(t)).map(|t| t.id);
    match mode {
        StreamMode::Dub => find(&Track::is_english),
        StreamMode::Sub => {
            find(&Track::is_japanese).or_else(|| find(&|t| !t.is_english() && !t.is_commentary()))
        }
    }
}

/// The first track in the most wanted language (comma-separated), one that
/// isn't `lesser` if there is one.
fn in_language(tracks: &[&Track], wanted: &str, lesser: impl Fn(&Track) -> bool) -> Option<i64> {
    wanted.split(',').find_map(|lang| {
        tracks
            .iter()
            .filter(|t| speaks(&t.lang, lang))
            .min_by_key(|t| lesser(t))
            .map(|t| t.id)
    })
}

pub struct TrackStore {
    db: Arc<Db>,
}

impl TrackStore {
    pub fn new(db: Arc<Db>) -> Self {
        Self { db }
    }

    pub fn get(&self, id: MediaId) -> TrackPrefs {
        let remembered = |lang: String, title: String, index: i64| {
            let index = usize::try_from(index).unwrap_or(0);
            (index > 0 || !lang.is_empty() || !title.is_empty()).then_some(Remembered {
                lang,
                title,
                index,
            })
        };
        self.db
            .conn()
            .query_row(
                "SELECT audio_lang, audio_title, audio_index, sub_lang, sub_title, sub_index, sub_off
                 FROM track_prefs WHERE media_id = ?1",
                [id],
                |r| {
                    Ok(TrackPrefs {
                        audio: remembered(r.get(0)?, r.get(1)?, r.get(2)?),
                        sub: remembered(r.get(3)?, r.get(4)?, r.get(5)?),
                        sub_off: r.get(6)?,
                    })
                },
            )
            .unwrap_or_default()
    }

    /// Whether an anime was last watched online subbed or dubbed, if it was
    /// chosen for it.
    pub fn stream_mode(&self, id: MediaId) -> Option<StreamMode> {
        let mode = self.db.conn().query_row(
            "SELECT stream_mode FROM track_prefs WHERE media_id = ?1",
            [id],
            |r| r.get::<_, String>(0),
        );
        [StreamMode::Sub, StreamMode::Dub]
            .into_iter()
            .find(|m| mode.as_deref() == Ok(m.as_str()))
    }

    pub fn save_stream_mode(&self, id: MediaId, mode: StreamMode) -> Result<()> {
        self.db.conn().execute(
            "INSERT INTO track_prefs(media_id, stream_mode, updated_at) VALUES(?1, ?2, ?3)
             ON CONFLICT(media_id) DO UPDATE SET
                 stream_mode = excluded.stream_mode, updated_at = excluded.updated_at",
            params![id, mode.as_str(), unix_now()],
        )?;
        Ok(())
    }

    pub fn save(&self, id: MediaId, prefs: &TrackPrefs) -> Result<()> {
        let audio = prefs.audio.clone().unwrap_or_default();
        let sub = prefs.sub.clone().unwrap_or_default();
        self.db.conn().execute(
            "INSERT INTO track_prefs(media_id, audio_lang, audio_title, audio_index,
                                     sub_lang, sub_title, sub_index, sub_off, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(media_id) DO UPDATE SET
                 audio_lang = excluded.audio_lang, audio_title = excluded.audio_title,
                 audio_index = excluded.audio_index, sub_lang = excluded.sub_lang,
                 sub_title = excluded.sub_title, sub_index = excluded.sub_index,
                 sub_off = excluded.sub_off, updated_at = excluded.updated_at",
            params![
                id,
                audio.lang,
                audio.title,
                audio.index as i64,
                sub.lang,
                sub.title,
                sub.index as i64,
                prefs.sub_off,
                unix_now(),
            ],
        )?;
        Ok(())
    }
}

/// Where an anime's subtitle delay is kept.
pub fn delay_key(id: MediaId) -> String {
    format!("sub-delay:{id}")
}

/// What mpv tells of a track.
#[derive(Deserialize)]
struct Listed {
    #[serde(flatten)]
    track: Track,
    #[serde(default)]
    external: bool,
    #[serde(default)]
    default: bool,
}

pub(super) fn read_tracks(json: &str) -> Vec<Track> {
    listed(json).into_iter().map(|t| t.track).collect()
}

/// The same while mpv shows no subtitles because it was told to wait: those
/// it would show by itself count as selected.
pub(super) fn read_waiting_tracks(json: &str) -> Vec<Track> {
    let mut all = listed(json);
    let subs = all.iter_mut().filter(|t| t.track.kind == TrackKind::Sub);
    if let Some(shown) = subs.min_by_key(|t| (!t.external, t.track.is_signs(), !t.default)) {
        shown.track.selected = true;
    }
    all.into_iter().map(|t| t.track).collect()
}

fn listed(json: &str) -> Vec<Listed> {
    let mut all: Vec<Listed> = serde_json::from_str(json).unwrap_or_else(|e| {
        crate::log!("tracks: {e}");
        Vec::new()
    });
    for file in all.iter_mut().filter(|t| t.external) {
        // Not every mpv reads it from names like "Show - 01.eng.srt".
        let track = &mut file.track;
        let code = track.title.rsplit('.').nth(1).unwrap_or_default();
        if track.lang.is_empty() && language(code).is_some() {
            track.lang = code.to_owned();
        }
    }
    all
}

/// Headers as mpv's lists are written: with commas between them, and those of
/// their own behind a backslash.
pub(super) fn header_list(headers: &Headers) -> String {
    let fields = headers
        .iter()
        .map(|(name, value)| format!("{name}: {value}").replace(',', "\\,"));
    fields.collect::<Vec<_>>().join(",")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64, kind: TrackKind, lang: &str, title: &str) -> Track {
        Track {
            id,
            kind,
            lang: lang.into(),
            title: title.into(),
            codec: String::new(),
            channels: 0,
            forced: false,
            selected: false,
        }
    }

    #[test]
    fn reads_what_mpv_lists() {
        let own = r#"{"id":1,"type":"sub","lang":"spa"},{"id":2,"type":"sub","lang":"ger","default":true}"#;
        let signs = r#"{"id":3,"type":"sub","title":"Show.signs.ass","external":true}"#;
        let english = r#"{"id":4,"type":"sub","title":"Show - 01.eng.srt","external":true}"#;
        let shown = |json: &str| {
            let tracks = read_waiting_tracks(json);
            tracks.iter().find(|t| t.selected).map(|t| t.id)
        };
        assert_eq!(shown(&format!("[{own}]")), Some(2));
        assert_eq!(shown(&format!("[{own},{signs},{english}]")), Some(4));
        assert_eq!(shown("[]"), None);
        let tracks = read_tracks(&format!("[{own},{signs},{english}]"));
        assert!(tracks.iter().all(|t| !t.selected));
        assert_eq!((&*tracks[2].lang, &*tracks[3].lang), ("", "eng"));
    }

    fn dual_audio() -> Vec<Track> {
        use TrackKind::{Audio, Sub};
        vec![
            track(1, Audio, "eng", "Commentary"),
            track(2, Audio, "en", "Stereo"),
            track(3, Audio, "ja", "Stereo"),
            track(1, Sub, "eng", "Signs & Songs"),
            track(2, Sub, "eng", "Full Subtitles"),
            track(3, Sub, "ger", ""),
        ]
    }

    #[test]
    fn writes_headers_as_mpv_reads_them() {
        let headers = [("Accept", "a,b"), ("Referer", "https://example.com")];
        let headers = headers.map(|(name, value)| (name.to_owned(), value.to_owned()));
        assert_eq!(
            header_list(&headers.into()),
            r"Accept: a\,b,Referer: https://example.com"
        );
    }

    #[test]
    fn follows_the_settings() {
        let settings = PlaybackSettings::default();
        let pick = |mode| choose(&dual_audio(), &TrackPrefs::default(), mode, &settings);
        for mode in [None, Some(StreamMode::Sub)] {
            let sub = pick(mode);
            assert_eq!((sub.audio, sub.sub), (Some(3), Some(SubChoice::Track(2))));
        }
        let dub = pick(Some(StreamMode::Dub));
        assert_eq!((dub.audio, dub.sub), (Some(2), Some(SubChoice::Track(1))));
    }

    #[test]
    fn shows_subtitles_in_whatever_language_there_is() {
        use TrackKind::{Audio, Sub};
        let settings = PlaybackSettings::default();
        let pick = |tracks: &[Track]| choose(tracks, &TrackPrefs::default(), None, &settings).sub;
        let mut tracks = [
            track(1, Audio, "", ""),
            track(1, Sub, "", "Signs"),
            track(2, Sub, "", ""),
            track(3, Sub, "ger", ""),
        ];
        assert_eq!(pick(&tracks), Some(SubChoice::Track(2)));
        tracks[3].selected = true;
        assert_eq!(pick(&tracks), Some(SubChoice::Track(3)));
        assert_eq!(pick(&tracks[..1]), None);
    }

    #[test]
    fn remembers_what_was_picked() {
        use TrackKind::{Audio, Sub};
        let store = TrackStore::new(Arc::new(Db::in_memory()));
        let tracks = dual_audio();
        let prefs = store
            .get(1)
            .with_choice(&tracks, Audio, Some(2))
            .with_choice(&tracks, Sub, Some(3));
        store.save(1, &prefs).unwrap();
        assert_eq!(store.stream_mode(1), None);
        store.save_stream_mode(1, StreamMode::Dub).unwrap();
        assert_eq!(store.stream_mode(1), Some(StreamMode::Dub));
        // The next episode has other ids, and names the language otherwise.
        let next = [
            track(1, Audio, "jpn", ""),
            track(2, Audio, "eng", ""),
            track(1, Sub, "eng", "Full Subtitles"),
            track(2, Sub, "deu", ""),
        ];
        let settings = PlaybackSettings::default();
        let choice = choose(&next, &store.get(1), None, &settings);
        assert_eq!(choice.audio, Some(2));
        assert_eq!(choice.sub, Some(SubChoice::Track(2)));

        let off = store.get(1).with_choice(&next, Sub, None);
        assert_eq!(
            choose(&next, &off, None, &settings).sub,
            Some(SubChoice::Off)
        );
        // Then it's to be watched subbed: the English audio picked before
        // doesn't go with that, nor do its subtitles.
        let sub = choose(&next, &off, Some(StreamMode::Sub), &settings);
        assert_eq!((sub.audio, sub.sub), (Some(1), Some(SubChoice::Track(1))));
        let dub = choose(&next, &off, Some(StreamMode::Dub), &settings);
        assert_eq!((dub.audio, dub.sub), (Some(2), Some(SubChoice::Off)));
    }

    #[test]
    fn tells_a_dub_from_the_original() {
        let tracks = dual_audio();
        assert_eq!(mode_of(&tracks, 2), Some(StreamMode::Dub));
        assert_eq!(mode_of(&tracks, 3), Some(StreamMode::Sub));
        assert_eq!(mode_of(&tracks, 9), None);
        assert_eq!(mode_of(&tracks[2..], 3), None);
        let named = |title| track(1, TrackKind::Audio, "", title);
        assert!(named("ENG 5.1").is_english() && !named("Strength").is_english());
        assert!(named("[JPN] Stereo").is_japanese());
    }

    #[test]
    fn labels_tracks() {
        let label = |lang, title| track(4, TrackKind::Sub, lang, title).label();
        assert_eq!(label("en", "Full"), "English · Full");
        assert_eq!(label("und", ""), "Track 4");
        assert_eq!(label("tlh", ""), "tlh");
        let audio = Track {
            codec: "aac".into(),
            channels: 2,
            ..track(1, TrackKind::Audio, "ja", "")
        };
        assert_eq!(audio.label(), "Japanese · AAC · 2ch");
    }
}
