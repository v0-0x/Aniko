//! Says once a year that a holiday theme came on by the date, with a way to
//! turn them off; and the first time there could be one, that there are some.

use std::sync::Arc;

use chrono::Datelike;

use crate::backend::Backend;
use crate::db::Db;
use crate::settings::Holiday;

const SEEN: &str = "holiday:seen";

/// `chosen` is what the settings say.
pub fn tell_once(backend: &Arc<Backend>, chosen: Holiday) {
    let holiday = Holiday::Auto.now();
    let is_first = backend.db.get_kv::<(Holiday, i32)>(SEEN).is_none();
    let (text, label, other) = match chosen {
        Holiday::Auto => (
            format!("The {} theme is on. Change it in Themes.", holiday.name()),
            "Turn off",
            Holiday::Off,
        ),
        Holiday::Off if is_first => (
            format!("There's a {} theme.", holiday.name()),
            "Turn on",
            Holiday::Auto,
        ),
        _ => return,
    };
    if !is_new(&backend.db, holiday, chrono::Local::now().year()) {
        return;
    }
    backend.offer(text, label, move |b| {
        let mut settings = (*b.settings()).clone();
        settings.ui.holiday = other;
        b.save_settings(settings);
    });
}

/// Whether it wasn't said yet that this one is on, this year. Then it is now.
fn is_new(db: &Db, holiday: Holiday, year: i32) -> bool {
    if holiday == Holiday::Off || db.get_kv(SEEN) == Some((holiday, year)) {
        return false;
    }
    // Not said each time where it can't be kept.
    db.set_kv(SEEN, &(holiday, year)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn is_said_once_a_year() {
        let db = Db::in_memory();
        assert!(!is_new(&db, Holiday::Off, 2026));
        assert!(is_new(&db, Holiday::Christmas, 2026));
        assert!(!is_new(&db, Holiday::Christmas, 2026));
        assert!(is_new(&db, Holiday::NewYear, 2027));
        assert!(is_new(&db, Holiday::Christmas, 2027));
    }
}
