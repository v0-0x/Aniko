//! Which audio and subtitle track a file plays with.

mod probe;

use std::sync::Arc;

use rusqlite::params;
use serde::{Deserialize, Serialize};

use crate::anilist::MediaId;
use crate::db::Db;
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
    #[serde(default)]
    pub forced: bool,
    #[serde(default)]
    pub selected: bool,
}

impl Track {
    pub fn label(&self) -> String {
        let language = language_name(&self.lang);
        match (language, self.title.trim()) {
            ("", "") => format!("Track {}", self.id),
            ("", title) => title.to_owned(),
            (language, "") => language.to_owned(),
            (language, title) => format!("{language} · {title}"),
        }
    }

    fn has_word(&self, words: &[&str]) -> bool {
        let title = self.title.to_lowercase();
        words.iter().any(|w| title.contains(w))
    }

    fn is_commentary(&self) -> bool {
        self.has_word(&["commentary"])
    }

    /// Only the text on screen, which goes with a dub.
    fn is_signs(&self) -> bool {
        self.forced || self.has_word(&["sign", "song", "forced"])
    }

    fn is_english(&self) -> bool {
        !self.is_commentary() && (speaks(&self.lang, "eng") || self.has_word(&["english", "dub"]))
    }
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
];

fn language(code: &str) -> Option<&'static str> {
    let code = code.trim().to_lowercase();
    LANGUAGES
        .iter()
        .find(|(_, codes)| codes.contains(&code.as_str()))
        .map(|(name, _)| *name)
}

fn language_name(code: &str) -> &str {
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

/// Picks a file's tracks: the ones remembered for its anime, then what the
/// settings prefer. `dub` asks for the English audio of dual-audio files.
pub fn choose(
    tracks: &[Track],
    prefs: &TrackPrefs,
    dub: bool,
    settings: &PlaybackSettings,
) -> Choice {
    let of_kind = |kind| tracks.iter().filter(|t| t.kind == kind).collect::<Vec<_>>();
    let (audio, subs) = (of_kind(TrackKind::Audio), of_kind(TrackKind::Sub));

    let remembered_audio = prefs.audio.as_ref().and_then(|p| p.find(&audio));
    let dubbed = (dub && audio.len() > 1)
        .then(|| audio.iter().find(|t| t.is_english()).map(|t| t.id))
        .flatten();
    let preferred_audio = in_language(&audio, &settings.preferred_audio_lang, Track::is_commentary);

    let remembered_sub = if prefs.sub_off {
        Some(SubChoice::Off)
    } else {
        let found = prefs.sub.as_ref().and_then(|p| p.find(&subs));
        found.map(SubChoice::Track)
    };
    let default_sub = if remembered_audio.is_none() && dubbed.is_some() {
        // Only what's written on screen goes with a dub.
        let signs = subs
            .iter()
            .find(|t| t.is_signs() && (t.lang.is_empty() || speaks(&t.lang, "eng")));
        Some(signs.map_or(SubChoice::Off, |t| SubChoice::Track(t.id)))
    } else {
        in_language(&subs, &settings.preferred_sub_lang, Track::is_signs).map(SubChoice::Track)
    };

    Choice {
        audio: remembered_audio.or(dubbed).or(preferred_audio),
        sub: remembered_sub.or(default_sub),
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
            forced: false,
            selected: false,
        }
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
    fn follows_the_settings() {
        let settings = PlaybackSettings::default();
        let pick = |dub| choose(&dual_audio(), &TrackPrefs::default(), dub, &settings);
        let sub = pick(false);
        assert_eq!((sub.audio, sub.sub), (Some(3), Some(SubChoice::Track(2))));
        let dub = pick(true);
        assert_eq!((dub.audio, dub.sub), (Some(2), Some(SubChoice::Track(1))));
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
        let choice = choose(&next, &store.get(1), false, &settings);
        assert_eq!(choice.audio, Some(2));
        assert_eq!(choice.sub, Some(SubChoice::Track(2)));

        let off = store.get(1).with_choice(&next, Sub, None);
        assert_eq!(
            choose(&next, &off, false, &settings).sub,
            Some(SubChoice::Off)
        );
    }

    #[test]
    fn labels_tracks() {
        let label = |lang, title| track(4, TrackKind::Sub, lang, title).label();
        assert_eq!(label("en", "Full"), "English · Full");
        assert_eq!(label("und", ""), "Track 4");
        assert_eq!(label("tlh", ""), "tlh");
    }
}
