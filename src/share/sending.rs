//! Sending a file of the library, or the part of it that a player wants.

use std::io::{ErrorKind, SeekFrom};
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};

use axum::body::Body;
use axum::http::header::{
    ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, IF_RANGE, LAST_MODIFIED, RANGE,
};
use axum::http::{HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Response};
use chrono::{DateTime, Utc};
use tokio::fs::File;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncSeekExt, ReadBuf, Take};
use tokio_util::io::ReaderStream;

use super::caller::{Answer, Refused};

/// How much is read at once.
const CHUNK: usize = 256 << 10;

/// A file on its way, with what's let go of once it's there.
struct Going<T> {
    file: Take<File>,
    _kept: T,
}

impl<T: Unpin> AsyncRead for Going<T> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buffer: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.file).poll_read(cx, buffer)
    }
}

/// The bytes a `Range` header asks for.
#[derive(Debug, PartialEq, Eq)]
enum Wanted {
    All,
    /// From the first, and how many.
    Part(u64, u64),
    /// Nothing that's there.
    Nothing,
}

/// Several parts at once are answered with everything, as is allowed.
fn wanted(range: &str, size: u64) -> Wanted {
    let Some((from, to)) = range
        .strip_prefix("bytes=")
        .and_then(|range| range.split_once('-'))
    else {
        return Wanted::All;
    };
    let last = size.saturating_sub(1);
    let (from, to) = match (from.trim().parse(), to.trim().parse::<u64>()) {
        (Ok(from), Ok(to)) if from <= to => (from, to.min(last)),
        (Ok(from), Err(_)) if to.trim().is_empty() => (from, last),
        (Err(_), Ok(count)) if from.trim().is_empty() => match count {
            0 => return Wanted::Nothing,
            _ => (size.saturating_sub(count), last),
        },
        _ => return Wanted::All,
    };
    if from >= size {
        Wanted::Nothing
    } else {
        Wanted::Part(from, to - from + 1)
    }
}

fn content_type(path: &Path) -> &'static str {
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    match extension.to_lowercase().as_str() {
        "mkv" => "video/x-matroska",
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "avi" => "video/x-msvideo",
        "mov" => "video/quicktime",
        "ts" | "m2ts" => "video/mp2t",
        "jpg" | "jpeg" => "image/jpeg",
        "png" => "image/png",
        "webp" => "image/webp",
        "gif" => "image/gif",
        _ => "application/octet-stream",
    }
}

/// Answers with a file. `kept` is let go of once it's sent.
pub async fn send(
    path: &Path,
    headers: &HeaderMap,
    kept: impl Send + Unpin + 'static,
) -> Answer<Response> {
    let gone = |e: std::io::Error| match e.kind() {
        ErrorKind::NotFound => Refused::missing("that file isn't there any more"),
        _ => Refused(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    };
    let mut file = File::open(path).await.map_err(gone)?;
    let about = file.metadata().await.map_err(gone)?;
    if !about.is_file() {
        return Err(Refused::missing("that file isn't there any more"));
    }
    let size = about.len();
    let modified = about.modified().ok().map(|at| {
        let at: DateTime<Utc> = at.into();
        at.format("%a, %d %b %Y %H:%M:%S GMT").to_string()
    });
    let header = |name| {
        headers
            .get(name)
            .and_then(|v: &HeaderValue| v.to_str().ok())
    };
    // Of another version of the file, a part is no use.
    let is_same = header(IF_RANGE).is_none_or(|known| Some(known) == modified.as_deref());
    let wanted = match header(RANGE) {
        Some(range) if is_same => wanted(range, size),
        _ => Wanted::All,
    };
    let (status, from, length) = match wanted {
        Wanted::All => (StatusCode::OK, 0, size),
        Wanted::Part(from, length) => (StatusCode::PARTIAL_CONTENT, from, length),
        Wanted::Nothing => {
            let range = [(CONTENT_RANGE, format!("bytes */{size}"))];
            return Ok((StatusCode::RANGE_NOT_SATISFIABLE, range).into_response());
        }
    };
    if from > 0 {
        file.seek(SeekFrom::Start(from)).await.map_err(gone)?;
    }
    let going = Going {
        file: file.take(length),
        _kept: kept,
    };
    let body = Body::from_stream(ReaderStream::with_capacity(going, CHUNK));
    let mut response = (status, body).into_response();
    let mut say = |name, value: &str| {
        if let Ok(value) = value.parse() {
            response.headers_mut().insert(name, value);
        }
    };
    say(CONTENT_TYPE, content_type(path));
    say(CONTENT_LENGTH, &length.to_string());
    say(ACCEPT_RANGES, "bytes");
    if let Some(modified) = modified {
        say(LAST_MODIFIED, &modified);
    }
    if status == StatusCode::PARTIAL_CONTENT {
        let last = from + length - 1;
        say(CONTENT_RANGE, &format!("bytes {from}-{last}/{size}"));
    }
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ranges() {
        let of_100 = |range| wanted(range, 100);
        assert_eq!(of_100("bytes=0-"), Wanted::Part(0, 100));
        assert_eq!(of_100("bytes=10-19"), Wanted::Part(10, 10));
        assert_eq!(of_100("bytes=90-500"), Wanted::Part(90, 10));
        assert_eq!(of_100("bytes=-20"), Wanted::Part(80, 20));
        assert_eq!(of_100("bytes=-500"), Wanted::Part(0, 100));
        assert_eq!(of_100("bytes=100-"), Wanted::Nothing);
        assert_eq!(of_100("bytes=-0"), Wanted::Nothing);
        for odd in ["bytes=20-10", "bytes=0-1,5-6", "bytes=a-b", "items=0-1", ""] {
            assert_eq!(of_100(odd), Wanted::All, "{odd}");
        }
        assert_eq!(wanted("bytes=0-", 0), Wanted::Nothing);
    }
}
