//! Episodes being saved to the library, a couple at a time.

mod fetch;
mod queue;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::{fs, thread};

use self::fetch::fetch;
use self::queue::Run;
pub use self::queue::{Download, Downloads, Status};
use crate::anilist::{Media, MediaId, MediaKind};
use crate::backend::{Backend, Notice, NoticeKind};
use crate::library::{Index, Kind, LocalFile, identity};
use crate::notifications::{self, News, Topic};
use crate::online::{self, Stream, Via};
use crate::settings::{LibrarySettings, StreamMode};
use crate::share::EpisodesWish;
use crate::util::format::count;
use crate::util::text::file_name;
use crate::util::{Error, Result, http};

/// How many are downloaded at once.
const AT_ONCE: usize = 2;

/// Downloads what's in the queue, for as long as the app runs.
pub fn start(backend: &Arc<Backend>) {
    for number in 1..=AT_ONCE {
        // The queue is the backend's: a strong link would keep both.
        let backend = Arc::downgrade(backend);
        let name = format!("download-{number}");
        let work = move || {
            while let Some(run) = next(&backend) {
                let Some(backend) = backend.upgrade() else {
                    return;
                };
                finish(&backend, &run, download(&backend, &run));
            }
        };
        if let Err(e) = thread::Builder::new().name(name).spawn(work) {
            crate::log!("downloads: {e}");
        }
    }
}

fn next(backend: &Weak<Backend>) -> Option<Run> {
    let downloads = Arc::clone(&backend.upgrade()?.downloads);
    downloads.next()
}

fn finish(backend: &Arc<Backend>, run: &Run, result: Result<PathBuf>) {
    let Some(download) = backend.downloads.finish(run, result) else {
        return;
    };
    let (title, episode) = (&download.title, download.episode);
    let is_done = download.status == Status::Completed;
    let text = if is_done {
        format!("Episode {episode} is downloaded")
    } else {
        format!("Episode {episode}: {}", download.error)
    };
    let news = News {
        title: title.clone(),
        text,
        image: download.image.clone(),
        media: Some((MediaKind::Anime, download.media_id)),
        topic: if is_done {
            Topic::Downloaded
        } else {
            Topic::DownloadFailed
        },
        ..News::default()
    };
    notifications::record(backend, news, backend.settings().notify.downloads);
    if is_done {
        let text = format!("Downloaded {title}, episode {episode}");
        backend.notify(NoticeKind::Success, text);
    } else {
        let text = format!("{title}, episode {episode}: {}", download.error);
        backend.tell_of(Notice::new(NoticeKind::Error, text));
    }
}

/// Has episodes of an anime downloaded, all from the same place: here, or on
/// the computer that downloads go to.
pub fn queue(
    backend: &Backend,
    media: &Media,
    via: &Via,
    episodes: &[i32],
    quality: &str,
) -> Result<()> {
    let Some(host) = backend.sharing.download_host(backend)? else {
        return queue_here(backend, media, via, episodes, quality);
    };
    let wish = EpisodesWish {
        provider: via.provider.clone(),
        media_id: media.id,
        episodes: episodes.iter().copied().map(f64::from).collect(),
        dub: via.mode == StreamMode::Dub,
        quality: quality.to_owned(),
    };
    backend.sharing.send_episodes(backend, &host, &wish)?;
    let what = count(episodes.len(), "episode");
    let text = format!("{} downloads {what}", host.name);
    backend.notify(NoticeKind::Success, text);
    Ok(())
}

/// Puts episodes in this computer's queue.
pub fn queue_here(
    backend: &Backend,
    media: &Media,
    via: &Via,
    episodes: &[i32],
    quality: &str,
) -> Result<()> {
    if folder_for_stream(backend, media.id, "").is_none() {
        return Err(Error::new(
            "Add a folder under Settings › Library first: downloads go there.",
        ));
    }
    let title = media.title(backend.settings().ui.title_language);
    for episode in episodes {
        backend.downloads.add(Download {
            media_id: media.id,
            episode: *episode,
            title: title.to_owned(),
            image: media.cover().to_owned(),
            mode: via.mode,
            provider: via.provider.clone(),
            quality: quality.to_owned(),
            ..Download::default()
        })?;
    }
    Ok(())
}

