//! Newer versions of Sabiko: finds them on GitHub, and installs them.
//!
//! A version is a commit: the newest release's, betas among them if the user
//! wants those. Each system has releases of its own, with files to put in the
//! place of this copy. On Linux Sabiko is built from source as an Arch package
//! instead, and its betas are the commits of the main branch.

mod github;
mod install;

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use github::{Asset, Failure, GitHub};
use install::Channel;
use serde::Serialize;

use crate::backend::Backend;
use crate::notifications;
use crate::util::{Error, Result, unix_now};

/// This build, as the package's build script says.
pub const VERSION: &str = match option_env!("SABIKO_VERSION") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};
/// The commit it was built from, if known.
pub const COMMIT: &str = match option_env!("SABIKO_COMMIT") {
    Some(commit) => commit,
    None => "",
};

const FIRST_CHECK: Duration = Duration::from_secs(5);
const PAUSE: Duration = Duration::from_secs(6 * 3600);
const MAX_LOG: usize = 20;

/// The version put off with Later.
const LATER: &str = "updates:later";

/// A build of Sabiko.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Version {
    pub number: String,
    pub commit: String,
    /// Its page on GitHub.
    pub page: String,
    pub is_beta: bool,
    /// What to download, where it isn't built.
    pub file: Option<Asset>,
}

impl Version {
    /// This build.
    pub fn here() -> Self {
        Self {
            number: VERSION.to_owned(),
            commit: COMMIT.to_owned(),
            ..Self::default()
        }
    }

    /// Its number, or its commit without one.
    pub fn name(&self) -> &str {
        match self.number.as_str() {
            "" => short(&self.commit),
            number => number,
        }
    }
}

/// Enough of a commit to tell it from others.
pub fn short(commit: &str) -> &str {
    commit.get(..7).unwrap_or(commit)
}

/// How far installing an update is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Stage {
    #[default]
    Idle,
    Downloading,
    Building,
    Installing,
    /// Installed: Sabiko has to start again.
    Ready,
    Failed,
}

/// What's known of newer versions.
#[derive(Debug, Clone, Default)]
pub struct Status {
    pub latest: Option<Version>,
    pub is_available: bool,
    /// What's new in it: its commits' first lines, the newest first.
    pub changes: Vec<String>,
    /// How many there are; not all may be in `changes`.
    pub change_count: usize,
    pub note: String,
    /// When it was last looked for; 0 before the first time.
    pub checked_at: i64,
    pub is_checking: bool,
    /// Why it couldn't be looked for, and what may help.
    pub error: Option<(String, String)>,
    pub stage: Stage,
    /// 0 to 1, if it's known.
    pub progress: Option<f32>,
    pub message: String,
    /// The last lines the programs printed.
    pub log: Vec<String>,
    /// To run in a terminal, where Sabiko can't do it itself.
    pub command: String,
}

impl Status {
    pub fn is_installing(&self) -> bool {
        matches!(
            self.stage,
            Stage::Downloading | Stage::Building | Stage::Installing
        )
    }
}

/// What a check found.
#[derive(Debug, Default)]
struct Found {
    latest: Option<Version>,
    is_available: bool,
    changes: Vec<String>,
    change_count: usize,
    note: String,
}

#[derive(Default)]
pub struct Updates(Mutex<Status>);

impl Updates {
    fn lock(&self) -> MutexGuard<'_, Status> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn status(&self) -> Status {
        self.lock().clone()
    }
}

/// Looks for newer versions, for as long as Sabiko runs.
pub fn start(backend: &Arc<Backend>) {
    let backend = Arc::downgrade(backend);
    let work = move || {
        thread::sleep(FIRST_CHECK);
        install::clean_up();
        while let Some(backend) = backend.upgrade() {
            check(&backend);
            drop(backend);
            thread::sleep(PAUSE);
        }
    };
    if let Err(e) = thread::Builder::new().name("updates".into()).spawn(work) {
        crate::log!("updates: {e}");
    }
}

/// Looks for a newer version now.
pub fn check(backend: &Backend) {
    if std::mem::replace(&mut backend.updates.lock().is_checking, true) {
        return;
    }
    backend.redraw();
    let is_beta = backend.settings().updates.beta;
    let found = find(&GitHub::new(), &install::CHANNEL, &Version::here(), is_beta);
    let mut status = backend.updates.lock();
    status.is_checking = false;
    status.checked_at = unix_now();
    match found {
        Ok(found) => {
            status.error = None;
            status.latest = found.latest;
            status.is_available = found.is_available;
            status.changes = found.changes;
            status.change_count = found.change_count;
            status.note = found.note;
        }
        // What the last check found still stands.
        Err(e) => status.error = Some(e.explain()),
    }
    let news = status.latest.clone().filter(|_| status.is_available);
    drop(status);
    if let Some(latest) = news {
        let kind = if latest.is_beta { " (beta)" } else { "" };
        notifications::tell_of_version(backend, &format!("{}{kind}", latest.number));
    }
    backend.redraw();
}

