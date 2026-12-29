//! From what the user wants to watch to something mpv can open.

use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::anilist::{Media, MediaId};
use crate::backend::Backend;
use crate::episodes;
use crate::filler;
use crate::history::Source;
use crate::library::{Host, LocalFile};
use crate::online::{self, Stream, Via};
use crate::playlists::Playlist;
use crate::providers::TorrentResult;
use crate::settings::{PlaybackSettings, Screen};
use crate::share::Playable;
use crate::torrents;
use crate::torrents::stream::{Streamer, Wanted};
use crate::util::text::{first_non_empty, folded};
use crate::util::{Error, Result, files, unix_now};

/// What to watch.
#[derive(Debug, Clone, PartialEq)]
pub enum Play {
    /// An episode, from the library if it's there and online otherwise.
    Episode(MediaId, i32),
    Online(MediaId, i32, Via),
    Torrent(MediaId, i32, Box<TorrentPlay>),
    File(PathBuf),
    /// An item of a playlist, and then those after it.
    Listed(Arc<Playlist>, usize),
    /// Another way than it usually would.
    Once(Box<Play>, Once),
}

impl Play {
    /// The same, however it plays only this time.
    pub fn usual(&self) -> &Self {
        match self {
            Self::Once(play, _) => play.usual(),
            play => play,
        }
    }

    /// The anime and episode it names.
    pub fn episode(&self) -> Option<(MediaId, i32)> {
        match self.usual() {
            Self::Episode(id, episode)
            | Self::Online(id, episode, _)
            | Self::Torrent(id, episode, _) => Some((*id, *episode)),
            _ => None,
        }
    }
}

/// How something plays only this time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Once {
    /// Not from where it was left.
    FromStart,
    /// In the player that isn't the one in the settings.
    Elsewhere,
}

/// A torrent to play while it downloads.
#[derive(Debug, Clone, PartialEq)]
pub struct TorrentPlay {
    pub result: TorrentResult,
    /// The episodes in it, once that's known.
    pub episodes: Vec<i32>,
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
    /// Everything it can be watched from online, that stream among it.
    pub sources: Vec<Stream>,
    /// More subtitles, from files that mpv doesn't find by itself.
    pub subtitles: Vec<PathBuf>,
    /// Where to start, in seconds.
    pub start: f64,
    /// Where it's from online, and the language it was asked for in.
    pub via: Via,
    /// The torrent it's played from.
    pub torrent: Option<TorrentPlay>,
    pub previous: Option<Play>,
    pub next: Option<Next>,
    /// In the player that isn't the one in the settings.
    pub is_elsewhere: bool,
}

/// What plays after something.
#[derive(Debug, Clone)]
pub struct Next {
    pub play: Play,
    pub title: String,
    pub detail: String,
    pub image: String,
}

impl Request {
    /// The anime and episode the history and the list have to know about.
    pub fn tracked(&self) -> Option<(MediaId, i32)> {
        let media = self.media.as_ref()?;
        (self.episode > 0).then_some((media.id, self.episode))
    }

    /// Whether the user wants it in an mpv of its own.
    pub fn plays_outside(&self, settings: &PlaybackSettings) -> bool {
        let screen = match self.source {
            Source::Local => settings.screen,
            Source::Online => settings.stream_screen,
        };
        (screen == Screen::Mpv) != self.is_elsewhere
    }

    /// It's another computer's file, so the connection to it can be lost.
    pub fn is_shared(&self) -> bool {
        (self.source == Source::Local || self.torrent.is_some()) && !self.stream.headers.is_empty()
    }

    /// It's a file on this computer: nothing about it gets better by itself.
    pub fn is_here(&self) -> bool {
        self.source == Source::Local && !self.is_shared()
    }

    /// The source after the one that plays.
    pub fn next_source(&self) -> Option<&Stream> {
        let at = self.sources.iter().position(|s| *s == self.stream)?;
        self.sources.get(at + 1)
    }

    /// The addresses of the subtitles that aren't in the video's own file.
    pub fn other_subtitles(&self) -> impl Iterator<Item = Cow<'_, str>> {
        let streamed = Some(Cow::from(&self.stream.subtitles));
        let files = self.subtitles.iter().map(|file| file.to_string_lossy());
        streamed.into_iter().filter(|s| !s.is_empty()).chain(files)
    }

    /// The same from another source, or from another time.
    pub fn at(&self, stream: Stream, start: f64) -> Self {
        Self {
            stream,
            start,
            ..self.clone()
        }
    }

    /// Another episode, from where this one is.
    pub fn other(&self, id: MediaId, episode: i32) -> Play {
        match (&self.torrent, self.source) {
            (Some(torrent), _) if torrent.episodes.contains(&episode) => {
                Play::Torrent(id, episode, Box::new(torrent.clone()))
            }
            (None, Source::Online) => Play::Online(id, episode, self.via.clone()),
            _ => Play::Episode(id, episode),
        }
    }
}

