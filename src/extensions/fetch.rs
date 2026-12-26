//! Requests of extensions. They may only go to the internet: never to
//! programs on this computer or in this home, such as the torrent client.

use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv6Addr};
use std::sync::LazyLock;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use ureq::config::Config;
use ureq::http::{Method, Request, Uri};
use ureq::tls::{RootCerts, TlsConfig};
use ureq::unversioned::resolver::{DefaultResolver, ResolvedSocketAddrs, Resolver};
use ureq::unversioned::transport::{ConnectionDetails, Connector, DefaultConnector, NextTimeout};
use ureq::{Agent, Proxy, ResponseExt};

use crate::util::http::stop_offline;
use crate::util::{Error, Result};

const TIMEOUT: Duration = Duration::from_secs(35);
const MAX_BODY: u64 = 64 << 20;
/// Many sites only answer browsers.
const BROWSER: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/140.0.0.0 Safari/537.36";

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Ask {
    pub url: String,
    pub method: String,
    pub headers: BTreeMap<String, String>,
    /// In seconds.
    pub timeout: Option<u64>,
    /// `manual` and `error` don't follow them.
    pub redirect: String,
}

/// An answer without its body.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Answer {
    status: u16,
    status_text: &'static str,
    method: String,
    url: String,
    redirected: bool,
    headers: BTreeMap<String, String>,
    raw_headers: BTreeMap<String, Vec<String>>,
    cookies: BTreeMap<String, String>,
    content_type: String,
}

/// An agent for one extension: others don't see its cookies.
pub fn agent() -> Agent {
    let tls = TlsConfig::builder().root_certs(RootCerts::PlatformVerifier);
    let config = Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .max_redirects_will_error(false)
        .user_agent(BROWSER)
        .middleware(stop_offline)
        .tls_config(tls.build())
        .build();
    let gate = Gate {
        proxy: config.proxy().cloned(),
    };
    let names = PublicOnly {
        names: DefaultResolver::default(),
        gate: gate.clone(),
    };
    Agent::with_parts(config, gate.chain(DefaultConnector::default()), names)
}

pub fn fetch(agent: &Agent, ask: Ask, body: Vec<u8>) -> Result<(Answer, Vec<u8>)> {
    let failed = |e: ureq::Error| Error(format!("{}: {}", ask.url, Error::from(e)));
    let uri: Uri = ask.url.parse().map_err(|_| not_an_address(&ask.url))?;
    let method: Method = ask
        .method
        .parse()
        .map_err(|_| Error(format!("{} isn't a kind of request", ask.method)))?;
    let mut request = Request::builder().method(&method).uri(uri);
    // The host is the address's: another could lead to another site.
    let headers = ask.headers.iter();
    for (name, value) in headers.filter(|(name, _)| !name.eq_ignore_ascii_case("host")) {
        request = request.header(name, value);
    }
    if !ask.headers.keys().any(|k| k.eq_ignore_ascii_case("accept")) {
        request = request.header("Accept", "*/*");
    }
    let follows = !matches!(ask.redirect.as_str(), "manual" | "error");
    let timeout = ask.timeout.map_or(TIMEOUT, Duration::from_secs);
    let request = request
        .body(body)
        .map_err(|e| Error(format!("{}: {e}", ask.url)))?;
    let request = agent
        .configure_request(request)
        .timeout_global(Some(timeout))
        .max_redirects(if follows { 10 } else { 0 })
        .allow_non_standard_methods(true)
        .build();
    let mut response = agent.run(request).map_err(failed)?;
    let status = response.status();
    if ask.redirect == "error" && status.is_redirection() {
        return Err(Error(format!("{}: it leads elsewhere", ask.url)));
    }

    let mut raw_headers = BTreeMap::<String, Vec<String>>::new();
    for (name, value) in response.headers() {
        let value = String::from_utf8_lossy(value.as_bytes()).into_owned();
        raw_headers
            .entry(proper_name(name.as_str()))
            .or_default()
            .push(value);
    }
    let headers: BTreeMap<_, _> = raw_headers
        .iter()
        .map(|(name, values)| (name.clone(), values[0].clone()))
        .collect();
    let cookies = raw_headers.get("Set-Cookie").into_iter().flatten();
    let cookies = cookies
        .filter_map(|c| c.split(';').next()?.split_once('='))
        .map(|(name, value)| (name.trim().to_owned(), value.trim().to_owned()))
        .collect();
    let url = response.get_uri().to_string();
    let answer = Answer {
        status: status.as_u16(),
        status_text: status.canonical_reason().unwrap_or(""),
        method: method.to_string(),
        redirected: url.trim_end_matches('/') != ask.url.trim_end_matches('/'),
        url,
        content_type: headers.get("Content-Type").cloned().unwrap_or_default(),
        headers,
        raw_headers,
        cookies,
    };
    let body = response.body_mut().with_config().limit(MAX_BODY);
    Ok((answer, body.read_to_vec().map_err(failed)?))
}

/// A picture an extension gave the address of.
pub fn picture(url: &str, headers: &BTreeMap<String, String>) -> Result<Vec<u8>> {
    static AGENT: LazyLock<Agent> = LazyLock::new(agent);
    let mut headers = headers.clone();
    let accepts = "image/webp,image/png,image/jpeg,image/*;q=0.8";
    headers.insert("Accept".to_owned(), accepts.to_owned());
    let ask = Ask {
        url: url.to_owned(),
        method: "GET".to_owned(),
        headers,
        ..Ask::default()
    };
    let (answer, bytes) = fetch(&AGENT, ask, Vec::new())?;
    match answer.status {
        200 => Ok(bytes),
        status => Err(Error(format!("the site answered {status}"))),
    }
}

