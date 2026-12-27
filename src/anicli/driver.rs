//! Runs the installed `ani-cli` script without its menus.
//!
//! `ani-cli` only has an interactive interface, so it runs with small shims
//! first in its `PATH`: those for its menus record what it offers (search
//! results, episodes) and choose nothing, the one for its player records the
//! stream instead of playing it. All the scraping stays in `ani-cli`, so
//! updating that is enough when a site changes.

use std::collections::HashMap;
use std::env;
use std::fs::{self, File};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, OnceLock, PoisonError};
use std::time::{Duration, Instant};

use regex::Regex;
use serde::{Deserialize, Serialize};

use super::shell;
use crate::settings::{AniCliSettings, StreamMode};
use crate::util::http::check_online;
use crate::util::process::{Running, path_with};
use crate::util::text::regex;
use crate::util::{Error, Result};

const MENU_SHIM: &str = include_str!("shims/menu.sh");
const PLAYER_SHIM: &str = include_str!("shims/player.sh");
const PLAYER_NAME: &str = "sabiko-mpv";

const TIMEOUT: Duration = Duration::from_secs(90);

/// A search takes seconds, and every episode played starts with one.
const REUSE_SEARCH_FOR: Duration = Duration::from_secs(600);

/// One of `ani-cli`'s search results.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Found {
    /// Its place in the list, from 1.
    pub index: usize,
    pub title: String,
    /// 0 when it isn't said.
    pub episodes: i32,
}

/// An episode ready to play.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Stream {
    pub url: String,
    pub referrer: String,
    /// Named as Aniko tells others of it.
    #[serde(rename = "subFile")]
    pub subtitles: String,
}

/// What was found for a title, and when.
type Searches = HashMap<(StreamMode, String), (Instant, Vec<Found>)>;

pub struct AniCli {
    /// Where the shims and what they record go.
    dir: PathBuf,
    timeout: Duration,
    runs: AtomicU64,
    searches: Mutex<Searches>,
    elsewhere: OnceLock<Box<dyn Elsewhere>>,
}

/// Another computer's `ani-cli`, for when there's none here.
pub trait Elsewhere: Send + Sync {
    fn search(&self, query: &str, mode: StreamMode) -> Result<Vec<Found>>;
    fn episodes(&self, query: &str, index: usize, mode: StreamMode) -> Result<Vec<String>>;
    fn resolve(
        &self,
        query: &str,
        index: usize,
        episode: &str,
        mode: StreamMode,
        quality: &str,
    ) -> Result<Stream>;
}

impl AniCli {
    pub fn new(dir: PathBuf) -> Self {
        Self {
            dir,
            timeout: TIMEOUT,
            runs: AtomicU64::new(0),
            searches: Mutex::default(),
            elsewhere: OnceLock::new(),
        }
    }

    /// Asks this one when there's no `ani-cli` here.
    pub fn use_elsewhere(&self, elsewhere: impl Elsewhere + 'static) {
        // Set once, at the start.
        let _ = self.elsewhere.set(Box::new(elsewhere));
    }

    fn elsewhere(&self, settings: &AniCliSettings) -> Option<&dyn Elsewhere> {
        let elsewhere = self.elsewhere.get()?;
        (!Self::is_installed(settings)).then_some(&**elsewhere)
    }

    /// Whether it's there, with what runs it.
    pub fn is_installed(settings: &AniCliSettings) -> bool {
        shell::find(&settings.path).is_some_and(|script| shell::run(&script).is_ok())
    }

    /// The script's version, as it says itself.
    pub fn version(settings: &AniCliSettings) -> Option<String> {
        let script = fs::read_to_string(shell::find(&settings.path)?).ok()?;
        let line = |line: &str| {
            line.trim()
                .strip_prefix("version_number=")
                .map(str::to_owned)
        };
        let version = script.lines().find_map(line)?;
        Some(version.trim_matches(['"', '\'']).to_owned())
    }

    /// What `ani-cli` finds for a title.
    pub fn search(
        &self,
        settings: &AniCliSettings,
        query: &str,
        mode: StreamMode,
    ) -> Result<Vec<Found>> {
        let key = (mode, clean_query(query)?);
        let searches = || self.searches.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((at, found)) = searches().get(&key)
            && at.elapsed() < REUSE_SEARCH_FOR
        {
            return Ok(found.clone());
        }
        let found = match self.elsewhere(settings) {
            Some(elsewhere) => elsewhere.search(&key.1, mode)?,
            None => {
                let run = self.run(settings, mode, &["--exit-after-play", &key.1])?;
                run.search_results(query.trim())?
            }
        };
        if !found.is_empty() {
            searches().insert(key, (Instant::now(), found.clone()));
        }
        Ok(found)
    }

