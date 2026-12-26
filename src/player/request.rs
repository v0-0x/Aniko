//! From what the user wants to watch to something mpv can open.

use std::path::PathBuf;
use std::sync::Arc;

use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::episodes;
use crate::history::Source;
use crate::library::LocalFile;
use crate::online::{self, Stream, Via};
use crate::util::Result;

/// What to watch.
#[derive(Debug, Clone, PartialEq)]
pub enum Play {
    /// An episode, from the library if it's there and online otherwise.
    Episode(MediaId, i32),
    Online(MediaId, i32, Via),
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
    /// Its address may be a file's path.
    pub stream: Stream,
    /// Where to start, in seconds.
    pub start: f64,
    /// Where it's from online, and the language it was asked for in.
    pub via: Via,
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
            Source::Online => Play::Online(id, episode + 1, self.via.clone()),
        })
    }

    pub fn previous(&self) -> Option<Play> {
        let (id, episode) = self.tracked()?;
        if episode <= 1 {
            return None;
        }
        Some(match self.source {
            Source::Local => Play::Episode(id, episode - 1),
            Source::Online => Play::Online(id, episode - 1, self.via.clone()),
        })
    }
}

/// Finds what there is to play. Can take as long as `ani-cli` does.
pub fn prepare(backend: &Backend, play: &Play) -> Result<Request> {
    match play {
        Play::Episode(id, episode) => match backend.files().episode(*id, *episode) {
            Some(file) => Ok(from_file(backend, file)),
            None => from_online(backend, *id, *episode, online::via_for(backend, *id)),
        },
        Play::Online(id, episode, via) => from_online(backend, *id, *episode, via.clone()),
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
        stream: Stream {
            url: file.path.to_string_lossy().into_owned(),
            ..Stream::default()
        },
        start: resume_at(backend, file.media_id, file.episode),
        via: online::via_for(backend, file.media_id),
    }
}

fn from_online(backend: &Backend, id: MediaId, episode: i32, via: Via) -> Result<Request> {
    let media = backend.media(id)?;
    let quality = &backend.settings().ani_cli.quality;
    let (stream, mode) = online::stream(backend, &media, episode, &via, quality)?;
    Ok(Request {
        title: episode_title(backend, id, episode).unwrap_or_default(),
        media: Some(media),
        episode,
        source: Source::Online,
        stream,
        start: resume_at(backend, id, episode),
        via: Via { mode, ..via },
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