fn find(
    github: &GitHub,
    channel: &Channel,
    here: &Version,
    is_beta: bool,
) -> Result<Found, Failure> {
    let latest = if is_beta && channel.builds_betas {
        let branch = github.main_branch()?;
        let commit = github.commit(&branch)?;
        Version {
            // Only for showing: without it, the commit is shown.
            number: github
                .count_commits(&commit.sha)
                .map(|count| format!("0.1.{count}"))
                .unwrap_or_default(),
            commit: commit.sha,
            page: commit.html_url,
            is_beta: true,
            file: None,
        }
    } else {
        let Some(release) = github.newest_release(channel.tags, is_beta)? else {
            let note = if is_beta {
                "There's no version of Sabiko for this system yet."
            } else {
                "There's no stable version of Sabiko yet, only betas."
            };
            return Ok(Found {
                note: note.into(),
                ..Found::default()
            });
        };
        let commit = github.commit(&release.tag_name)?;
        let number = release.tag_name.trim_start_matches(channel.tags);
        Version {
            number: number.to_owned(),
            commit: commit.sha,
            page: release.html_url,
            is_beta: release.prerelease,
            file: release
                .assets
                .into_iter()
                .find(|a| (channel.is_file)(&a.name)),
        }
    };
    let what = if is_beta {
        "the newest beta"
    } else {
        "the newest stable version"
    };
    compare(github, here, latest, what)
}

/// Whether `latest` is newer than this build, and what's new in it.
fn compare(github: &GitHub, here: &Version, latest: Version, what: &str) -> Result<Found, Failure> {
    let mut found = Found {
        is_available: true,
        ..Found::default()
    };
    if here.commit.is_empty() {
        found.latest = Some(latest);
        found.note =
            "This copy wasn't built as a package, so Sabiko can't tell how old it is.".into();
        return Ok(found);
    }
    let comparison = match github.compare(&here.commit, &latest.commit) {
        Ok(comparison) => comparison,
        Err(Failure::Status(404 | 422, _)) => {
            found.note = format!(
                "This copy was built from a commit GitHub doesn't have ({}).",
                short(&here.commit)
            );
            found.latest = Some(latest);
            return Ok(found);
        }
        Err(e) => return Err(e),
    };
    found.is_available = comparison.ahead_by > 0;
    match comparison.status.as_str() {
        "diverged" => {
            found.note = format!(
                "This copy has changes that aren't on GitHub. Updating replaces them with {what}."
            );
        }
        "behind" => found.note = format!("This copy is newer than {what}."),
        _ => {}
    }
    if found.is_available {
        found.change_count = comparison.ahead_by;
        found.changes = if comparison.commits.len() < comparison.ahead_by {
            // GitHub gives the oldest ones of a long comparison.
            github.newest_changes(&latest.commit).unwrap_or_default()
        } else {
            github::first_lines(comparison.commits.iter().rev())
        };
    }
    found.latest = Some(latest);
    Ok(found)
}

/// Whether this copy can update itself, and how or why not.
pub fn can_install() -> Result<&'static str, String> {
    install::is_possible()
}

/// Installs the newest version, on a thread of its own.
pub fn install(backend: &Arc<Backend>) -> Result<()> {
    can_install().map_err(Error)?;
    let version = {
        let mut status = backend.updates.lock();
        if status.is_installing() {
            return Err(Error::new("The update is being installed already."));
        }
        let version = status.latest.clone().filter(|_| status.is_available);
        let version = version.ok_or(Error::new("There's no newer version."))?;
        status.stage = Stage::Downloading;
        status.progress = None;
        status.message = "Downloading…".into();
        status.log.clear();
        status.command.clear();
        version
    };
    let backend = Arc::clone(backend);
    thread::spawn(move || {
        if let Err(e) = install::install(&backend, &version) {
            change(&backend, |status| {
                status.stage = Stage::Failed;
                status.message = e.to_string();
            });
        }
    });
    Ok(())
}

/// Changes what's shown.
fn change(backend: &Backend, change: impl FnOnce(&mut Status)) {
    change(&mut backend.updates.lock());
    backend.redraw();
}

fn log(backend: &Backend, line: &str) {
    change(backend, |status| {
        if status.log.len() == MAX_LOG {
            status.log.remove(0);
        }
        status.log.push(line.chars().take(300).collect());
    });
}

/// Doesn't offer this version on Home again.
pub fn put_off(backend: &Backend, version: &Version) {
    if let Err(e) = backend.db.set_kv(LATER, &version.name()) {
        crate::log!("updates: {e}");
    }
}

pub fn is_put_off(backend: &Backend, version: &Version) -> bool {
    backend.db.get_kv::<String>(LATER).as_deref() == Some(version.name())
}

