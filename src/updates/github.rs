//! What GitHub knows of Sabiko's versions.

use std::env;
use std::process::Stdio;
use std::time::Duration;

use serde::Deserialize;
use serde::de::DeserializeOwned;
use ureq::Body;
use ureq::config::RedirectAuthHeaders;
use ureq::http::Response;
use url::form_urlencoded::byte_serialize;

use crate::util::Error;
use crate::util::http::AGENT;
use crate::util::process::{command, find_program};

const API: &str = "https://api.github.com";
const NAME: &str = "v0-0x/anikorust";

/// How long GitHub may take to answer, and to send a file.
const PATIENCE: Duration = Duration::from_secs(25);
const DOWNLOAD: Duration = Duration::from_secs(30 * 60);

const MAX_CHANGES: usize = 30;

pub struct GitHub {
    api: String,
    place: String,
    token: String,
}

/// Why GitHub didn't give what was asked for.
#[derive(Debug)]
pub enum Failure {
    /// Too many requests.
    Limit,
    /// Its answer's status, and what it said.
    Status(u16, String),
    Other(Error),
}

impl From<Error> for Failure {
    fn from(e: Error) -> Self {
        Self::Other(e)
    }
}

impl Failure {
    /// What happened, and what may help.
    pub fn explain(&self) -> (String, String) {
        match self {
            Self::Limit => (
                "GitHub's limit on requests was reached. Sabiko looks again later.".into(),
                "Signing in with the GitHub CLI (gh auth login) raises the limit.".into(),
            ),
            Self::Status(status @ (401 | 404), _) => (
                format!("Sabiko can't read github.com/{NAME} (HTTP {status})."),
                "It's private: sign in with the GitHub CLI (gh auth login) and check again.".into(),
            ),
            Self::Status(status, said) => (format!("GitHub answered HTTP {status}."), said.clone()),
            Self::Other(e) => (
                "Sabiko couldn't look for updates just now. It tries again later.".into(),
                e.to_string(),
            ),
        }
    }
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Commit {
    pub sha: String,
    pub html_url: String,
    commit: Message,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Message {
    message: String,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Release {
    pub tag_name: String,
    pub html_url: String,
    pub prerelease: bool,
    pub assets: Vec<Asset>,
    draft: bool,
}

/// A file of a release.
#[derive(Debug, Clone, Default, PartialEq, Deserialize)]
#[serde(default)]
pub struct Asset {
    id: u64,
    pub name: String,
    pub size: u64,
    /// Its checksum, like `sha256:…`.
    pub digest: Option<String>,
}

impl Release {
    /// The number its tag has after `start`.
    fn number(&self, start: &str) -> Option<Vec<u32>> {
        let number = self.tag_name.strip_prefix(start)?;
        number.split('.').map(|part| part.parse().ok()).collect()
    }
}

/// How one commit is ahead of another.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct Comparison {
    pub status: String,
    pub ahead_by: usize,
    /// The oldest first.
    pub commits: Vec<Commit>,
}

impl GitHub {
    pub fn new() -> Self {
        Self {
            api: API.to_owned(),
            place: format!("/repos/{NAME}"),
            token: token(),
        }
    }

    fn get(&self, path: &str) -> Result<Response<Body>, Failure> {
        self.get_as(path, "application/vnd.github+json", PATIENCE)
    }

    fn get_as(
        &self,
        path: &str,
        kind: &str,
        patience: Duration,
    ) -> Result<Response<Body>, Failure> {
        let url = format!("{}{}{path}", self.api, self.place);
        let mut request = AGENT
            .get(url)
            .header("Accept", kind)
            .header("X-GitHub-Api-Version", "2022-11-28");
        if !self.token.is_empty() {
            request = request.header("Authorization", format!("Bearer {}", self.token));
        }
        // GitHub sends on to where a renamed repository is. Where downloads are,
        // the token isn't sent along.
        let request = request.config().timeout_global(Some(patience));
        let request = request.redirect_auth_headers(RedirectAuthHeaders::SameHost);
        let mut response = request.build().call().map_err(Error::from)?;
        let status = response.status().as_u16();
        if response.status().is_success() {
            return Ok(response);
        }
        let left = response.headers().get("x-ratelimit-remaining");
        if status == 429 || status == 403 && left.is_some_and(|left| left == "0") {
            return Err(Failure::Limit);
        }
        #[derive(Default, Deserialize)]
        struct Said {
            message: String,
        }
        let said: Said = response.body_mut().read_json().unwrap_or_default();
        Err(Failure::Status(status, said.message))
    }

    fn read<T: DeserializeOwned>(&self, path: &str) -> Result<T, Failure> {
        Ok(self
            .get(path)?
            .body_mut()
            .with_config()
            .limit(64 << 20)
            .read_json()
            .map_err(Error::from)?)
    }

    pub fn main_branch(&self) -> Result<String, Failure> {
        #[derive(Deserialize)]
        struct Repository {
            default_branch: String,
        }
        Ok(self.read::<Repository>("")?.default_branch)
    }

    /// The commit a branch or tag is at.
    pub fn commit(&self, name: &str) -> Result<Commit, Failure> {
        // Its slashes stay as they are.
        let name: Vec<String> = name.split('/').map(encoded).collect();
        self.read(&format!("/commits/{}", name.join("/")))
    }

    /// How many commits lead to one: with one on each page, that's how many
    /// pages there are.
    pub fn count_commits(&self, commit: &str) -> Option<usize> {
        let response = self
            .get(&format!("/commits?sha={}&per_page=1", encoded(commit)))
            .ok()?;
        let links = response.headers().get("link")?.to_str().ok()?;
        last_page(links)
    }

    /// What the newest commits up to one changed.
    pub fn newest_changes(&self, commit: &str) -> Result<Vec<String>, Failure> {
        let commit = encoded(commit);
        let commits: Vec<Commit> =
            self.read(&format!("/commits?sha={commit}&per_page={MAX_CHANGES}"))?;
        Ok(first_lines(commits.iter()))
    }

    pub fn compare(&self, base: &str, head: &str) -> Result<Comparison, Failure> {
        self.read(&format!("/compare/{}...{}", encoded(base), encoded(head)))
    }

    /// The newest release whose tag is `start` and a number: one of the betas
    /// only if they count.
    pub fn newest_release(&self, start: &str, betas: bool) -> Result<Option<Release>, Failure> {
        let releases: Vec<Release> = self.read("/releases?per_page=100")?;
        let releases = releases.into_iter().filter(|r| !r.draft);
        Ok(releases
            .filter(|r| betas || !r.prerelease)
            .filter_map(|r| Some((r.number(start)?, r)))
            .max_by(|(a, _), (b, _)| a.cmp(b))
            .map(|(_, release)| release))
    }

    /// A release's file.
    #[cfg(not(target_os = "linux"))]
    pub fn file(&self, asset: &Asset) -> Result<Response<Body>, Failure> {
        let path = format!("/releases/assets/{}", asset.id);
        self.get_as(&path, "application/octet-stream", DOWNLOAD)
    }

    /// The source at a commit, as a `.tar.gz`, and how large it is if GitHub
    /// says so.
    #[cfg(target_os = "linux")]
    pub fn source(&self, commit: &str) -> Result<Response<Body>, Failure> {
        let path = format!("/tarball/{}", encoded(commit));
        self.get_as(&path, "application/vnd.github+json", DOWNLOAD)
    }
}

fn encoded(text: &str) -> String {
    byte_serialize(text.as_bytes()).collect()
}

pub fn first_lines<'c>(commits: impl Iterator<Item = &'c Commit>) -> Vec<String> {
    commits
        .filter_map(|c| c.commit.message.trim().lines().next())
        .map(|line| line.trim().to_owned())
        .take(MAX_CHANGES)
        .collect()
}

/// The number of the last page, by an answer's `Link` header.
fn last_page(links: &str) -> Option<usize> {
    let last = links.split(',').find(|l| l.contains(r#"rel="last""#))?;
    let url = last.split(['<', '>']).nth(1)?;
    let url = url::Url::parse(url).ok()?;
    let page = url.query_pairs().find(|(name, _)| name == "page")?;
    page.1.parse().ok()
}

/// The user's token for GitHub, if there's one without asking: from the
/// environment, or the GitHub CLI's.
fn token() -> String {
    let given = ["SABIKO_GITHUB_TOKEN", "GH_TOKEN", "GITHUB_TOKEN"]
        .into_iter()
        .filter_map(|name| env::var(name).ok())
        .map(|token| token.trim().to_owned())
        .find(|token| !token.is_empty());
    given.or_else(cli_token).unwrap_or_default()
}

fn cli_token() -> Option<String> {
    let output = command(find_program("gh")?)
        .args(["auth", "token", "--hostname", "github.com"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    let token = String::from_utf8(output.stdout).ok()?;
    Some(token.lines().next()?.trim().to_owned())
}

#[cfg(test)]
pub mod testing {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;

    use super::GitHub;

    /// A GitHub that knows these paths, each with its `Link` and its body.
    pub fn answer(answers: Vec<(&'static str, &'static str, String)>) -> GitHub {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let api = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in server.incoming().map_while(Result::ok) {
                let mut lines = BufReader::new(&stream).lines().map_while(Result::ok);
                let first = lines.next().unwrap_or_default();
                let path = first.split(' ').nth(1).unwrap_or_default().to_owned();
                // The rest of the request has to be read before it's answered.
                for _ in lines.take_while(|line| !line.is_empty()) {}
                let known = answers.iter().find(|(known, ..)| *known == path);
                let (status, links, body) = match known {
                    Some((_, links, body)) => ("200 OK", *links, body.as_str()),
                    None => ("404 Not Found", "", r#"{"message": "Not Found"}"#),
                };
                let _ = write!(
                    &stream,
                    "HTTP/1.1 {status}\r\nLink: {links}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        GitHub {
            api,
            place: "/repositories/1".to_owned(),
            token: String::new(),
        }
    }
}
