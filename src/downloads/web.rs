//! Asking for a stream and its parts.

use std::fmt;
use std::io::Read;
use std::time::Duration;

use ureq::ResponseExt;
use ureq::http::header::{CONTENT_LENGTH, CONTENT_RANGE, ETAG, LAST_MODIFIED};
use ureq::http::{Response, StatusCode};
use url::Url;

use crate::online::Stream;
use crate::util::{Error, Result, http};

/// How long a site may say nothing.
const PATIENCE: Duration = Duration::from_secs(30);

/// Why something of a stream couldn't be downloaded.
#[derive(Debug)]
pub enum Trouble {
    /// The connection broke, or the site doesn't give it now. It may the next
    /// time, maybe at another address.
    Broke(Error),
    /// Trying again is no use.
    Failed(Error),
}

pub type Fetched<T> = Result<T, Trouble>;

impl From<Error> for Trouble {
    fn from(e: Error) -> Self {
        Self::Failed(e)
    }
}

/// Trouble with the drive.
impl From<std::io::Error> for Trouble {
    fn from(e: std::io::Error) -> Self {
        Self::Failed(e.into())
    }
}

impl fmt::Display for Trouble {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (Self::Broke(e) | Self::Failed(e)) = self;
        e.fmt(f)
    }
}

pub fn broke(what: impl fmt::Display) -> Trouble {
    Trouble::Broke(Error(what.to_string()))
}

/// A site's answer.
pub struct Answer {
    response: Response<ureq::Body>,
    /// Where it was in the end.
    pub url: Url,
}

/// Which bytes to ask for: from the first to the last, or the end.
pub type Range = (u64, Option<u64>);

pub fn ask(stream: &Stream, url: &Url, range: Option<Range>) -> Fetched<Answer> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error(format!("{url} isn't on the web")).into());
    }
    let mut request = http::AGENT.get(url.as_str());
    for (name, value) in stream.headers_for(url) {
        request = request.header(name, value);
    }
    if let Some((first, last)) = range {
        let last = last.map_or(String::new(), |last| last.to_string());
        request = request.header("Range", format!("bytes={first}-{last}"));
    }
    let response = request
        // Packed, the bytes would be others than those counted.
        .header("Accept-Encoding", "identity")
        .config()
        // A film takes as long as it takes.
        .timeout_global(None)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_recv_response(Some(PATIENCE))
        .timeout_per_read(Some(PATIENCE))
        .build()
        .call()
        .map_err(|e| {
            crate::log!("downloads: {}: {e}", url.host_str().unwrap_or_default());
            broke("The site doesn't answer.")
        })?;
    let at = Url::parse(&response.get_uri().to_string());
    Ok(Answer {
        response,
        url: at.unwrap_or_else(|_| url.clone()),
    })
}

/// All of something small, or of some bytes of it.
pub fn get(stream: &Stream, url: &Url, range: Option<Range>) -> Fetched<Vec<u8>> {
    read(ask(stream, url, range)?, range)
}

/// All of an answer to a request for that range.
pub fn read(mut answer: Answer, range: Option<Range>) -> Fetched<Vec<u8>> {
    /// Far more than a part of a stream has.
    const MOST: u64 = 512 << 20;
    let status = answer.status();
    if !status.is_success() {
        return Err(broke(format!("The site answered {status}.")));
    }
    let length = answer.length();
    let mut bytes = Vec::new();
    let read = answer.body().take(MOST).read_to_end(&mut bytes);
    read.map_err(|_| broke(CUT))?;
    if let (Some((first, last)), StatusCode::OK) = (range, status) {
        // It gives all of it, whatever is asked for.
        let last = last.map_or(bytes.len(), |last| last as usize + 1);
        let part = bytes.get(first as usize..last);
        return part.map(<[u8]>::to_vec).ok_or_else(|| broke(CUT));
    }
    let asked = range.and_then(|(first, last)| Some(last? + 1 - first));
    let is_whole = |length: Option<u64>| length.is_none_or(|n| n == bytes.len() as u64);
    if is_whole(length) && is_whole(asked) {
        Ok(bytes)
    } else {
        Err(broke(CUT))
    }
}

pub const CUT: &str = "The connection broke.";

impl Answer {
    pub fn status(&self) -> StatusCode {
        self.response.status()
    }

    pub fn body(&mut self) -> impl Read {
        self.response.body_mut().as_reader()
    }

    fn header(&self, name: impl ureq::http::header::AsHeaderName) -> &str {
        let value = self.response.headers().get(name);
        value.and_then(|v| v.to_str().ok()).unwrap_or_default()
    }

    /// How many bytes it has, if it says so.
    pub fn length(&self) -> Option<u64> {
        self.header(CONTENT_LENGTH).parse().ok()
    }

    /// The first of the bytes it has, and how many there are in all.
    pub fn range(&self) -> Option<(u64, u64)> {
        let range = self.header(CONTENT_RANGE).strip_prefix("bytes ")?;
        let (range, all) = range.split_once('/')?;
        let (first, _) = range.split_once('-')?;
        Some((first.trim().parse().ok()?, all.trim().parse().ok()?))
    }

    /// What tells this version of the file from others at its address.
    pub fn version(&self) -> &str {
        match self.header(ETAG) {
            "" => self.header(LAST_MODIFIED),
            tag => tag,
        }
    }
}