#[cfg(test)]
mod tests {
    use super::github::testing::answer;
    use super::*;

    const BUILT: Channel = Channel {
        tags: "v",
        builds_betas: true,
        is_file: |_| false,
    };
    const HERE: &str = "1111111111111111111111111111111111111111";
    const HEAD: &str = "2222222222222222222222222222222222222222";

    fn here() -> Version {
        Version {
            commit: HERE.into(),
            ..Version::default()
        }
    }

    fn commit(sha: &str, message: &str) -> String {
        format!(r#"{{"sha": "{sha}", "html_url": "page", "commit": {{"message": "{message}"}}}}"#)
    }

    #[test]
    fn finds_the_newest_beta() {
        let (one, two) = (commit("a", r"One\n\nmore"), commit(HEAD, "Two"));
        let github = answer(vec![
            (
                "/repositories/1",
                "",
                r#"{"default_branch": "main"}"#.into(),
            ),
            ("/repositories/1/commits/main", "", commit(HEAD, "Two")),
            (
                "/repositories/1/commits?sha=2222222222222222222222222222222222222222&per_page=1",
                r#"<https://x/?sha=2&page=2>; rel="next", <https://x/?sha=2&page=57>; rel="last""#,
                "[{}]".into(),
            ),
            (
                "/repositories/1/compare/1111111111111111111111111111111111111111...2222222222222222222222222222222222222222",
                "",
                format!(r#"{{"status": "ahead", "ahead_by": 2, "commits": [{one}, {two}]}}"#),
            ),
        ]);
        let found = find(&github, &BUILT, &here(), true).unwrap();
        assert!(found.is_available);
        assert_eq!(found.changes, ["Two", "One"]);
        assert_eq!(found.latest.unwrap().name(), "0.1.57");
    }

    #[test]
    fn says_when_there_is_nothing_newer() {
        let github = answer(vec![
            (
                "/repositories/1/releases?per_page=100",
                "",
                r#"[{"tag_name": "v0.3.0-beta", "prerelease": true}, {"tag_name": "v0.2.0"}]"#
                    .into(),
            ),
            ("/repositories/1/commits/v0.2.0", "", commit(HEAD, "Two")),
            (
                "/repositories/1/compare/1111111111111111111111111111111111111111...2222222222222222222222222222222222222222",
                "",
                r#"{"status": "behind", "ahead_by": 0, "commits": []}"#.into(),
            ),
        ]);
        let found = find(&github, &BUILT, &here(), false).unwrap();
        assert!(!found.is_available);
        assert_eq!(
            found.note,
            "This copy is newer than the newest stable version."
        );
        assert_eq!(found.latest.unwrap().name(), "0.2.0");
    }

    #[test]
    fn finds_the_file_for_this_system() {
        let release = |tag: &str, is_beta: bool| {
            format!(
                r#"{{"tag_name": "{tag}", "prerelease": {is_beta}, "assets": [
                    {{"id": 1, "name": "Setup.exe"}}, {{"id": 2, "name": "{tag}.zip"}}]}}"#
            )
        };
        let releases = [
            release("macos-v0.1.99", false),
            release("windows-v0.1.9", false),
            release("windows-v0.1.12", true),
            release("windows-v0.1.10", false),
        ];
        let commit_of = |path| (path, "", commit(HERE, "One"));
        let same = r#"{"status": "identical", "ahead_by": 0, "commits": []}"#;
        let github = answer(vec![
            (
                "/repositories/1/releases?per_page=100",
                "",
                format!("[{}]", releases.join(",")),
            ),
            commit_of("/repositories/1/commits/windows-v0.1.10"),
            commit_of("/repositories/1/commits/windows-v0.1.12"),
            (
                "/repositories/1/compare/1111111111111111111111111111111111111111...1111111111111111111111111111111111111111",
                "",
                same.into(),
            ),
        ]);
        let channel = Channel {
            tags: "windows-v",
            builds_betas: false,
            is_file: |name| name.ends_with(".zip"),
        };
        let latest = |is_beta| {
            let found = find(&github, &channel, &here(), is_beta).unwrap();
            let latest = found.latest.unwrap();
            (latest.number, latest.is_beta, latest.file.unwrap().name)
        };
        let stable = ("0.1.10".into(), false, "windows-v0.1.10.zip".into());
        assert_eq!(latest(false), stable);
        let beta = ("0.1.12".into(), true, "windows-v0.1.12.zip".into());
        assert_eq!(latest(true), beta);
    }

    #[test]
    fn explains_failures() {
        let github = answer(Vec::new());
        let e = find(&github, &BUILT, &here(), true).unwrap_err();
        let (what, hint) = e.explain();
        assert!(what.contains("404"), "{what}");
        assert!(hint.contains("gh auth login"), "{hint}");
    }
}