fn not_an_address(url: &str) -> Error {
    Error(format!("“{url}” isn't an address"))
}

/// `content-type` the way it's usually written, as extensions look for it.
fn proper_name(name: &str) -> String {
    let parts = name.split('-').map(|part| {
        let (first, rest) = part.split_at(part.len().min(1));
        first.to_uppercase() + rest
    });
    parts.collect::<Vec<_>>().join("-")
}

// --- where they may go ---------------------------------------------------------

/// Asked before anything is connected to, also what an address leads to.
/// Behind a proxy that's the only check: names are looked up there.
#[derive(Debug, Clone)]
struct Gate {
    /// The user's own, which is often on this computer.
    proxy: Option<Proxy>,
}

impl Gate {
    fn is_proxy(&self, uri: &Uri) -> bool {
        let is_it = |proxy: &Proxy| {
            let port = uri.port_u16().unwrap_or(80);
            uri.host() == Some(proxy.host()) && port == proxy.port()
        };
        self.proxy.as_ref().is_some_and(is_it)
    }
}

impl Connector for Gate {
    type Out = ();

    fn connect(
        &self,
        details: &ConnectionDetails<'_>,
        _: Option<()>,
    ) -> Result<Option<()>, ureq::Error> {
        if !self.is_proxy(details.uri) {
            check_host(details.uri)?;
        }
        Ok(None)
    }
}

/// Looks up names as usual, but only finds public addresses.
#[derive(Debug)]
struct PublicOnly {
    names: DefaultResolver,
    gate: Gate,
}

impl Resolver for PublicOnly {
    fn resolve(
        &self,
        uri: &Uri,
        config: &Config,
        timeout: NextTimeout,
    ) -> Result<ResolvedSocketAddrs, ureq::Error> {
        let found = self.names.resolve(uri, config, timeout)?;
        // Any private one means the name is of something here.
        let is_here = found.iter().any(|address| is_private(address.ip()));
        if is_here && !self.gate.is_proxy(uri) {
            return Err(not_public());
        }
        Ok(found)
    }
}

fn not_public() -> ureq::Error {
    let kind = std::io::ErrorKind::PermissionDenied;
    let text = "extensions may only reach the internet";
    ureq::Error::Io(std::io::Error::new(kind, text))
}

/// Refuses addresses that are plainly not on the internet.
fn check_host(uri: &Uri) -> Result<(), ureq::Error> {
    let host = uri.host().unwrap_or("").trim_matches(['[', ']', '.']);
    let is_ip_here = host.parse().is_ok_and(is_private);
    let is_name_here = [".localhost", ".local", ".lan", ".internal"]
        .iter()
        .any(|end| host.to_lowercase().ends_with(end));
    if is_ip_here || is_name_here || host.eq_ignore_ascii_case("localhost") {
        return Err(not_public());
    }
    Ok(())
}

fn is_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_multicast()
                || a == 0
                // Shared by a provider's customers.
                || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(ip) => match embedded(ip) {
            Some(ip) => is_private(ip),
            None => {
                ip.is_loopback()
                    || ip.is_unspecified()
                    || ip.is_multicast()
                    || ip.is_unique_local()
                    || ip.is_unicast_link_local()
            }
        },
    }
}

/// The IPv4 address written as an IPv6 one.
fn embedded(ip: Ipv6Addr) -> Option<IpAddr> {
    let [a, b, ..] = ip.segments();
    let is_nat64 = (a, b) == (0x64, 0xff9b);
    let last = || {
        let [.., w, x, y, z] = ip.octets();
        IpAddr::from([w, x, y, z])
    };
    let mapped = ip.to_ipv4_mapped().map(IpAddr::V4);
    mapped.or_else(|| is_nat64.then(last))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_out_of_the_home() {
        for url in [
            "http://127.0.0.1:8080/",
            "http://localhost/",
            "http://api.localhost/",
            "http://192.168.1.1/",
            "http://10.1.2.3/",
            "http://169.254.169.254/latest",
            "http://0.0.0.0/",
            "http://[::1]/",
            "http://[::ffff:127.0.0.1]/",
            "http://[64:ff9b::7f00:1]/",
            "http://[fd00::1]/",
            "http://nas.local/",
        ] {
            assert!(check_host(&url.parse().unwrap()).is_err(), "{url}");
        }
        for url in [
            "https://example.com/",
            "http://1.1.1.1/",
            "http://[2606:4700::1]/",
        ] {
            assert!(check_host(&url.parse().unwrap()).is_ok(), "{url}");
        }
    }

    #[test]
    fn goes_through_a_proxy_that_is_here() {
        let gate = Gate {
            proxy: Proxy::new("http://127.0.0.1:3128").ok(),
        };
        assert!(gate.is_proxy(&"http://127.0.0.1:3128/".parse().unwrap()));
        assert!(!gate.is_proxy(&"http://127.0.0.1:8080/".parse().unwrap()));
    }

    #[test]
    fn writes_headers_as_usual() {
        assert_eq!(proper_name("content-type"), "Content-Type");
        assert_eq!(proper_name("x-ratelimit--a"), "X-Ratelimit--A");
    }
}
