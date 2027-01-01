//! A video that's one file on the web, downloaded from where it was cut off.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use ureq::http::StatusCode;
use url::Url;

use super::fetch::Job;
use super::parts;
use super::queue::Download;
use super::web::{self, Answer, CUT, Fetched, broke};
use crate::util::Error;

/// How many of the last bytes there are to be the same before more is added.
const OVERLAP: u64 = 64 << 10;
/// After how many bytes they're sure to be on the drive: what was written
/// last may be lost when the power fails.
const SURE_EVERY: u64 = 32 << 20;
/// How often in a row it's gone on from where the connection broke.
const TRIES: u32 = 5;
/// How much more than before there has to be for that to be counted anew.
const PROGRESS: u64 = 1 << 20;

const DATA: &str = "video.part";
const KNOWN: &str = "video.json";

/// The file that's downloaded, as the site told of it.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct Known {
    host: String,
    version: String,
    /// `None` when the site doesn't say: then it can't go on later.
    length: Option<u64>,
    /// How many of its bytes are surely here.
    sure: u64,
}

impl Known {
    fn of(answer: &Answer) -> Self {
        let length = match answer.range() {
            Some((_, all)) => Some(all),
            None => answer.length(),
        };
        Self {
            host: answer.url.host_str().unwrap_or_default().to_owned(),
            version: answer.version().to_owned(),
            length,
            sure: 0,
        }
    }

    /// Whether the site means the same file still. Another site may call its
    /// versions otherwise.
    fn is_same(&self, now: &Self) -> bool {
        let is_known = !self.version.is_empty() && !now.version.is_empty();
        let is_other = is_known && self.host == now.host && self.version != now.version;
        self.length.is_some() && self.length == now.length && !is_other
    }
}

/// What a video's first bytes say it's saved as; `None` for what isn't one.
pub fn extension(start: &[u8]) -> Option<&'static str> {
    if start.get(4..8) == Some(b"ftyp") {
        return Some("mp4");
    }
    let is_matroska = start.starts_with(&[0x1a, 0x45, 0xdf, 0xa3]);
    let is_webm = || start.windows(4).any(|bytes| bytes == b"webm");
    is_matroska.then(|| if is_webm() { "webm" } else { "mkv" })
}

/// Downloads what isn't here yet of the job's stream.
pub fn fetch(job: &Job<'_>, extension: &str) -> Fetched<PathBuf> {
    let url = Url::parse(&job.stream.url).map_err(|e| Error(e.to_string()))?;
    job.has("file")?;
    let mut saving = Saving::open(job)?;
    let (mut tries, mut furthest) = (0, saving.have()?);
    loop {
        match saving.go_on(&url) {
            Ok(()) => break,
            Err(web::Trouble::Broke(e)) => {
                let have = saving.have()?;
                tries += 1;
                // Where it can't go on, it breaks here and there.
                if have > furthest + PROGRESS {
                    (tries, furthest) = (1, have);
                }
                if tries > TRIES {
                    return Err(web::Trouble::Broke(e));
                }
                job.downloads.update(job.run, Download::clear_pace);
                job.pause(tries)?;
            }
            Err(e) => return Err(e),
        }
    }
    let video = job.dir.join(format!("video.{extension}"));
    saving.file.sync_all()?;
    drop(saving);
    fs::rename(job.dir.join(DATA), &video)?;
    Ok(video)
}

struct Saving<'a> {
    job: &'a Job<'a>,
    file: File,
    known: Known,
}

impl<'a> Saving<'a> {
    fn open(job: &'a Job<'a>) -> Fetched<Self> {
        let known = fs::read(job.dir.join(KNOWN)).ok();
        let known = known.and_then(|raw| serde_json::from_slice(&raw).ok());
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(job.dir.join(DATA))?;
        let saving = Self {
            job,
            file,
            known: known.unwrap_or_default(),
        };
        if saving.known.length.is_none() {
            saving.file.set_len(0)?;
        }
        Ok(saving)
    }

    /// How many bytes are here.
    fn have(&self) -> Fetched<u64> {
        Ok(self.file.metadata()?.len())
    }

    fn save_known(&self) -> Fetched<()> {
        let raw = serde_json::to_vec(&self.known).unwrap_or_default();
        Ok(parts::write(&self.job.dir.join(KNOWN), &raw)?)
    }

    /// Asks for what's missing, and adds it. Starts over when that's of
    /// another file than what's here, or the site only gives all of it.
    fn go_on(&mut self, url: &Url) -> Fetched<()> {
        loop {
            let have = self.have()?;
            if have == 0 {
                return self.start_over(web::ask(self.job.stream, url, None)?);
            }
            let from = have.saturating_sub(OVERLAP);
            let mut answer = web::ask(self.job.stream, url, Some((from, None)))?;
            match answer.status() {
                StatusCode::PARTIAL_CONTENT => {}
                StatusCode::OK => return self.start_over(answer),
                // It's shorter now.
                StatusCode::RANGE_NOT_SATISFIABLE => {
                    self.file.set_len(0)?;
                    continue;
                }
                status => return Err(broke(format!("The site answered {status}."))),
            }
            let is_there = answer.range().is_some_and(|(first, _)| first == from);
            if !is_there || !self.known.is_same(&Known::of(&answer)) {
                self.file.set_len(0)?;
                continue;
            }
            if !self.fits(&mut answer.body(), from, have)? {
                // What was written last may have been lost.
                let sure = self.known.sure;
                self.file.set_len(if sure < have { sure } else { 0 })?;
                continue;
            }
            return self.add(answer, have);
        }
    }

    /// Whether the bytes from `from` on are those that are here.
    fn fits(&mut self, body: &mut impl Read, from: u64, have: u64) -> Fetched<bool> {
        let mut here = vec![0; (have - from) as usize];
        let mut there = here.clone();
        self.file.seek(SeekFrom::Start(from))?;
        self.file.read_exact(&mut here)?;
        body.read_exact(&mut there).map_err(|_| broke(CUT))?;
        Ok(here == there)
    }

    fn start_over(&mut self, answer: Answer) -> Fetched<()> {
        let status = answer.status();
        if !status.is_success() {
            return Err(broke(format!("The site answered {status}.")));
        }
        self.file.set_len(0)?;
        self.known = Known::of(&answer);
        self.save_known()?;
        self.add(answer, 0)
    }

    /// Adds the rest of an answer to what's here.
    fn add(&mut self, mut answer: Answer, mut have: u64) -> Fetched<()> {
        self.file.seek(SeekFrom::Start(have))?;
        let mut meter = self.job.meter(have);
        let mut body = answer.body();
        let mut buffer = vec![0; 128 << 10];
        loop {
            self.job.check()?;
            meter.show(have, self.known.length);
            let read = body.read(&mut buffer).map_err(|_| broke(CUT))?;
            if read == 0 {
                break;
            }
            self.file.write_all(&buffer[..read])?;
            have += read as u64;
            if have.saturating_sub(self.known.sure) >= SURE_EVERY {
                self.file.sync_data()?;
                self.known.sure = have;
                self.save_known()?;
            }
        }
        match self.known.length {
            Some(length) if have != length => Err(broke(CUT)),
            _ => Ok(()),
        }
    }
}