fn download(backend: &Arc<Backend>, run: &Run) -> Result<PathBuf> {
    let Download {
        media_id,
        episode,
        mode,
        ..
    } = run.download;
    backend
        .downloads
        .update(run, |d| d.status = Status::Resolving);
    let media = backend.media(media_id)?;
    let via = Via {
        provider: run.download.provider.clone(),
        mode,
    };
    let quality = &run.download.quality;
    let (streams, mode) = online::streams(backend, &media, episode, &via, quality)?;
    let nothing = || Error::new("There's no stream of it.");
    let stream = streams.into_iter().next().ok_or_else(nothing)?;
    if run.is_stopped() {
        return Err(Error::new("Canceled"));
    }

    let dir = folder_for_stream(backend, media_id, &run.download.title)
        .ok_or_else(|| Error::new("There's no library folder to download to."))?;
    let title = &run.download.title;
    let tag = mode.as_str().to_uppercase();
    let name = file_name(&format!("{title} - {episode:02} [{tag}]"));
    // In a hidden folder next to where it goes, which scans skip: one that
    // fails leaves nothing behind.
    let work = WorkFolder::create(dir.join(format!(".sabiko-download-{}", run.download.id)))?;
    backend.downloads.update(run, |d| {
        d.status = Status::Downloading;
        d.mode = mode;
    });
    let subtitles = fetch_subtitles(&stream, &work.0, &name);
    let video = work.0.join(format!("{name}.mp4"));
    let downloader = backend.settings().ani_cli.downloader;
    fetch(&backend.downloads, run, downloader, &stream, &video)?;
    if !video.is_file() {
        return Err(Error::new("The download ended without a video."));
    }

    let saved = dir.join(format!("{name}.mp4"));
    fs::rename(&video, &saved)?;
    if let Some(subtitles) = subtitles {
        fs::rename(work.0.join(&subtitles), dir.join(&subtitles))?;
    }
    if is_in_library(&backend.settings().library, &saved) {
        add_to_library(backend, &saved, media_id, episode)?;
    }
    Ok(saved)
}

/// A folder that goes when it's done with.
struct WorkFolder(PathBuf);

impl WorkFolder {
    fn create(path: PathBuf) -> Result<Self> {
        // One left behind by a crash.
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path)?;
        Ok(Self(path))
    }
}

impl Drop for WorkFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Saves a stream's subtitles, and returns the file's name. The video is
/// worth having without them, so failing is no reason to stop.
fn fetch_subtitles(stream: &Stream, dir: &Path, name: &str) -> Option<String> {
    if stream.subtitles.is_empty() {
        return None;
    }
    let path = stream.subtitles.split(['?', '#']).next()?;
    let extension = path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_lowercase())
        .filter(|e| ["vtt", "srt", "ass", "ssa"].contains(&e.as_str()))
        .unwrap_or_else(|| "vtt".into());
    let referrer = [("Referer", stream.referrer.as_str())];
    let subtitles = http::get_bytes_with(&stream.subtitles, referrer).ok()?;
    let file = format!("{name}.eng.{extension}");
    fs::write(dir.join(&file), subtitles).ok()?;
    Some(file)
}

/// Shows up in the library at once, without waiting for a scan.
fn add_to_library(backend: &Backend, path: &Path, id: MediaId, episode: i32) -> Result<()> {
    let folders = &backend.settings().library.folders;
    let file = LocalFile::found(path.to_owned(), identity(&fs::metadata(path)?), folders);
    let file = LocalFile {
        kind: Kind::Main,
        ..file.matched(id, episode)
    };
    backend.save_files(&[file])
}

