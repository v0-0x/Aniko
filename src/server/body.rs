//! Sending videos: whole, or the part of one that's asked for.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::pin::Pin;
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Context, Poll};

use axum::body::{Body, Bytes};
use axum::http::header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, RANGE};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use futures_core::Stream;
use tokio::sync::mpsc::{self, Receiver, Sender};

use crate::player::Source;

/// How much is read at once, and how many of those wait to be sent.
const CHUNK: usize = 128 << 10;
const WAITING: usize = 4;

/// What's read on another thread, as it comes. `end` is called once nobody
/// wants more of it, also when that's because it's over.
pub struct Chunks {
    receiver: Receiver<io::Result<Bytes>>,
    end: Option<Box<dyn FnOnce() + Send>>,
}

impl Chunks {
    pub fn new(end: impl FnOnce() + Send + 'static) -> (Sender<io::Result<Bytes>>, Self) {
        let (sender, receiver) = mpsc::channel(WAITING);
        let end = Some(Box::new(end) as Box<_>);
        (sender, Self { receiver, end })
    }
}

impl Stream for Chunks {
    type Item = io::Result<Bytes>;

    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        self.receiver.poll_recv(cx)
    }
}

impl Drop for Chunks {
    fn drop(&mut self) {
        if let Some(end) = self.end.take() {
            end();
        }
    }
}

/// Reads up to `limit` bytes and sends them on, until nobody wants them.
pub fn pump(mut from: impl Read, limit: u64, to: &Sender<io::Result<Bytes>>) {
    let mut left = limit;
    while left > 0 {
        let mut chunk = vec![0; CHUNK.min(usize::try_from(left).unwrap_or(CHUNK))];
        let read = match from.read(&mut chunk) {
            Ok(0) => return,
            Ok(n) => {
                chunk.truncate(n);
                left -= n as u64;
                Ok(chunk.into())
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return,
            Err(e) => Err(e),
        };
        let is_over = read.is_err();
        if to.blocking_send(read).is_err() || is_over {
            return;
        }
    }
}

/// A file on this computer.
pub struct Local {
    file: Mutex<File>,
    size: u64,
}

impl Local {
    pub fn new(file: File) -> io::Result<Self> {
        Ok(Self {
            size: file.metadata()?.len(),
            file: Mutex::new(file),
        })
    }
}

impl Source for Local {
    fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        file.read(buffer)
    }

    fn seek(&self, to: u64) -> io::Result<u64> {
        let mut file = self.file.lock().unwrap_or_else(PoisonError::into_inner);
        file.seek(SeekFrom::Start(to))
    }

    fn size(&self) -> u64 {
        self.size
    }

    fn cancel(&self) {}
}

struct Reading(Arc<dyn Source>);

impl Read for Reading {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        self.0.read(buffer)
    }
}

/// The bytes a `Range` header asks for: the first, and how many.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Asked {
    All,
    Part(u64, u64),
    /// Nothing that's there.
    Nothing,
}

/// Several parts at once are answered with all of it, as is allowed.
fn asked_range(header: Option<&str>, size: u64) -> Asked {
    let Some((from, to)) = header
        .and_then(|h| h.strip_prefix("bytes="))
        .filter(|h| !h.contains(','))
        .and_then(|h| h.trim().split_once('-'))
    else {
        return Asked::All;
    };
    let (from, to) = (from.trim(), to.trim());
    let part = match (from.parse::<u64>(), to.parse::<u64>()) {
        (Ok(from), Ok(to)) if to >= from => (from, to.min(size.saturating_sub(1))),
        (Ok(from), Err(_)) if to.is_empty() => (from, size.saturating_sub(1)),
        (Err(_), Ok(last)) if from.is_empty() => {
            if last == 0 {
                return Asked::Nothing;
            }
            (size.saturating_sub(last), size.saturating_sub(1))
        }
        _ => return Asked::All,
    };
    match part {
        (from, _) if from >= size => Asked::Nothing,
        (from, to) => Asked::Part(from, to - from + 1),
    }
}

/// Answers with a video, or the part of it that's asked for. `kept` is let go
/// of once it's sent.
pub fn send(
    headers: &HeaderMap,
    kind: &str,
    source: Box<dyn Source>,
    kept: impl Send + 'static,
) -> Response {
    let size = source.size();
    let range = headers.get(RANGE).and_then(|v| v.to_str().ok());
    let asked = asked_range(range, size);
    let (status, from, length) = match asked {
        Asked::All => (StatusCode::OK, 0, size),
        Asked::Part(from, length) => (StatusCode::PARTIAL_CONTENT, from, length),
        Asked::Nothing => {
            let range = [(CONTENT_RANGE, format!("bytes */{size}"))];
            return (StatusCode::RANGE_NOT_SATISFIABLE, range).into_response();
        }
    };
    let source: Arc<dyn Source> = Arc::from(source);
    let end = {
        let source = Arc::clone(&source);
        move || {
            // It may wait for a part of a torrent nobody has.
            source.cancel();
            drop(kept);
        }
    };
    let (sender, chunks) = Chunks::new(end);
    tokio::task::spawn_blocking(move || {
        if from > 0
            && let Err(e) = source.seek(from)
        {
            let _ = sender.blocking_send(Err(e));
            return;
        }
        pump(Reading(source), length, &sender);
    });
    let mut response = (status, Body::from_stream(chunks)).into_response();
    let last = (from + length).saturating_sub(1);
    let mut say = |name, value: String| {
        if let Ok(value) = value.parse() {
            response.headers_mut().insert(name, value);
        }
    };
    say(CONTENT_TYPE, kind.to_owned());
    say(CONTENT_LENGTH, length.to_string());
    say(ACCEPT_RANGES, "bytes".to_owned());
    if status == StatusCode::PARTIAL_CONTENT {
        say(CONTENT_RANGE, format!("bytes {from}-{last}/{size}"));
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_ranges() {
        let asked = |header| asked_range(Some(header), 100);
        assert_eq!(asked_range(None, 100), Asked::All);
        assert_eq!(asked("bytes=0-"), Asked::Part(0, 100));
        assert_eq!(asked("bytes=10-19"), Asked::Part(10, 10));
        assert_eq!(asked("bytes=90-500"), Asked::Part(90, 10));
        assert_eq!(asked("bytes=-20"), Asked::Part(80, 20));
        assert_eq!(asked("bytes=-500"), Asked::Part(0, 100));
        assert_eq!(asked("bytes=100-"), Asked::Nothing);
        assert_eq!(asked("bytes=-0"), Asked::Nothing);
        for odd in ["bytes=20-10", "bytes=0-1,5-6", "bytes=a-b", "items=0-1"] {
            assert_eq!(asked(odd), Asked::All, "{odd}");
        }
        assert_eq!(asked_range(Some("bytes=0-"), 0), Asked::Nothing);
    }

    #[test]
    fn sends_no_more_than_asked_for() {
        let (sender, mut chunks) = Chunks::new(|| {});
        pump(&b"0123456789"[..], 4, &sender);
        drop(sender);
        let chunk = chunks.receiver.blocking_recv();
        assert_eq!(&chunk.unwrap().unwrap()[..], b"0123");
        assert!(chunks.receiver.blocking_recv().is_none());
    }
}
