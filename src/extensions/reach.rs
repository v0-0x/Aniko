//! Where extensions may go: only to the internet, never to programs on this
//! computer or in this home, such as the torrent client. A plugin may only go
//! where its manifest says.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use url::{Host, Url};

use crate::util::{Error, Result};

/// Every plugin may read from these, also without asking for it.
const READABLE: [&str; 14] = [
    "api.github.com",
    "raw.githubusercontent.com",
    "shikimori.one",
    "anilist.co",
    "graphql.anilist.co",
    "myanimelist.net",
    "*.myanimelist.net",
    "trakt.tv",
    "*.trakt.tv",
    "kitsu.io",
    "api.simkl.com",
    "simkl.com",
    "*.gstatic.com",
    "*.googleapis.com",
];

/// Where one extension may go.
#[derive(Debug, Clone, Default)]
pub struct Reach {
    /// The places a plugin asked for; without them it's all of the internet.
    asked_for: Option<Vec<Place>>,
}

impl Reach {
    pub fn only(domains: &[String]) -> Self {
        Self {
            asked_for: Some(domains.iter().map(|d| Place::new(d)).collect()),
        }
    }

    /// Refuses an address that's out of reach. Reading is getting it, or only
    /// asking for its headers.
    pub fn check(&self, url: &Url, is_reading: bool) -> Result<()> {
        let host = host(url)?;
        let Some(asked_for) = &self.asked_for else {
            return Ok(());
        };
        let is_asked_for = asked_for.iter().any(|place| place.has(&host, url.path()));
        let is_readable = || {
            READABLE
                .iter()
                .any(|p| Place::new(p).has(&host, url.path()))
        };
        if is_asked_for || (is_reading && is_readable()) {
            return Ok(());
        }
        Err(Error(format!("it wasn't allowed to reach {host}")))
    }

    /// Whether it's asking AniList something, which takes even that as a
    /// `POST`. With a login of its own the plugin could hand things out.
    pub fn is_question_for_anilist<'a>(
        url: &Url,
        method: &str,
        headers: impl IntoIterator<Item = &'a str>,
        body: &[u8],
    ) -> bool {
        let is_login = |name: &str| {
            name.eq_ignore_ascii_case("authorization") || name.eq_ignore_ascii_case("cookie")
        };
        let has_change = || {
            String::from_utf8_lossy(body)
                .to_lowercase()
                .contains("mutation")
        };
        method == "POST"
            && url.host_str() == Some("graphql.anilist.co")
            && !headers.into_iter().any(is_login)
            && !has_change()
    }
}

/// A site, or a part of it, as manifests write them: `example.com`,
/// `*.example.com`, `https://example.com/api/`.
#[derive(Debug, Clone)]
struct Place {
    /// Without the `*.`.
    host: String,
    has_subdomains: bool,
    /// All below it when it ends with a slash, or else only itself.
    path: String,
}

impl Place {
    fn new(rule: &str) -> Self {
        let rule = rule.trim().to_lowercase();
        let rule = rule.split_once("://").map_or(&*rule, |(_, rest)| rest);
        let at = rule.find('/').unwrap_or(rule.len());
        let (host, path) = rule.split_at(at);
        let path = if path.is_empty() { "/" } else { path };
        let host = host.split(':').next().unwrap_or("");
        let base = host.strip_prefix("*.");
        Self {
            host: base.unwrap_or(host).to_owned(),
            has_subdomains: base.is_some(),
            path: path.to_owned(),
        }
    }

    /// The path is as [`Url`] has it, without any `..`.
    fn has(&self, host: &str, path: &str) -> bool {
        let parent = host.strip_suffix(&*self.host);
        let is_below = parent.is_some_and(|parent| parent.ends_with('.'));
        let is_host = self.host == "*" || host == self.host || (self.has_subdomains && is_below);
        let path = path.to_lowercase();
        let is_path = if self.path.ends_with('/') {
            format!("{path}/").starts_with(&self.path)
        } else {
            path.trim_end_matches('/') == self.path
        };
        is_host && is_path
    }
}