fn is_in_library(library: &LibrarySettings, path: &Path) -> bool {
    !library.off && library.folders.iter().any(|dir| path.starts_with(dir))
}

/// The same for streams, which can have a folder of their own.
fn folder_for_stream(backend: &Backend, id: MediaId, title: &str) -> Option<PathBuf> {
    let chosen = &backend.settings().ani_cli.download_dir;
    if chosen.as_os_str().is_empty() {
        folder_for(backend, id, title)
    } else {
        Some(chosen.join(folder_name(id, title)))
    }
}

fn folder_name(id: MediaId, title: &str) -> String {
    match title.trim() {
        "" => format!("AniList {id}"),
        title => file_name(title),
    }
}

/// Where an anime's new episodes go: with those that are here already, or a
/// folder of its own, but never loose in the library's folder. `None` without
/// a library folder.
pub fn folder_for(backend: &Backend, id: MediaId, title: &str) -> Option<PathBuf> {
    let settings = backend.settings();
    let new = download_dir(&settings.library)?;
    let own = own_folder(&backend.files(), id, &settings.library.folders);
    let own = own.filter(|dir| dir.is_dir());
    Some(own.unwrap_or_else(|| new.join(folder_name(id, title))))
}

/// The library folder that new anime go to.
pub fn download_dir(settings: &LibrarySettings) -> Option<PathBuf> {
    if settings.off {
        return None;
    }
    let chosen = Some(&settings.download_dir).filter(|dir| settings.folders.contains(dir));
    chosen.or(settings.folders.first()).cloned()
}

/// The folder most of an anime's files are in, below the library's.
fn own_folder(files: &Index, id: MediaId, library: &[PathBuf]) -> Option<PathBuf> {
    let is_below = |dir: &Path| library.iter().any(|l| dir != l && dir.starts_with(l));
    let mut dirs: Vec<(usize, PathBuf)> = Vec::new();
    for dir in files.own(id).map(LocalFile::dir) {
        match dirs.iter_mut().find(|(_, d)| *d == dir) {
            Some((n, _)) => *n += 1,
            None if is_below(&dir) => dirs.push((1, dir)),
            None => {}
        }
    }
    dirs.into_iter().max_by_key(|(n, _)| *n).map(|(_, dir)| dir)
}

/// The qualities to choose from, as ani-cli calls them, and their names.
pub const QUALITIES: [(&str, &str); 5] = [
    ("best", "Best available"),
    ("1080", "1080p"),
    ("720", "720p"),
    ("480", "480p"),
    ("worst", "Smallest"),
];

/// How a download's language is shown.
pub fn mode_name(mode: StreamMode) -> &'static str {
    match mode {
        StreamMode::Sub => "Subtitled",
        StreamMode::Dub => "Dubbed",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn puts_episodes_with_the_others() {
        let file = |path: &str| LocalFile {
            path: path.into(),
            media_id: 1,
            ..LocalFile::default()
        };
        let index = Index::new([
            file("/anime/loose.mkv"),
            file("/anime/loose 2.mkv"),
            file("/anime/Show/1.mkv"),
            file("/anime/Show/Season 1/2.mkv"),
            file("/anime/Show/Season 1/3.mkv"),
        ]);
        let library = [PathBuf::from("/anime")];
        assert_eq!(
            own_folder(&index, 1, &library),
            Some("/anime/Show/Season 1".into())
        );
        assert_eq!(own_folder(&index, 2, &library), None);
    }

    #[test]
    fn downloads_to_a_library_folder_that_exists() {
        let mut settings = LibrarySettings::default();
        assert_eq!(download_dir(&settings), None);
        settings.folders = vec!["/a".into(), "/b".into()];
        assert_eq!(download_dir(&settings), Some("/a".into()));
        settings.download_dir = "/b".into();
        assert_eq!(download_dir(&settings), Some("/b".into()));
        settings.download_dir = "/gone".into();
        assert_eq!(download_dir(&settings), Some("/a".into()));
    }
}