    /// The episodes there are of a search's `index`th result, as `ani-cli`
    /// numbers them.
    pub fn episodes(
        &self,
        settings: &AniCliSettings,
        query: &str,
        index: usize,
        mode: StreamMode,
    ) -> Result<Vec<String>> {
        let query = clean_query(query)?;
        if let Some(elsewhere) = self.elsewhere(settings) {
            return elsewhere.episodes(&query, index, mode);
        }
        let index = index.to_string();
        let run = self.run(settings, mode, &["--exit-after-play", "-S", &index, &query])?;
        let episodes = run.lines("episodes.txt");
        if !episodes.is_empty() {
            return Ok(episodes);
        }
        // A single one (a movie, most OVAs) gets no menu: it was "played".
        match run.played() {
            Some((_, episode)) => Ok(vec![episode.unwrap_or_else(|| "1".into())]),
            None => Err(run.error()),
        }
    }

    /// The stream of an episode.
    pub fn resolve(
        &self,
        settings: &AniCliSettings,
        query: &str,
        index: usize,
        episode: &str,
        mode: StreamMode,
    ) -> Result<Stream> {
        // Both end up in the script's own commands.
        if !EPISODE.is_match(episode) || !QUALITY.is_match(&settings.quality) {
            return Err(Error::new("That isn't an episode or a quality."));
        }
        let query = clean_query(query)?;
        if let Some(elsewhere) = self.elsewhere(settings) {
            return elsewhere.resolve(&query, index, episode, mode, &settings.quality);
        }
        let index = index.to_string();
        let args = [
            "--exit-after-play",
            "-S",
            &index,
            "-e",
            episode,
            "-q",
            &settings.quality,
            &query,
        ];
        let run = self.run(settings, mode, &args)?;
        let stream = stream_in(&run.lines("player.txt"));
        if stream.url.is_empty() {
            return Err(run.error());
        }
        Ok(stream)
    }

    fn install_shims(&self) -> std::io::Result<()> {
        crate::paths::create_private_dir(&self.dir)?;
        let shims = ["fzf", "rofi", "dmenu"].map(|name| (name, MENU_SHIM));
        for (name, script) in shims.into_iter().chain([(PLAYER_NAME, PLAYER_SHIM)]) {
            let path = self.dir.join(name);
            if fs::read_to_string(&path).is_ok_and(|s| s == script) {
                continue;
            }
            // In one step: another run may be about to start it.
            let new = self.dir.join(format!("{name}.new"));
            fs::write(&new, script)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                fs::set_permissions(&new, fs::Permissions::from_mode(0o700))?;
            }
            fs::rename(&new, &path)?;
        }
        Ok(())
    }

    fn run(&self, settings: &AniCliSettings, mode: StreamMode, args: &[&str]) -> Result<Run> {
        check_online()?;
        let script = shell::find(&settings.path).ok_or_else(|| {
            Error::new("ani-cli isn't installed. Install it, or set its path in Settings › Streaming & torrents.")
        })?;
        self.install_shims()?;
        let number = self.runs.fetch_add(1, Ordering::Relaxed);
        let run = Run {
            dir: self
                .dir
                .join(format!("run-{}-{number}", std::process::id())),
        };
        fs::create_dir_all(&run.dir)?;

        let mut command = shell::run(&script)?;
        if mode == StreamMode::Dub {
            command.arg("--dub");
        }
        for (name, _) in env::vars_os() {
            if name.to_string_lossy().starts_with("ANI_CLI_") {
                command.env_remove(name);
            }
        }
        command
            .args(args)
            .current_dir(&run.dir)
            .env("PATH", path_with(&self.dir))
            .env("SABIKO_DUMP_DIR", &run.dir)
            // By its name: the script takes a path with spaces apart.
            .env("ANI_CLI_PLAYER", PLAYER_NAME)
            .env("ANI_CLI_HIST_DIR", self.dir.join("history"))
            .env("ANI_CLI_LOG", "0")
            .env("ANI_CLI_MENU", "fzf")
            .env("TERM", "dumb")
            .stdin(Stdio::null())
            .stdout(File::create(run.dir.join("stdout"))?)
            .stderr(File::create(run.dir.join("stderr"))?);
        run_with_timeout(&mut command, self.timeout)?;
        Ok(run)
    }
}

/// Waits for a script, and stops it with everything it started when it takes
/// too long. That it "fails" says nothing: the menu shims choose nothing.
fn run_with_timeout(command: &mut Command, timeout: Duration) -> Result<()> {
    let mut script =
        Running::start(command).map_err(|e| Error(format!("ani-cli didn't start: {e}")))?;
    let started = Instant::now();
    match script.wait(|| started.elapsed() > timeout)? {
        Some(_) => Ok(()),
        None => Err(Error::new("ani-cli took too long to answer.")),
    }
}

