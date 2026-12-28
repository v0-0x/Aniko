//! What an extension's browser goes to the internet through: a proxy on this
//! computer that leads to nothing else. The pages it opens can't reach what
//! runs here or in this home either.

use std::io;
use std::sync::Arc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use tokio::io::{AsyncReadExt, AsyncWriteExt, copy_bidirectional};
use tokio::net::{TcpListener, TcpStream, lookup_host};
use tokio::task::JoinHandle;
use url::Url;

use crate::extensions::fetch;
use crate::extensions::reach::{self, Reach};
use crate::util::http::check_online;
use crate::util::{Error, Result};

/// The most the start of a request may take.
const MAX_HEAD: usize = 64 << 10;

pub struct Guard {
    pub port: u16,
    task: JoinHandle<()>,
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Where a guard leads: anything on the internet that `reach` has, of which
/// only the host is known. Told of what it stops.
#[derive(Clone)]
pub struct Way {
    pub reach: Reach,
    pub stopped: Arc<dyn Fn(&Url) + Send + Sync>,
}

impl Default for Way {
    fn default() -> Self {
        Self {
            reach: Reach::default(),
            stopped: Arc::new(|_| {}),
        }
    }
}

impl Guard {
    pub fn start(way: Way) -> Result<Self> {
        let runtime = fetch::runtime()?;
        let listener = runtime.block_on(TcpListener::bind(("127.0.0.1", 0)))?;
        let port = listener.local_addr()?.port();
        let task = runtime.spawn(async move {
            while let Ok((browser, _)) = listener.accept().await {
                let way = way.clone();
                tokio::spawn(async move {
                    // The browser says it itself when a page doesn't load.
                    let _ = pass_on(browser, &way).await;
                });
            }
        });
        Ok(Self { port, task })
    }
}

/// The start of a request to a proxy.
#[derive(Debug, PartialEq)]
struct Head {
    /// Where it's to go.
    url: Url,
    /// It wants a tunnel, for a connection that's encrypted.
    is_tunnel: bool,
    /// What's sent on, to the site itself.
    request: String,
}

impl Head {
    fn read(head: &str) -> Option<Self> {
        let mut lines = head.split("\r\n");
        let mut first = lines.next()?.split(' ');
        let (method, target) = (first.next()?, first.next()?);
        if method == "CONNECT" {
            return Some(Self {
                url: format!("https://{target}").parse().ok()?,
                is_tunnel: true,
                request: String::new(),
            });
        }
        let url: Url = target.parse().ok()?;
        let path = &url[url::Position::BeforePath..url::Position::AfterQuery];
        // Only one request a connection: the next may be for another site.
        let is_kept = |line: &&str| {
            let name = line.split(':').next().unwrap_or("").to_lowercase();
            !matches!(
                &*name,
                "connection" | "proxy-connection" | "proxy-authorization"
            )
        };
        let mut request = format!("{method} {path} HTTP/1.1\r\n");
        for line in lines.filter(|l| !l.is_empty()).filter(is_kept) {
            request += line;
            request += "\r\n";
        }
        request += "Connection: close\r\n\r\n";
        Some(Self {
            url,
            is_tunnel: false,
            request,
        })
    }
}

async fn pass_on(mut browser: TcpStream, way: &Way) -> io::Result<()> {
    let mut start = Vec::new();
    let end = loop {
        if browser.read_buf(&mut start).await? == 0 || start.len() > MAX_HEAD {
            return Ok(());
        }
        if let Some(at) = start.windows(4).position(|w| w == b"\r\n\r\n") {
            break at + 4;
        }
    };
    let Some(head) = Head::read(&String::from_utf8_lossy(&start[..end])) else {
        return refuse(&mut browser, "400 Bad Request").await;
    };
    let host = reach::host(&head.url);
    let Ok(host) = host.and_then(|host| way.reach.check_host(&host).map(|()| host)) else {
        (way.stopped)(&head.url);
        return refuse(&mut browser, "403 Forbidden").await;
    };
    let Ok(mut site) = connect(&head, host).await else {
        return refuse(&mut browser, "502 Bad Gateway").await;
    };
    if head.is_tunnel {
        browser.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await?;
    } else {
        site.write_all(head.request.as_bytes()).await?;
    }
    site.write_all(&start[end..]).await?;
    copy_bidirectional(&mut browser, &mut site).await?;
    Ok(())
}

async fn refuse(browser: &mut TcpStream, status: &str) -> io::Result<()> {
    let answer = format!("HTTP/1.1 {status}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    browser.write_all(answer.as_bytes()).await
}

/// Connects to a site if it's on the internet, or to what leads there.
async fn connect(head: &Head, host: String) -> Result<TcpStream> {
    check_online()?;
    let port = head.url.port_or_known_default().unwrap_or(443);
    let proxy = ureq::Proxy::try_from_env();
    let is_direct = |proxy: &ureq::Proxy| {
        let uri = head.url.as_str().parse();
        uri.is_ok_and(|uri| proxy.is_no_proxy(&uri))
    };
    if let Some(proxy) = proxy.filter(|proxy| !is_direct(proxy)) {
        return through(&proxy, &host, port).await;
    }
    let found = lookup_host((&*host, port)).await?;
    let found = reach::public(found)?;
    Ok(TcpStream::connect(&found[..]).await?)
}

/// Has the user's own proxy lead there.
async fn through(proxy: &ureq::Proxy, host: &str, port: u16) -> Result<TcpStream> {
    let mut stream = TcpStream::connect((proxy.host(), proxy.port())).await?;
    let host = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    let mut ask = format!("CONNECT {host} HTTP/1.1\r\nHost: {host}\r\n");
    if let Some(name) = proxy.username() {
        let login = format!("{name}:{}", proxy.password().unwrap_or(""));
        ask += &format!("Proxy-Authorization: Basic {}\r\n", STANDARD.encode(login));
    }
    ask += "\r\n";
    stream.write_all(ask.as_bytes()).await?;
    // One at a time: what comes after the answer is the site's.
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        answer.push(stream.read_u8().await?);
        if answer.len() > MAX_HEAD {
            return Err(Error::new("The proxy said too much."));
        }
    }
    let answer = String::from_utf8_lossy(&answer);
    if answer.split(' ').nth(1) != Some("200") {
        return Err(Error::new("The proxy doesn't lead there."));
    }
    Ok(stream)
}

#[cfg(test)]
mod tests {
    use std::io::{Read, Write};

