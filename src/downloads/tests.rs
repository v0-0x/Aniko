//! Downloads from a server on this computer that breaks off, forgets how to
//! go on, or has another video.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use super::*;
use crate::db::Db;
use crate::desktop::Window;
use crate::settings::Downloader;
use crate::util::process::{command, find_program};

/// How a server treats those who ask.
#[derive(Default)]
struct Habits {
    files: HashMap<String, Vec<u8>>,
    version: &'static str,
    /// It gives everything from the start.
    ignores_ranges: bool,
    /// After how many bytes it breaks off, but for what's asked for in few.
    breaks_after: Option<usize>,
}

struct Site {
    address: String,
    habits: Arc<Mutex<Habits>>,
    /// How many bytes of its files it sent.
    sent: Arc<AtomicU64>,
}

impl Site {
    fn open(habits: Habits) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let site = Self {
            address: format!("http://{}", listener.local_addr().unwrap()),
            habits: Arc::new(Mutex::new(habits)),
            sent: Arc::default(),
        };
        let (habits, sent) = (Arc::clone(&site.habits), Arc::clone(&site.sent));
        thread::spawn(move || {
            for connection in listener.incoming().flatten() {
                let (habits, sent) = (Arc::clone(&habits), Arc::clone(&sent));
                thread::spawn(move || answer(connection, &habits.lock().unwrap(), &sent));
            }
        });
        site
    }

    fn of(files: &[(&str, &[u8])]) -> Self {
        let files = files.iter();
        Self::open(Habits {
            files: files
                .map(|(name, file)| ((*name).to_owned(), file.to_vec()))
                .collect(),
            version: "\"1\"",
            ..Habits::default()
        })
    }

    fn change(&self, change: impl FnOnce(&mut Habits)) {
        change(&mut self.habits.lock().unwrap());
    }

    fn stream(&self, name: &str) -> Stream {
        Stream {
            url: format!("{}/{name}", self.address),
            ..Stream::default()
        }
    }

    /// How much was sent since the last time.
    fn sent(&self) -> usize {
        self.sent.swap(0, Ordering::SeqCst) as usize
    }
}

fn answer(mut connection: TcpStream, habits: &Habits, sent: &AtomicU64) {
    let mut request = BufReader::new(&connection).lines().map_while(Result::ok);
    let first = request.next().unwrap_or_default();
    let name = first.split([' ', '?']).nth(1).unwrap_or_default();
    let headers: Vec<_> = request.take_while(|line| !line.is_empty()).collect();
    let range = headers.iter().find_map(|line| {
        let (name, value) = line.split_once(": ")?;
        let is_range = name.eq_ignore_ascii_case("range") && !habits.ignores_ranges;
        let (first, last) = value.strip_prefix("bytes=")?.split_once('-')?;
        is_range.then(|| (first.parse::<usize>().unwrap(), last.parse::<usize>().ok()))
    });
    let Some(file) = habits.files.get(name.trim_start_matches('/')) else {
        let _ = connection
            .write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        return;
    };
    let all = file.len();
    let (status, part) = match range {
        Some((first, _)) if first >= all => ("416 Range Not Satisfiable", 0..0),
        Some((first, last)) => {
            let end = last.map_or(all, |last| all.min(last + 1));
            ("206 Partial Content", first..end)
        }
        None => ("200 OK", 0..all),
    };
    let head = format!(
        "HTTP/1.1 {status}\r\nContent-Length: {}\r\nContent-Range: bytes {}-{}/{all}\r\n\
         ETag: {}\r\nConnection: close\r\n\r\n",
        part.len(),
        part.start,
        part.end.max(1) - 1,
        habits.version,
    );
    let body = &file[part];
    let body = &body[..body.len().min(habits.breaks_after.unwrap_or(usize::MAX))];
    let _ = connection.write_all(&[head.as_bytes(), body].concat());
    sent.fetch_add(body.len() as u64, Ordering::SeqCst);
}

