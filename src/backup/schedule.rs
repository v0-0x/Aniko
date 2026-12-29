//! Backups Sabiko makes by itself, and how many of them stay.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use chrono::Local;

use super::{Backup, copies_dir, forget_old};
use crate::backend::Backend;
use crate::db::Db;
use crate::notifications::{self, News, Topic};
use crate::paths;
use crate::settings::{BackupEvery, BackupSettings};
use crate::util::{Error, Result, unix_now};

/// When the last one was made, in seconds since 1970.
const LAST: &str = "backup:last";
/// When the user was told that there couldn't be one.
const TOLD: &str = "backup:failed";

/// What their names begin with: others in the same folder stay.
const NAME: &str = "sabiko-auto-";
const KEPT: usize = 8;

/// The start has enough to do without one.
const FIRST_LOOK: Duration = Duration::from_secs(120);
const PAUSE: Duration = Duration::from_secs(1800);

const DAY: i64 = 24 * 3600;

impl BackupEvery {
    fn seconds(self) -> Option<i64> {
        match self {
            Self::Never => None,
            Self::Day => Some(DAY),
            Self::Week => Some(7 * DAY),
            Self::Month => Some(30 * DAY),
        }
    }
}

/// Where they're kept.
pub fn dir(settings: &BackupSettings) -> PathBuf {
    if settings.dir.as_os_str().is_empty() {
        copies_dir()
    } else {
        settings.dir.clone()
    }
}

/// When the last one was made.
pub fn last(db: &Db) -> Option<i64> {
    db.get_kv(LAST)
}

/// Makes them as they're due, for as long as Sabiko runs.
pub fn start(backend: &Arc<Backend>) {
    let backend = Arc::downgrade(backend);
    let work = move || {
        thread::sleep(FIRST_LOOK);
        while let Some(backend) = backend.upgrade() {
            if is_due(&backend.db, &backend.settings().backup, unix_now()) {
                make_and_tell(&backend);
            }
            drop(backend);
            thread::sleep(PAUSE);
        }
    };
    if let Err(e) = thread::Builder::new().name("backups".into()).spawn(work) {
        crate::log!("backup: {e}");
    }
}

fn is_due(db: &Db, settings: &BackupSettings, now: i64) -> bool {
    let Some(every) = settings.every.seconds() else {
        return false;
    };
    // An hour early is fine: it's made at about the same time each day then.
    // A clock that was wrong once doesn't put them off for years.
    last(db).is_none_or(|last| now - last >= every - 3600 || last > now + DAY)
}

fn make_and_tell(backend: &Backend) {
    let Err(e) = make(backend) else {
        let _ = backend.db.delete_kv(TOLD);
        backend.changed();
        return;
    };
    crate::log!("backup: {e}");
    let told: Option<i64> = backend.db.get_kv(TOLD);
    if told.is_some_and(|told| unix_now() - told < 7 * DAY) {
        return;
    }
    let news = News {
        title: "The automatic backup couldn't be made".to_owned(),
        text: e.0,
        topic: Topic::Error,
        ..News::default()
    };
    notifications::record(backend, news, false);
    let _ = backend.db.set_kv(TOLD, &unix_now());
}

/// Makes one now, and forgets the oldest.
fn make(backend: &Backend) -> Result<()> {
    let settings = backend.settings();
    let dir = dir(&settings.backup);
    if settings.backup.dir.as_os_str().is_empty() {
        paths::create_private_dir(&dir)?;
    } else if !dir.is_dir() {
        // Made anew, it could be where a drive should be.
        return Err(Error(format!(
            "{} isn't there. Is its drive connected?",
            dir.display()
        )));
    }
    let backup = Backup::new(&backend.db, &settings, false)?;
    save(&backup, &dir, &Local::now().format("%Y-%m-%d").to_string())?;
    backend.db.set_kv(LAST, &unix_now())
}

fn save(backup: &Backup, dir: &Path, day: &str) -> Result<()> {
    let path = dir.join(format!("{NAME}{day}.json"));
    backup
        .save(&path)
        .map_err(|e| Error(format!("{}: {e}", dir.display())))?;
    forget_old(dir, NAME, KEPT)
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;
    use crate::settings::Settings;

    #[test]
    fn makes_one_when_it_is_due() {
        let db = Db::in_memory();
        let weekly = BackupSettings::default();
        let never = BackupSettings {
            every: BackupEvery::Never,
            ..BackupSettings::default()
        };
        let now = 1_800_000_000;
        assert!(is_due(&db, &weekly, now));
        assert!(!is_due(&db, &never, now));
        db.set_kv(LAST, &now).unwrap();
        assert!(!is_due(&db, &weekly, now + 6 * DAY));
        assert!(is_due(&db, &weekly, now + 7 * DAY));
        // The clock was years ahead then.
        assert!(is_due(&db, &weekly, now - 400 * DAY));
    }

    #[test]
    fn keeps_the_newest_and_what_is_not_its_own() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("sabiko-backup-2020-01-01.json"), "mine").unwrap();
        let backup = Backup::new(&Db::in_memory(), &Settings::default(), false).unwrap();
        for day in 10..22 {
            save(&backup, dir.path(), &format!("2026-12-{day}")).unwrap();
        }
        let names = fs::read_dir(dir.path()).unwrap().flatten();
        let mut names: Vec<_> = names
            .map(|e| e.file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names.len(), KEPT + 1);
        assert_eq!(names[0], "sabiko-auto-2026-12-14.json");
        assert_eq!(names[KEPT], "sabiko-backup-2020-01-01.json");
        let newest = dir.path().join("sabiko-auto-2026-12-21.json");
        assert!(Backup::open(&newest).is_ok());
    }
}
