//! What's downloaded from a torrent at an address on this computer, for an
//! mpv with a window of its own: it can't read from inside Sabiko.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::ops::Range;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::thread;
use std::time::Duration;

use crate::player::Source;
use crate::util::{Error, Result};

/// How long a request may take to arrive, and how long it may be.
const ASKS_WITHIN: Duration = Duration::from_secs(10);
const LONGEST_REQUEST: u64 = 16 * 1024;

/// Opens the video again, for each place it's read from.
type Open = Box<dyn Fn() -> Option<Arc<dyn Source>> + Send + Sync>;

/// Serves a video until it's dropped.
pub struct Served {
    at: SocketAddr,
    server: Arc<Server>,
}

struct Server {
    /// Only mpv is told it: nothing else on this computer finds the video.
    path: String,
    open: Open,
    is_over: AtomicBool,
    /// Those that may be waiting for something to be downloaded.
    readers: Mutex<Vec<Weak<dyn Source>>>,
}

impl Served {
    pub fn start(open: Open) -> Result<Self> {
        let mut key = [0; 16];
        getrandom::fill(&mut key).map_err(|e| Error(e.to_string()))?;
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let served = Self {
            at: listener.local_addr()?,
            server: Arc::new(Server {
                path: format!("/{:032x}", u128::from_ne_bytes(key)),
                open,
                is_over: AtomicBool::new(false),
                readers: Mutex::default(),
            }),
        };
        let server = Arc::clone(&served.server);
        thread::spawn(move || {
            for connection in listener.incoming().flatten() {
                if server.is_over.load(Ordering::Acquire) {
                    return;
                }
                let server = Arc::clone(&server);
                // It fails when mpv hangs up, to go on somewhere else.
                thread::spawn(move || server.answer(&connection));
            }
        });
        Ok(served)
    }

    pub fn address(&self) -> String {
        format!("http://{}{}", self.at, self.server.path)
    }
}

impl Drop for Served {
    fn drop(&mut self) {
        self.server.is_over.store(true, Ordering::Release);
        for reader in self.server.readers().iter().filter_map(Weak::upgrade) {
            reader.cancel();
        }
        // Wakes the thread that waits for connections.
        let _ = TcpStream::connect(self.at);
    }
}

impl Server {
    fn readers(&self) -> MutexGuard<'_, Vec<Weak<dyn Source>>> {
        self.readers.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn answer(&self, mut connection: &TcpStream) -> io::Result<()> {
        connection.set_read_timeout(Some(ASKS_WITHIN))?;
        let mut request = BufReader::new(Read::take(connection, LONGEST_REQUEST));
        let mut line = String::new();
        request.read_line(&mut line)?;
        let is_known = line.split(' ').nth(1) == Some(&self.path);
        // All of it is read before any answer: closing a connection with
        // something left in it takes the answer away.
        let mut asked = None;
        loop {
            line.clear();
            // An empty line is the end.
            if request.read_line(&mut line)? <= 2 {
                break;
            }
            if let Some((name, value)) = line.split_once(':')
                && name.eq_ignore_ascii_case("range")
            {
                asked = Some(value.to_owned());
            }
        }
        let reader = is_known.then(|| (self.open)()).flatten();
        let Some(reader) = reader else {
            return connection.write_all(b"HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n");
        };
        {
            let mut readers = self.readers();
            readers.retain(|r| r.strong_count() > 0);
            readers.push(Arc::downgrade(&reader));
        }
        let size = reader.size();
        let part = asked.and_then(|range| asked_part(&range, size));
        let status = match &part {
            Some(part) => {
                let last = part.end - 1;
                format!(
                    "206 Partial Content\r\nContent-Range: bytes {}-{last}/{size}",
                    part.start
                )
            }
            None => "200 OK".to_owned(),
        };
        let part = part.unwrap_or(0..size);
        let length = part.end - part.start;
        write!(
            connection,
            "HTTP/1.1 {status}\r\nAccept-Ranges: bytes\r\nContent-Length: {length}\r\n\
             Connection: close\r\n\r\n"
        )?;
        reader.seek(part.start)?;
        let mut left = length;
        let mut buffer = vec![0; 64 * 1024];
        while left > 0 && !self.is_over.load(Ordering::Acquire) {
            let most = buffer
                .len()
                .min(usize::try_from(left).unwrap_or(usize::MAX));
            let read = reader.read(&mut buffer[..most])?;
            if read == 0 {
                break;
            }
            connection.write_all(&buffer[..read])?;
            left -= read as u64;
        }
        Ok(())
    }
}

/// Which bytes are asked for, like `bytes=100-` or `bytes=100-199`.
fn asked_part(value: &str, size: u64) -> Option<Range<u64>> {
    let (first, last) = value.trim().strip_prefix("bytes=")?.split_once('-')?;
    let first = first.parse().ok()?;
    let last = last
        .parse()
        .map_or(size, |last: u64| last.saturating_add(1));
    let part = first..last.min(size);
    (!part.is_empty()).then_some(part)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Bytes(Mutex<u64>);

    impl Source for Bytes {
        fn read(&self, buffer: &mut [u8]) -> io::Result<usize> {
            let mut at = self.0.lock().unwrap();
            // As little at once as a download may have.
            let n = buffer.len().min(1000).min((self.size() - *at) as usize);
            for byte in &mut buffer[..n] {
                *byte = (*at % 251) as u8;
                *at += 1;
            }
            Ok(n)
        }

        fn seek(&self, to: u64) -> io::Result<u64> {
            *self.0.lock().unwrap() = to;
            Ok(to)
        }

        fn size(&self) -> u64 {
            5000
        }

        fn cancel(&self) {}
    }

    fn get(address: &str, range: &str) -> (String, Vec<u8>) {
        let rest = address.strip_prefix("http://").unwrap();
        let (host, path) = rest.split_once('/').unwrap();
        let mut connection = TcpStream::connect(host).unwrap();
        write!(connection, "GET /{path} HTTP/1.1\r\n{range}\r\n").unwrap();
        let mut answer = Vec::new();
        connection.read_to_end(&mut answer).unwrap();
        let end = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
        let body = answer.split_off(end + 4);
        (String::from_utf8(answer).unwrap(), body)
    }

    #[test]
    fn serves_what_is_asked_for() {
        let open = || Some(Arc::new(Bytes(Mutex::new(0))) as Arc<dyn Source>);
        let served = Served::start(Box::new(open)).unwrap();
        let address = served.address();

        let (head, body) = get(&address, "");
        assert!(head.starts_with("HTTP/1.1 200 OK"));
        assert_eq!(body.len(), 5000);
        let (head, body) = get(&address, "Range: bytes=4990-\r\n");
        assert!(head.contains("Content-Range: bytes 4990-4999/5000"));
        assert_eq!(body[0], (4990 % 251) as u8);
        assert_eq!(body.len(), 10);
        assert_eq!(get(&address, "Range: bytes=10-19\r\n").1.len(), 10);

        let other = format!("{address}x");
        assert!(get(&other, "").0.starts_with("HTTP/1.1 404"));
        let at = served.at;
        drop(served);
        // The thread may still be on its way out.
        thread::sleep(Duration::from_millis(200));
        assert!(TcpStream::connect(at).is_err());
    }
}