    use super::*;

    #[test]
    fn reads_what_the_browser_asks() {
        let tunnel = Head::read("CONNECT a.example:8443 HTTP/1.1\r\nHost: a.example\r\n\r\n");
        let tunnel = tunnel.unwrap();
        assert!(tunnel.is_tunnel && tunnel.url.port() == Some(8443));
        let plain = "GET http://a.example/b?c=1 HTTP/1.1\r\nHost: a.example\r\n\
                     Proxy-Connection: keep-alive\r\nAccept: */*\r\n\r\n";
        let plain = Head::read(plain).unwrap();
        assert_eq!(
            plain.request,
            "GET /b?c=1 HTTP/1.1\r\nHost: a.example\r\nAccept: */*\r\nConnection: close\r\n\r\n"
        );
        assert_eq!(Head::read("nonsense"), None);
    }

    #[test]
    fn leads_nowhere_in_the_home() {
        let guard = Guard::start(Way::default()).unwrap();
        for target in ["127.0.0.1:80", "localhost:631", "[::1]:22", "nas.local:443"] {
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", guard.port)).unwrap();
            write!(stream, "CONNECT {target} HTTP/1.1\r\n\r\n").unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            assert!(answer.starts_with("HTTP/1.1 403"), "{target}: {answer}");
        }
    }

    #[test]
    fn leads_only_where_a_plugin_may_go() {
        let (tell, told) = std::sync::mpsc::channel();
        let way = Way {
            reach: Reach::only(&["a.example".to_owned()]),
            stopped: Arc::new(move |url| drop(tell.send(url.to_string()))),
        };
        let guard = Guard::start(way).unwrap();
        let ask = |request: &str| {
            let mut stream = std::net::TcpStream::connect(("127.0.0.1", guard.port)).unwrap();
            write!(stream, "{request} HTTP/1.1\r\n\r\n").unwrap();
            let mut answer = String::new();
            stream.read_to_string(&mut answer).unwrap();
            answer
        };
        for request in ["CONNECT evil.example:443", "GET http://evil.example/?a"] {
            assert!(ask(request).starts_with("HTTP/1.1 403"), "{request}");
            assert!(told.try_recv().unwrap().contains("evil.example"));
        }
        // That's allowed, but isn't there.
        assert!(ask("CONNECT a.example:443").starts_with("HTTP/1.1 502"));
        assert!(told.try_recv().is_err());
    }
}