/// What one run of the script left behind.
struct Run {
    dir: PathBuf,
}

impl Drop for Run {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

static RESULT: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^\s*(\d+)\s+(.+?)(?:\s*\((\d+)\s+episodes?\))?\s*$"));
static MEDIA_TITLE: LazyLock<Regex> =
    LazyLock::new(|| regex(r"^--(?:mpv-)?force-media-title=(.*)\s+Episode\s+(\S+)$"));
static TERMINAL_CODES: LazyLock<Regex> =
    LazyLock::new(|| regex(r"\x1b\[[0-9;]*[A-Za-z]|\x1b[()][A-Z0-9]|\x1b[>=]|\r"));
static EPISODE: LazyLock<Regex> = LazyLock::new(|| regex(r"^\d{1,5}(?:\.\d{1,2})?$"));
static QUALITY: LazyLock<Regex> = LazyLock::new(|| regex(r"^[0-9a-zA-Z]{1,12}$"));

impl Run {
    fn lines(&self, name: &str) -> Vec<String> {
        let text = fs::read(self.dir.join(name)).unwrap_or_default();
        String::from_utf8_lossy(&text)
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// The title and episode it handed to the player, if it got that far.
    fn played(&self) -> Option<(Option<String>, Option<String>)> {
        let args = self.lines("player.txt");
        if args.is_empty() {
            return None;
        }
        let named = args.iter().find_map(|a| MEDIA_TITLE.captures(a));
        Some(match named {
            Some(m) => (Some(m[1].trim().to_owned()), Some(m[2].to_owned())),
            None => (None, None),
        })
    }

    fn search_results(&self, query: &str) -> Result<Vec<Found>> {
        let listed: Vec<Found> = self
            .lines("anime.txt")
            .iter()
            .filter_map(|line| {
                let m = RESULT.captures(line)?;
                Some(Found {
                    index: m[1].parse().ok()?,
                    title: m[2].to_owned(),
                    episodes: m.get(3).map_or(0, |n| n.as_str().parse().unwrap_or(0)),
                })
            })
            .collect();
        if !listed.is_empty() {
            return Ok(listed);
        }
        // A single result gets no menu: it went on to its episodes, or right
        // to playing if there's only one. Unless that says its title, the
        // query has to stand in for it.
        let only = |title: Option<String>, episodes| {
            Ok(vec![Found {
                index: 1,
                title: title.unwrap_or_else(|| query.to_owned()),
                episodes,
            }])
        };
        let episodes = self.lines("episodes.txt").len();
        if episodes > 0 {
            return only(None, episodes as i32);
        }
        if let Some((title, _)) = self.played() {
            return only(title, 1);
        }
        let error = self.error();
        if error.0.to_lowercase().contains("no results") {
            return Ok(Vec::new());
        }
        Err(error)
    }

    /// The last thing it said, which is what went wrong.
    fn error(&self) -> Error {
        let said = ["stderr", "stdout"].into_iter().find_map(|name| {
            self.lines(name)
                .iter()
                .rev()
                .map(|l| TERMINAL_CODES.replace_all(l, "").trim().to_owned())
                .find(|l| {
                    !l.is_empty() && !l.starts_with("Checking dependencies") && !l.contains("tput")
                })
        });
        Error(format!(
            "ani-cli: {}",
            said.as_deref().unwrap_or("it said nothing")
        ))
    }
}

fn stream_in(player_args: &[String]) -> Stream {
    let mut stream = Stream::default();
    for arg in player_args {
        let value = |flags: &[&str]| flags.iter().find_map(|f| arg.strip_prefix(f));
        if let Some(v) = value(&["--referrer=", "--mpv-referrer=", "--http-referrer="]) {
            stream.referrer = v.to_owned();
        } else if let Some(v) = value(&["--sub-file=", "--sub-files="]) {
            // Several are separated by the colons that are in addresses too.
            stream.subtitles = v.split(":http").next().unwrap_or(v).to_owned();
        } else if stream.url.is_empty() && arg.starts_with("http") {
            stream.url.clone_from(arg);
        }
    }
    stream
}

/// A title as `ani-cli` can search for it. It puts the query into an address
/// as it is, where these characters would break it, and takes one that starts
/// with "-" for an option (`-U` updates the script).
fn clean_query(query: &str) -> Result<String> {
    let spaced: String = query
        .chars()
        .map(|c| {
            if c.is_control() || r##"[]{}()&#%?"\<>|^`"##.contains(c) {
                ' '
            } else {
                c
            }
        })
        .collect();
    let words = spaced.split_whitespace().collect::<Vec<_>>().join(" ");
    let clean = words.trim_start_matches(['-', ' ']);
    if clean.is_empty() {
        return Err(Error::new("There's nothing to search for."));
    }
    Ok(clean.to_owned())
}

/// Whether two titles mean the same search.
pub fn is_same_query(a: &str, b: &str) -> bool {
    let clean = |s| clean_query(s).unwrap_or_default().to_lowercase();
    clean(a) == clean(b)
}

#[cfg(all(test, unix))]
pub(super) mod tests {
    use std::path::Path;