impl Next {
    /// Whether it starts once what's playing is over: a playlist always goes
    /// on.
    pub fn starts_by_itself(&self, settings: &PlaybackSettings) -> bool {
        settings.auto_play_next || matches!(self.play, Play::Listed(..))
    }
}

/// Finds what there is to play. Can take as long as `ani-cli` does.
pub fn prepare(backend: &Backend, play: &Play) -> Result<Request> {
    let mut request = find(backend, play)?;
    if let Some(media) = &request.media
        && let Some(reason) = backend.sharing.refusal(backend, media.id)
    {
        return Err(Error(reason.message()));
    }
    #[cfg(not(target_os = "android"))]
    if let Some((id, episode)) = request.tracked() {
        request
            .subtitles
            .extend(crate::subtitles::kept(id, episode));
    }
    if let Play::Listed(list, index) = play.usual() {
        let at = |index| Play::Listed(Arc::clone(list), index);
        request.previous = index.checked_sub(1).map(at);
        request.next = list.items.get(index + 1).map(|item| Next {
            play: at(index + 1),
            title: item.title.clone(),
            detail: format!("Episode {}", item.episode),
            image: item.image.clone(),
        });
    } else if let Some((id, episode)) = request.tracked() {
        request.previous = (episode > 1).then(|| request.other(id, episode - 1));
        request.next = next_episode(backend, &request, id, episode);
    }
    Ok(request)
}

fn find(backend: &Backend, play: &Play) -> Result<Request> {
    match play {
        Play::Once(play, once) => {
            let mut request = find(backend, play)?;
            match once {
                Once::FromStart => request.start = 0.0,
                Once::Elsewhere => request.is_elsewhere = true,
            }
            Ok(request)
        }
        Play::Episode(id, episode) => match backend.files().episode(*id, *episode) {
            Some(file) => from_file(backend, file),
            None => from_online(backend, *id, *episode, online::via_for(backend, *id)),
        },
        Play::Online(id, episode, via) => from_online(backend, *id, *episode, via.clone()),
        Play::Torrent(id, episode, torrent) => from_torrent(backend, *id, *episode, torrent),
        Play::File(path) => {
            let mut files = backend.library.all()?;
            files.extend(backend.files_of_others());
            let known = files.iter().position(|f| f.path == *path);
            // Others may write its path otherwise.
            let known = known.or_else(|| files.iter().position(|f| is_same(f, path)));
            let file = known.map(|index| files.swap_remove(index));
            let file = file.unwrap_or_else(|| LocalFile {
                path: path.clone(),
                ..LocalFile::default()
            });
            from_file(backend, &file)
        }
        Play::Listed(list, index) => match list.items.get(*index) {
            Some(item) => find(backend, &item.to_play()),
            None => Err(Error::new("The playlist has nothing there.")),
        },
    }
}

fn next_episode(backend: &Backend, request: &Request, id: MediaId, episode: i32) -> Option<Next> {
    let total = request.media.as_ref()?.total_episodes();
    let mut next = episode + 1;
    if backend.settings().playback.skip_filler {
        let filler = filler::known(&backend.db, id);
        while filler.filler.contains(&next) {
            next += 1;
        }
    }
    if total > 0 && next > total {
        return None;
    }
    let play = request.other(id, next);
    let is_here =
        || matches!(play, Play::Torrent(..)) || backend.files().episode(id, next).is_some();
    if !is_out(request.media.as_ref()?, next, unix_now()) && !is_here() {
        return None;
    }
    let episodes = episodes::known(&backend.db, id);
    let info = episodes.as_ref().and_then(|e| e.get(next));
    let number = format!("Episode {next}");
    let name = info.map_or("", |i| &i.title);
    let skipped = (next > episode + 1).then_some("Filler skipped");
    let number_too = (!name.is_empty()).then_some(number.as_str());
    let detail: Vec<_> = number_too.into_iter().chain(skipped).collect();
    Some(Next {
        play,
        title: first_non_empty([name, &number]).to_owned(),
        detail: detail.join(" · "),
        image: info.map_or_else(String::new, |i| i.image.clone()),
    })
}

