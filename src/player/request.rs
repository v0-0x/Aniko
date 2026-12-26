//! From what the user wants to watch to something mpv can open.

use std::path::PathBuf;
use std::sync::Arc;

use crate::anicli::Matched;
use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::episodes;
use crate::history::Source;
use crate::library::LocalFile;
use crate::settings::StreamMode;
use crate::util::{Error, Result};

/// What to watch.
#[derive(Debug, Clone, PartialEq)]
pub enum Play {
    /// An episode, from the library if it's there and online otherwise.
    Episode(MediaId, i32),
    Online(MediaId, i32, StreamMode),
    File(PathBuf),
}

/// Something ready to play.
#[derive(Debug, Clone)]
pub struct Request {
    /// `None` for a file that isn't matched to an anime.
    pub media: Option<Arc<Media>>,
    /// 0 when it isn't one of the anime's own episodes.
    pub episode: i32,
    /// The episode's name if it's known, or the file's if it isn't one.
    pub title: String,
    pub source: Source,
    /// A path or an address.
    pub target: String,
    pub referrer: String,
    pub subtitles: String,
    /// Where to start, in seconds.
    pub start: f64,
    /// Asked for the English audio.
    pub dub: bool,
}

impl Request {
    /// The anime and episode the history and the list have to know about.
    pub fn tracked(&self) -> Option<(MediaId, i32)> {
        let media = self.media.as_ref()?;
        (self.episode > 0).then_some((media.id, self.episode))
    }

    /// What comes after it, if that's to be played.
    pub fn next(&self) -> Option<Play> {
        let (id, episode) = self.tracked()?;
        let total = self.media.as_ref()?.total_episodes();
        if total > 0 && episode >= total {
            return None;
        }
        Some(match self.source {
            Source::Local => Play::Episode(id, episode + 1),
            Source::Online if self.dub => Play::Online(id, episode + 1, StreamMode::Dub),
            Source::Online => Play::Online(id, episode + 1, StreamMode::Sub),
        })
    }

    pub fn previous(&self) -> Option<Play> {
        let (id, episode) = self.tracked()?;
        if episode <= 1 {
            return None;
        }
        Some(match self.next() {
            Some(Play::Online(_, _, mode)) => Play::Online(id, episode - 1, mode),
            _ => Play::Episode(id, episode - 1),
        })
    }
}

/// Finds what there is to play. Can take as long as `ani-cli` does.
pub fn prepare(backend: &Backend, play: &Play) -> Result<Request> {
    match play {
        Play::Episode(id, episode) => match backend.files().episode(*id, *episode) {
            Some(file) => Ok(from_file(backend, file)),
            None => from_online(backend, *id, *episode, mode_for(backend, *id)),
        },
        Play::Online(id, episode, mode) => from_online(backend, *id, *episode, *mode),
        Play::File(path) => {
            let files = backend.library.all()?;
            let file = files.into_iter().find(|f| f.path == *path);
            let file = file.unwrap_or_else(|| LocalFile {
                path: path.clone(),
                ..LocalFile::default()
            });
            Ok(from_file(backend, &file))
        }
    }
}

/// Subbed or dubbed: as last chosen for the anime, or as in the settings.
fn mode_for(backend: &Backend, id: MediaId) -> StreamMode {
    backend
        .tracks
        .stream_mode(id)
        .unwrap_or(backend.settings().ani_cli.default_mode)
}

fn from_file(backend: &Backend, file: &LocalFile) -> Request {
    let title = if file.episode > 0 {
        episode_title(backend, file.media_id, file.episode).unwrap_or_default()
    } else {
        file.name()
    };
    Request {
        media: backend.anilist.known_media(file.media_id),
        episode: file.episode,
        title,
        source: Source::Local,
        target: file.path.to_string_lossy().into_owned(),
        referrer: String::new(),
        subtitles: String::new(),
        start: resume_at(backend, file.media_id, file.episode),
        dub: mode_for(backend, file.media_id) == StreamMode::Dub,
    }
}

fn from_online(backend: &Backend, id: MediaId, episode: i32, mode: StreamMode) -> Result<Request> {
    let media = backend.media(id)?;
    let settings = &backend.settings().ani_cli;
    let matched = backend.anicli.find(&backend.db, settings, &media, mode)?;
    let mapping = matched.mapping.ok_or_else(|| {
        Error::new("ani-cli has nothing that's clearly this anime. Pick it under Watch online.")
    })?;
    let stream = backend.anicli.resolve(
        settings,
        &mapping.query,
        mapping.index,
        &episode.to_string(),
        mode,
    )?;
    Ok(Request {
        title: episode_title(backend, id, episode).unwrap_or_default(),
        media: Some(media),
        episode,
        source: Source::Online,
        target: stream.url,
        referrer: stream.referrer,
        subtitles: stream.subtitles,
        start: resume_at(backend, id, episode),
        dub: mode == StreamMode::Dub,
    })
}

fn episode_title(backend: &Backend, id: MediaId, episode: i32) -> Option<String> {
    let episodes = episodes::known(&backend.db, id)?;
    let title = &episodes.get(episode)?.title;
    (!title.is_empty()).then(|| title.clone())
}

fn resume_at(backend: &Backend, id: MediaId, episode: i32) -> f64 {
    if !backend.settings().playback.resume_playback {
        return 0.0;
    }
    let watched = backend.history.of(id);
    watched.get(&episode).map_or(0.0, |w| w.resume_at())
}

/// What `ani-cli` has of an anime.
pub struct Online {
    pub mode: StreamMode,
    pub matched: Matched,
    /// The numbers of the matched result's episodes.
    pub episodes: Vec<i32>,
}

/// Looks an anime up online, subbed or dubbed as last chosen.
pub fn online_episodes(
    backend: &Backend,
    media: &Media,
    mode: Option<StreamMode>,
) -> Result<Online> {
    let mode = mode.unwrap_or_else(|| mode_for(backend, media.id));
    let settings = &backend.settings().ani_cli;
    let matched = backend.anicli.find(&backend.db, settings, media, mode)?;
    let episodes = match &matched.mapping {
        Some(m) => backend
            .anicli
            .episodes(settings, &m.query, m.index, mode)?
            .iter()
            .filter_map(|e| e.parse().ok())
            .collect(),
        None => Vec::new(),
    };
    Ok(Online {
        mode,
        matched,
        episodes,
    })
}