    use super::*;

    /// A stand-in for `ani-cli` that behaves like it where it matters here,
    /// but gets its anime from a file.
    pub fn stand_in(dir: &Path, catalogue: &[&str]) -> (AniCli, AniCliSettings) {
        let script = dir.join("ani-cli");
        let source = include_str!("testdata/ani-cli.sh");
        fs::write(&script, source).unwrap();
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        fs::write(dir.join("catalogue"), catalogue.join("\n") + "\n").unwrap();
        let settings = AniCliSettings {
            path: script.to_string_lossy().into_owned(),
            ..AniCliSettings::default()
        };
        (AniCli::new(dir.join("shims")), settings)
    }

    const CATALOGUE: &[&str] = &[
        "Code Geass: Lelouch of the Rebellion\t25",
        "Code Geass: Lelouch of the Rebellion R2\t25",
        "Single Result Show\t12",
        "Oshi no Ko\t11",
        "A Silent Voice\t1",
        "Only Subbed\t12\tsub",
    ];

    #[test]
    fn reads_the_menus() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, settings) = stand_in(dir.path(), CATALOGUE);
        let search = |q| cli.search(&settings, q, StreamMode::Sub).unwrap();

        let found = search("code geass");
        assert_eq!(found.len(), 2);
        assert_eq!(found[1].title, "Code Geass: Lelouch of the Rebellion R2");
        assert_eq!(found[1].index, 2);
        assert_eq!(search("single")[0].episodes, 12);
        assert_eq!(search("[Oshi no Ko]")[0].title, "[Oshi no Ko]");
        assert_eq!(search("silent")[0].title, "A Silent Voice");
        assert!(search("nothing like it").is_empty());
        assert!(cli.search(&settings, "--", StreamMode::Sub).is_err());

        let episodes = |q, i| cli.episodes(&settings, q, i, StreamMode::Sub).unwrap();
        assert_eq!(episodes("code geass", 1).len(), 25);
        assert_eq!(episodes("silent", 1), ["1"]);
        // Nothing is left behind.
        let left = fs::read_dir(dir.path().join("shims")).unwrap();
        assert!(
            !left
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("run-"))
        );
    }

    #[test]
    fn resolves_streams() {
        let dir = tempfile::tempdir().unwrap();
        let (cli, mut settings) = stand_in(dir.path(), CATALOGUE);
        settings.quality = "720".into();
        let stream = cli
            .resolve(&settings, "code geass", 2, "7", StreamMode::Dub)
            .unwrap();
        assert_eq!(stream.url, "https://cdn.example/dub/2/ep7/720.m3u8");
        assert_eq!(stream.referrer, "https://embed.example/");
        assert_eq!(stream.subtitles, "https://subs.example/7.vtt");

        let error = |episode, mode| {
            let result = cli.resolve(&settings, "only subbed", 1, episode, mode);
            result.unwrap_err().0
        };
        assert!(error("1", StreamMode::Dub).contains("No sources found"));
        assert!(error("99", StreamMode::Sub).contains("Invalid episode"));
        assert!(error("1; rm", StreamMode::Sub).contains("isn't an episode"));
    }

    #[test]
    fn stops_what_takes_too_long() {
        let dir = tempfile::tempdir().unwrap();
        let (mut cli, settings) = stand_in(dir.path(), CATALOGUE);
        let pid_file = dir.path().join("pid");
        let script = format!(
            "#!/bin/sh\nsleep 30 &\necho $! >{}\nwait\n",
            pid_file.display()
        );
        fs::write(&settings.path, script).unwrap();
        cli.timeout = Duration::from_millis(300);
        let error = cli.search(&settings, "x", StreamMode::Sub).unwrap_err();
        assert!(error.0.contains("too long"));
        let pid = fs::read_to_string(pid_file).unwrap();
        let state = || {
            fs::read_to_string(format!("/proc/{}/stat", pid.trim())).map_or('Z', |s| {
                s.rsplit(") ")
                    .next()
                    .and_then(|s| s.chars().next())
                    .unwrap_or('Z')
            })
        };
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(state(), 'Z', "the script's child still runs");
    }
}
