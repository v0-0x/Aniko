//! Episodes being saved to the library, a couple at a time.

mod fetch;
mod file;
mod hls;
mod parts;
mod queue;
#[cfg(test)]
mod tests;
mod web;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::{fs, thread};

use self::fetch::{Job, fetch};
use self::queue::{CANCELED, Outcome, Run};
pub use self::queue::{Download, Downloads, Status};
use self::web::{Fetched, Trouble};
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
                let outcome = match download(&backend, &run) {
                    Ok(path) => Outcome::Saved(path),
                    Err(_) if !run.is_stopped() && !http::is_online() => Outcome::Offline,
                    Err(Trouble::Broke(e)) => Outcome::Broke(e),
                    Err(Trouble::Failed(e)) => Outcome::Failed(e),
                };
                finish(&backend, &run, outcome);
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

fn finish(backend: &Arc<Backend>, run: &Run, outcome: Outcome) {
    let Some(download) = backend.downloads.finish(run, outcome) else {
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

fn download(backend: &Arc<Backend>, run: &Run) -> Fetched<PathBuf> {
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
    // With some of it here, the same is worth waiting for.
    let has_some = run.download.progress > 0.0;
    let as_trouble = |e| {
        if has_some {
            Trouble::Broke(e)
        } else {
            Trouble::Failed(e)
        }
    };
    let quality = &run.download.quality;
    let streams = online::streams(backend, &media, episode, &via, quality);
    let (streams, mode) = streams.map_err(as_trouble)?;
    if has_some && mode != via.mode {
        let name = mode_name(via.mode).to_lowercase();
        let provider = &via.provider;
        return Err(web::broke(format!(
            "{provider} doesn't have it {name} now."
        )));
    }
    let nothing = || Error::new("There's no stream of it.");
    let stream = streams.into_iter().next().ok_or_else(nothing)?;
    if run.is_stopped() {
        return Err(Error::new(CANCELED).into());
    }

    // It goes on where it began, even if the next one goes elsewhere.
    let parts = Some(&run.download.parts).filter(|parts| parts.is_dir());
    let dir = parts
        .and_then(|parts| Some(parts.parent()?.to_owned()))
        .or_else(|| folder_for_stream(backend, media_id, &run.download.title))
        .ok_or_else(|| Error::new("There's no library folder to download to."))?;
    let title = &run.download.title;
    let tag = mode.as_str().to_uppercase();
    let name = file_name(&format!("{title} - {episode:02} [{tag}]"));
    let parts = parts::folder(&dir, &run.download.id);
    backend.downloads.keep_parts_in(run, &parts)?;
    parts::create(&parts)?;
    backend.downloads.update(run, |d| {
        d.status = Status::Downloading;
        d.error.clear();
        d.mode = mode;
    });
    let job = Job {
        downloads: &backend.downloads,
        run,
        stream: &stream,
        dir: &parts,
    };
    let video = fetch(&job, backend.settings().ani_cli.downloader)?;
    let subtitles = fetch_subtitles(&stream, &parts, &name);
    job.check()?;

    let extension = video.extension().unwrap_or_default().to_string_lossy();
    let saved = dir.join(format!("{name}.{extension}"));
    fs::rename(&video, &saved)?;
    if let Some(subtitles) = subtitles {
        fs::rename(parts.join(&subtitles), dir.join(&subtitles))?;
    }
    if is_in_library(&backend.settings().library, &saved) {
        add_to_library(backend, &saved, media_id, episode)?;
    }
    Ok(saved)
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
