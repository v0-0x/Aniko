//! Where extensions may go: only to the internet, never to programs on this
//! computer or in this home, such as the torrent client. A plugin may only go
//! where its manifest says.

use std::net::{IpAddr, Ipv6Addr, SocketAddr};

use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use url::{Host, Url};

use crate::server::home;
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

/// Where the pictures of anime are that plugins get the addresses of.
const PICTURES: [&str; 5] = [
    "*.anilist.co",
    "artworks.thetvdb.com",
    "image.tmdb.org",
    "media.kitsu.app",
    "i.ytimg.com",
];

/// What would end a part of a page's policy, or of the attribute it's in.
const IN_POLICY: AsciiSet = CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'\'')
    .add(b'&')
    .add(b',')
    .add(b';')
    .add(b'?')
    .add(b'#');

fn is_one_of(places: &[&str], host: &str, path: &str) -> bool {
    places.iter().any(|place| Place::new(place).has(host, path))
}

/// Whether a manifest means all of the internet with that, however it's
/// written.
pub fn is_everywhere(rule: &str) -> bool {
    let place = Place::new(rule);
    place.host == "*" || place.has_subdomains && !place.host.contains('.')
}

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
        if is_asked_for || (is_reading && is_one_of(&READABLE, &host, url.path())) {
            return Ok(());
        }
        Err(refused(&host))
    }

    /// The same for a picture it shows.
    pub fn check_picture(&self, url: &Url) -> Result<()> {
        let is_known = |host: String| is_one_of(&PICTURES, &host, url.path());
        if host(url).is_ok_and(is_known) {
            return Ok(());
        }
        self.check(url, true)
    }

    /// The same for a connection of one of its pages, of which only the host
    /// is known. What it's for is up to the page's [`Self::policy`].
    pub fn check_host(&self, host: &str) -> Result<()> {
        let Some(asked_for) = &self.asked_for else {
            return Ok(());
        };
        let places = READABLE.iter().chain(&PICTURES).map(|p| Place::new(p));
        let mut places = places.chain(asked_for.iter().cloned());
        if places.any(|place| place.has_host(host)) {
            return Ok(());
        }
        Err(refused(host))
    }

    /// What a page of its own may load, as pages are told: anything from the
    /// places it asked for, and from those that everyone may read only what
    /// can't be told anything.
    pub fn policy(&self) -> String {
        let sources = |places: &mut dyn Iterator<Item = Place>, scheme: &str| {
            let sources = places.filter_map(|place| place.source(scheme));
            sources.fold(String::new(), |all, one| all + " " + &one)
        };
        let known = |places: &[&str]| {
            let places = places.iter().map(|p| Place::new(p));
            sources(&mut { places }, "http")
        };
        let asked_for = self.asked_for.as_deref().unwrap_or_default();
        let own = sources(&mut asked_for.iter().cloned(), "http");
        let sockets = sources(&mut asked_for.iter().cloned(), "ws");
        let (readable, pictures) = (known(&READABLE), known(&PICTURES));
        let forms = if own.is_empty() { " 'none'" } else { &own };
        format!(
            "default-src data: blob:{own}; connect-src data: blob:{own}{sockets}; form-action{forms}; \
             script-src data: blob: 'unsafe-inline' 'unsafe-eval'{own}{readable}; \
             style-src data: blob: 'unsafe-inline'{own}{readable}; font-src data: blob:{own}{readable}; \
             media-src data: blob:{own}{readable}; img-src data: blob:{own}{readable}{pictures}"
        )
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
    /// Without the `*.`; `*` for any.
    host: String,
    has_subdomains: bool,
    /// As it's written. All below it when it ends with a slash, or else only
    /// itself.
    path: String,
}

impl Place {
    fn new(rule: &str) -> Self {
        let rule = rule.trim();
        let rule = rule.split_once("://").map_or(rule, |(_, rest)| rest);
        let at = rule.find('/').unwrap_or(rule.len());
        let (host, path) = rule.split_at(at);
        let path = if path.is_empty() { "/" } else { path };
        let host = host.split(':').next().unwrap_or("").to_lowercase();
        let base = host.strip_prefix("*.");
        Self {
            host: base.unwrap_or(&host).to_owned(),
            has_subdomains: base.is_some(),
            path: path.to_owned(),
        }
    }

    fn has_host(&self, host: &str) -> bool {
        let parent = host.strip_suffix(&*self.host);
        let is_below = parent.is_some_and(|parent| parent.ends_with('.'));
        self.host == "*" || host == self.host || (self.has_subdomains && is_below)
    }

    /// The path is as [`Url`] has it, without any `..`.
    fn has(&self, host: &str, path: &str) -> bool {
        let (path, own) = (path.to_lowercase(), self.path.to_lowercase());
        let is_path = if own.ends_with('/') {
            format!("{path}/").starts_with(&own)
        } else {
            path.trim_end_matches('/') == own
        };
        self.has_host(host) && is_path
    }