/// A folder to download to, and what's downloaded.
struct Desk {
    downloads: Downloads,
    run: Run,
    dir: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        let downloads = Downloads::new(Arc::new(Db::in_memory()), Window::default());
        downloads.add(Download::default()).unwrap();
        let run = downloads.next().unwrap();
        let dir = tempfile::tempdir().unwrap();
        Self {
            downloads,
            run,
            dir,
        }
    }

    fn parts(&self) -> PathBuf {
        parts::folder(self.dir.path(), &self.run.download.id)
    }

    fn fetch(&self, stream: &Stream, downloader: Downloader) -> Result<Vec<u8>, String> {
        let dir = self.parts();
        parts::create(&dir).unwrap();
        let job = Job {
            downloads: &self.downloads,
            run: &self.run,
            stream,
            dir: &dir,
        };
        let video = fetch(&job, downloader).map_err(|e| e.to_string())?;
        Ok(fs::read(video).unwrap())
    }

    fn progress(&self) -> f32 {
        self.downloads.all()[0].progress
    }
}

/// A film's file, as far as its beginning goes: no two bytes in a row are
/// the same in all of them.
fn film(seed: u64, size: usize) -> Vec<u8> {
    let mut state = seed;
    let mut bytes: Vec<u8> = std::iter::repeat_with(|| {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1);
        (state >> 33) as u8
    })
    .take(size)
    .collect();
    bytes[..8].copy_from_slice(b"\0\0\0\x20ftyp");
    bytes
}

const SIZE: usize = 5 << 20;