fn not_public() -> Error {
    Error::new("extensions may only reach the internet")
}

/// The host of an address that may be on the internet, in small letters.
pub fn host(url: &Url) -> Result<String> {
    if !matches!(url.scheme(), "http" | "https") {
        return Err(Error(format!("“{url}” isn't the address of a website")));
    }
    let name = match url.host() {
        Some(Host::Domain(name)) => name.trim_end_matches('.').to_lowercase(),
        Some(Host::Ipv4(ip)) if !is_private(ip.into()) => return Ok(ip.to_string()),
        Some(Host::Ipv6(ip)) if !is_private(ip.into()) => return Ok(ip.to_string()),
        _ => return Err(not_public()),
    };
    let is_here = |end: &&str| name == **end || name.ends_with(&format!(".{end}"));
    if ["localhost", "local", "lan", "internal"]
        .iter()
        .any(|end| is_here(&end))
    {
        return Err(not_public());
    }
    Ok(name)
}

/// What a name was found to be, if that's on the internet. Any private address
/// means the name is of something here.
pub fn public(found: impl IntoIterator<Item = SocketAddr>) -> Result<Vec<SocketAddr>> {
    let found: Vec<_> = found.into_iter().collect();
    if found.iter().any(|address| is_private(address.ip())) {
        return Err(not_public());
    }
    Ok(found)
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

    fn url(url: &str) -> Url {
        url.parse().unwrap()
    }

    #[test]
    fn keeps_out_of_the_home() {
        for home in [
            "http://127.0.0.1:8080/",
            "http://0x7f.1/",
            "http://localhost/",
            "http://localhost./",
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
            "file:///etc/passwd",
        ] {
            assert!(host(&url(home)).is_err(), "{home}");
        }
        for site in [
            "https://example.com/",
            "http://1.1.1.1/",
            "http://[2606:4700::1]/",
        ] {
            assert!(host(&url(site)).is_ok(), "{site}");
        }
        let found = ["1.1.1.1:80", "127.0.0.1:80"].map(|a| a.parse().unwrap());
        assert!(public(found).is_err());
        assert!(public([found[0]]).is_ok());
    }

    #[test]
    fn keeps_plugins_where_they_may_go() {
        let asked_for = [
            "*.a.example",
            "https://b.example/api/",
            "c.example:443",
            "d.example/one",
        ];
        let reach = Reach::only(&asked_for.map(str::to_owned));
        let writes = |address| reach.check(&url(address), false).is_ok();
        assert!(writes("https://x.a.example/y") && writes("https://a.example/"));
        assert!(!writes("https://nota.example/"));
        assert!(writes("https://b.example/api") && writes("https://b.example/api/v1"));
        assert!(!writes("https://b.example/api/../admin") && !writes("https://b.example/apis"));
        assert!(writes("http://C.example/") && writes("https://d.example/one"));
        assert!(!writes("https://d.example/one/two"));
        assert!(!writes("https://api.github.com/"));
        assert!(reach.check(&url("https://api.github.com/x"), true).is_ok());
        let all = Reach::only(&["*".to_owned()]);
        assert!(all.check(&url("https://any.example/"), false).is_ok());
        assert!(all.check(&url("http://127.0.0.1/"), true).is_err());
    }

    #[test]
    fn lets_plugins_ask_anilist() {
        let anilist = url("https://graphql.anilist.co/");
        let asks = |headers: &[&'static str], body: &str| {
            let headers = headers.iter().copied();
            Reach::is_question_for_anilist(&anilist, "POST", headers, body.as_bytes())
        };
        assert!(asks(&["Content-Type"], "query { Media }"));
        assert!(!asks(&["authorization"], "query { Media }"));
        assert!(!asks(&[], "Mutation { SaveMediaListEntry }"));
    }
}