    /// The same as the policies of pages have it. `http` and `ws` stand for
    /// what's encrypted too.
    fn source(&self, scheme: &str) -> Option<String> {
        if self.host == "*" {
            return Some(format!("{scheme}: {scheme}s:"));
        }
        let is_name = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_');
        if self.host.is_empty() || !self.host.chars().all(is_name) {
            return None;
        }
        let path = utf8_percent_encode(&self.path, &IN_POLICY).to_string();
        let at = |host: &str| format!("{scheme}://{host}:*{path}");
        let own = at(&self.host);
        Some(if self.has_subdomains {
            format!("{own} {}", at(&format!("*.{}", self.host)))
        } else {
            own
        })
    }
}

pub fn refused(host: &str) -> Error {
    Error(format!(
        "it wasn't allowed to reach {host}: its manifest doesn't have that domain"
    ))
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
        .any(is_here)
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
    is_closed(ip, home::is_on_a_network_here)
}

/// Whether an address leads to nothing on the internet, or is one of a network
/// that this computer is on.
fn is_closed(ip: IpAddr, is_near: fn(IpAddr) -> bool) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let [a, b, ..] = ip.octets();
            // What VPNs on this computer have sites' names stand for.
            let is_stand_in = a == 198 && (18..20).contains(&b);
            ip.is_loopback()
                || ip.is_private()
                || ip.is_link_local()
                || ip.is_broadcast()
                || ip.is_multicast()
                || a == 0
                // Shared by a provider's customers.
                || (a == 100 && (64..128).contains(&b))
                || (is_near(ip.into()) && !is_stand_in)
        }
        IpAddr::V6(ip) => match embedded(ip) {
            Some(ip) => is_closed(ip, is_near),
            None => {
                ip.is_loopback()
                    || ip.is_unspecified()
                    || ip.is_multicast()
                    || ip.is_unique_local()
                    || ip.is_unicast_link_local()
                    || is_near(ip.into())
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
    fn leads_to_no_neighbor() {
        // As if this computer had 81.2.3.4/24 and 2001:db8:1:2::5/64, which
        // aren't private.
        let is_near = |ip: IpAddr| {
            let ip = ip.to_string();
            ["81.2.3.", "2001:db8:1:2:", "198.18."]
                .iter()
                .any(|net| ip.starts_with(net))
        };
        let is_closed = |ip: &str| is_closed(ip.parse().unwrap(), is_near);
        for near in ["81.2.3.200", "2001:db8:1:2::77", "::ffff:81.2.3.9"] {
            assert!(is_closed(near), "{near}");
        }
        for far in ["81.2.4.4", "2001:db8:1:3::77", "198.18.0.7"] {
            assert!(!is_closed(far), "{far}");
        }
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
    fn knows_all_of_the_internet() {
        for rule in [
            "*",
            " * ",
            "https://*",
            "*/",
            "*:443",
            "*.*",
            "http://*/a",
            "*.com",
        ] {
            assert!(is_everywhere(rule), "{rule}");
        }
        for rule in ["*.a.example", "a.example", "https://a.example/*", ""] {
            assert!(!is_everywhere(rule), "{rule}");
        }
    }

    #[test]
    fn keeps_plugins_pages_where_they_may_go() {
        let reach = Reach::only(&["*.a.example", "https://b.example/Api/"].map(str::to_owned));
        let leads = |host| reach.check_host(host).is_ok();
        assert!(leads("x.a.example") && leads("b.example") && leads("fonts.googleapis.com"));
        assert!(!leads("evil.example"));
        let shows = |address| reach.check_picture(&url(address)).is_ok();
        assert!(shows("https://s4.anilist.co/a.jpg") && shows("https://a.example/a.png"));
        assert!(!shows("https://evil.example/?token") && !shows("http://127.0.0.1/a.png"));

        let policy = reach.policy();
        let part = |name: &str| {
            let mut parts = policy.split("; ");
            parts
                .find_map(|part| part.strip_prefix(name))
                .unwrap()
                .to_owned()
        };
        let own = "http://a.example:*/ http://*.a.example:*/ http://b.example:*/Api/";
        assert_eq!(part("form-action "), own);
        assert_eq!(part("default-src "), format!("data: blob: {own}"));
        assert!(part("connect-src ").contains("ws://b.example:*/Api/"));
        assert!(!part("connect-src ").contains("github"));
        assert!(part("img-src ").contains("http://*.anilist.co:*/"));
        assert!(
            Reach::only(&["*".to_owned()])
                .policy()
                .contains("connect-src data: blob: http: https: ws: wss:")
        );
    }

    #[test]
    fn cant_be_talked_into_another_policy() {
        let odd = [
            "a.example; script-src *",
            "a.example/;img-src *",
            "b.example/&#59; img-src *",
            "\"><script>",
        ];
        let policy = Reach::only(&odd.map(str::to_owned)).policy();
        assert_eq!(
            policy.matches(';').count(),
            Reach::only(&[]).policy().matches(';').count()
        );
        assert!(!policy.contains(['"', '&', '<']) && !policy.contains(" *"));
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