/// Leaves the start of a film as an earlier attempt would have.
fn leave(desk: &Desk, start: &[u8], sure: usize) {
    let dir = desk.parts();
    parts::create(&dir).unwrap();
    let known =
        format!(r#"{{"host":"127.0.0.1","version":"\"1\"","length":{SIZE},"sure":{sure}}}"#);
    fs::write(dir.join("of.txt"), "file").unwrap();
    fs::write(dir.join("video.json"), known).unwrap();
    fs::write(dir.join("video.part"), start).unwrap();
}

#[test]
fn a_file_goes_on_where_it_was_cut_off() {
    let video = film(1, SIZE);
    let site = Site::of(&[("a.mp4", &video)]);
    let desk = Desk::new();
    site.change(|habits| habits.breaks_after = Some(SIZE / 2));
    let got = desk.fetch(&site.stream("a.mp4"), Downloader::Auto).unwrap();
    assert!(got == video && site.sent() < SIZE + SIZE / 10);

    // Also at another address, by another attempt.
    site.change(|habits| habits.breaks_after = None);
    leave(&desk, &video[..SIZE / 2], 0);
    let stream = site.stream("a.mp4?key=new");
    assert!(desk.fetch(&stream, Downloader::Auto).unwrap() == video);
    assert!(site.sent() < SIZE / 2 + SIZE / 10);
    assert!(desk.progress() > 0.4);

    // What was written last got lost with the power.
    let lost = [&video[..SIZE / 2], &[0; SIZE / 4]].concat();
    leave(&desk, &lost, SIZE / 2);
    assert!(desk.fetch(&stream, Downloader::Auto).unwrap() == video);
    assert!(site.sent() < SIZE);
}

#[test]
fn never_adds_to_another_file() {
    let (before, now) = (film(1, SIZE), film(2, SIZE));
    let site = Site::of(&[("a.mp4", &now)]);
    let desk = Desk::new();
    let half = &before[..SIZE / 2];
    let changes: [fn(&mut Habits); 4] = [
        |habits| habits.version = "\"2\"",
        // It only says so by what's in it.
        |habits| habits.version = "\"1\"",
        |habits| habits.version = "",
        |habits| habits.ignores_ranges = true,
    ];
    for change in changes {
        site.change(change);
        leave(&desk, half, 0);
        let got = desk.fetch(&site.stream("a.mp4"), Downloader::Auto);
        assert!(got.unwrap() == now);
    }
    // It's shorter than what's here.
    let short = film(3, SIZE / 4);
    site.change(|habits| {
        habits.ignores_ranges = false;
        habits.files.insert("a.mp4".to_owned(), short.clone());
    });
    leave(&desk, half, 0);
    let got = desk.fetch(&site.stream("a.mp4"), Downloader::Auto);
    assert!(got.unwrap() == short);
}

const PLAYLIST: &str = "#EXTM3U\n#EXT-X-TARGETDURATION:1\n#EXTINF:1,\n0.ts\n\
                        #EXTINF:1,\n1.ts\n#EXTINF:1,\n2.ts\n#EXT-X-ENDLIST\n";

/// Downloads a stream's parts, without joining them.
fn fetch_parts(desk: &Desk, site: &Site, list: &str) -> Result<Vec<u8>, String> {
    let (stream, dir) = (site.stream(list), desk.parts());
    parts::create(&dir).unwrap();
    let job = Job {
        downloads: &desk.downloads,
        run: &desk.run,
        stream: &stream,
        dir: &dir,
    };
    let plan = hls::plan(&stream, "best").map_err(|e| e.to_string())?;
    hls::fetch(&job, &plan.unwrap()).map_err(|e| e.to_string())?;
    let mut names: Vec<_> = fs::read_dir(&dir).unwrap().flatten().collect();
    names.sort_by_key(fs::DirEntry::file_name);
    let parts = names
        .iter()
        .filter(|entry| entry.path().extension().is_some_and(|e| e == "ts"));
    Ok(parts.flat_map(|p| fs::read(p.path()).unwrap()).collect())
}

#[test]
fn a_stream_keeps_the_parts_that_are_here() {
    const PART: usize = 100_000;
    let video = film(1, 3 * PART);
    let part = |n: usize| &video[n * PART..(n + 1) * PART];
    let site = Site::of(&[
        ("a.m3u8", PLAYLIST.as_bytes()),
        ("0.ts", part(0)),
        ("2.ts", part(2)),
    ]);
    let desk = Desk::new();
    let said = fetch_parts(&desk, &site, "a.m3u8").unwrap_err();
    assert!(said.contains("Part 2 of 3"), "{said}");
    site.sent();

    site.change(|habits| _ = habits.files.insert("1.ts".to_owned(), part(1).to_vec()));
    assert!(fetch_parts(&desk, &site, "a.m3u8?key=new").unwrap() == video);
    // The missing one, and one of the others to be sure they're the same.
    assert!(site.sent() < 2 * PART + 1000);
    assert!(desk.progress() > 0.6);

    // Cut just the same, but of another episode.
    let other = film(2, 3 * PART);
    site.change(|habits| {
        for n in 0..3 {
            let part = other[n * PART..(n + 1) * PART].to_vec();
            habits.files.insert(format!("{n}.ts"), part);
        }
    });
    assert!(fetch_parts(&desk, &site, "a.m3u8").unwrap() == other);
}

/// A second of a picture that moves.
fn second(dir: &Path) -> Vec<u8> {
    let part = dir.join("part.ts");
    let made = command(find_program("ffmpeg").unwrap())
        .args(["-y", "-f", "lavfi", "-i"])
        .args(["testsrc=size=320x180:rate=24:duration=1"])
        .args(["-c:v", "mpeg2video"])
        .arg(&part)
        .output();
    assert!(made.unwrap().status.success());
    fs::read(part).unwrap()
}

#[test]
#[ignore = "it runs yt-dlp and ffmpeg"]
fn keeps_nothing_with_a_part_missing() {
    let desk = Desk::new();
    let part = second(desk.dir.path());
    let files = [("a.m3u8", PLAYLIST.as_bytes()), ("0.ts", &part)];
    let site = Site::of(&files);
    for downloader in [Downloader::Auto, Downloader::YtDlp] {
        let said = desk.fetch(&site.stream("a.m3u8"), downloader);
        let said = said.unwrap_err();
        assert!(said.contains("couldn't be downloaded"), "{said}");
    }
    site.change(|habits| {
        for name in ["1.ts", "2.ts"] {
            habits.files.insert(name.to_owned(), part.clone());
        }
    });
    for downloader in [Downloader::Auto, Downloader::YtDlp, Downloader::Ffmpeg] {
        let got = desk.fetch(&site.stream("a.m3u8"), downloader);
        assert_eq!(got.unwrap().get(4..8), Some(&b"ftyp"[..]), "{downloader:?}");
    }
}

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