/// Whether an episode was shown by `now`, as far as that's known: what's known
/// of the anime may be some days old, and more be out since.
fn is_out(media: &Media, episode: i32, now: i64) -> bool {
    let next = media.next_airing_episode.as_ref();
    next.is_none_or(|next| episode < next.episode || next.airing_at <= now)
}

/// Whether it's that file, whatever its path is like. Only looks at the disk
/// for one with the same name.
fn is_same(file: &LocalFile, path: &Path) -> bool {
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    file.host.is_none() && folded(&file.name()) == folded(&name) && files::is_same(&file.path, path)
}

fn from_file(backend: &Backend, file: &LocalFile) -> Result<Request> {
    let title = if file.episode > 0 {
        episode_title(backend, file.media_id, file.episode).unwrap_or_default()
    } else {
        file.name()
    };
    let here = file.saved.as_ref().unwrap_or(&file.path);
    let playable = if Host::parse(here).is_some() {
        backend.sharing.playable(backend, here)?
    } else {
        Playable {
            stream: Stream {
                url: here.to_string_lossy().into_owned(),
                ..Stream::default()
            },
            subtitles: Vec::new(),
        }
    };
    Ok(Request {
        media: backend.anilist.known_media(file.media_id),
        episode: file.episode,
        title,
        source: Source::Local,
        stream: playable.stream,
        sources: Vec::new(),
        subtitles: playable.subtitles,
        start: resume_at(backend, file.media_id, file.episode),
        via: online::via_for(backend, file.media_id),
        torrent: None,
        previous: None,
        next: None,
        is_elsewhere: false,
    })
}

fn from_online(backend: &Backend, id: MediaId, episode: i32, via: Via) -> Result<Request> {
    if !backend.settings().online_stream.enabled {
        return Err(Error::new(
            "It isn't in your library, and watching online is off in Settings.",
        ));
    }
    let media = backend.media(id)?;
    let quality = &backend.settings().ani_cli.quality;
    let (sources, mode) = online::streams(backend, &media, episode, &via, quality)?;
    Ok(Request {
        title: episode_title(backend, id, episode).unwrap_or_default(),
        media: Some(media),
        episode,
        source: Source::Online,
        stream: sources.first().cloned().unwrap_or_default(),
        sources,
        subtitles: Vec::new(),
        start: resume_at(backend, id, episode),
        via: Via { mode, ..via },
        torrent: None,
        previous: None,
        next: None,
        is_elsewhere: false,
    })
}

fn from_torrent(
    backend: &Backend,
    id: MediaId,
    episode: i32,
    torrent: &TorrentPlay,
) -> Result<Request> {
    if backend.sharing.controls().is_some() {
        return Err(Error::new(
            "Parental controls are on: nobody knows what's in a torrent, so none is played here.",
        ));
    }
    let media = backend.media(id)?;
    let magnet = || torrents::magnet(backend, &torrent.result);
    let (stream, episodes) = if Streamer::IS_HERE {
        // Its page has the seasons before it, too.
        let details = backend.anilist.known_details(id);
        let wanted = Wanted::of(details.as_ref().unwrap_or(&media), episode);
        let opened = backend.torrents.streamer.open(magnet, &wanted)?;
        let stream = Stream {
            url: opened.url,
            ..Stream::default()
        };
        (stream, opened.episodes)
    } else {
        let there = backend
            .sharing
            .play_torrent_there(backend, &magnet()?, episode)?;
        (there.stream, torrent.episodes.clone())
    };
    Ok(Request {
        title: episode_title(backend, id, episode).unwrap_or_default(),
        media: Some(media),
        episode,
        source: Source::Online,
        stream,
        sources: Vec::new(),
        subtitles: Vec::new(),
        start: resume_at(backend, id, episode),
        via: online::via_for(backend, id),
        torrent: Some(TorrentPlay {
            episodes,
            ..torrent.clone()
        }),
        previous: None,
        next: None,
        is_elsewhere: false,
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::anilist::AiringEpisode;

    #[test]
    fn knows_what_is_out() {
        let mut media = Media {
            episodes: Some(12),
            ..Media::default()
        };
        assert!(is_out(&media, 12, 1000));
        media.next_airing_episode = Some(AiringEpisode {
            airing_at: 2000,
            episode: 6,
            media: None,
        });
        assert!(is_out(&media, 5, 1000));
        assert!(!is_out(&media, 6, 1000));
        assert!(!is_out(&media, 7, 1000));
        // Nobody asked AniList since.
        assert!(is_out(&media, 6, 2000));
        assert!(is_out(&media, 7, 900_000));
    }
}
