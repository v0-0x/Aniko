//! How dates and times are written where the user is.

use std::sync::OnceLock;

use chrono::{DateTime, Local, NaiveDate};

/// Where the day has two times twelve hours.
const TWELVE_HOURS: [&str; 106] = [
    "AE", "AG", "AL", "AR", "AS", "AU", "BB", "BD", "BH", "BM", "BN", "BO", "BS", "BT", "CA", "CL",
    "CO", "CR", "CU", "CW", "CY", "DJ", "DM", "DO", "DZ", "EC", "EG", "ER", "ET", "FJ", "FM", "GD",
    "GH", "GM", "GR", "GT", "GU", "GY", "HK", "HN", "HT", "IN", "IQ", "JM", "JO", "KH", "KI", "KN",
    "KP", "KR", "KW", "KY", "LB", "LC", "LR", "LS", "LY", "MH", "MO", "MP", "MR", "MV", "MW", "MX",
    "MY", "NA", "NI", "NZ", "OM", "PA", "PE", "PG", "PH", "PK", "PR", "PS", "PW", "PY", "QA", "SA",
    "SB", "SD", "SG", "SL", "SO", "SS", "SV", "SY", "SZ", "TC", "TD", "TN", "TO", "TT", "TV", "TW",
    "US", "UY", "VC", "VE", "VG", "VI", "VU", "WS", "YE", "ZM",
];
/// Where the month comes before the day.
const MONTH_FIRST: [&str; 7] = ["AS", "CA", "GU", "PH", "PR", "US", "VI"];

/// What the system says about where that is, like `US`. Also that without
/// anything said: these are the words of the program.
fn region() -> &'static str {
    static REGION: OnceLock<String> = OnceLock::new();
    REGION.get_or_init(|| {
        let locale = sys_locale::get_locale().unwrap_or_default();
        of_locale(&locale).unwrap_or("US").to_owned()
    })
}

/// The `DE` of `de-DE`, `de_DE.UTF-8` or `sr-Latn-DE`.
fn of_locale(locale: &str) -> Option<&str> {
    let name = locale.split(['.', '@']).next()?;
    let mut parts = name.split(['-', '_']).skip(1);
    parts.find(|part| part.len() == 2)
}

/// `09:30 PM`, or `21:30`.
pub fn time(at: DateTime<Local>) -> String {
    let format = if TWELVE_HOURS.contains(&region()) {
        "%I:%M %p"
    } else {
        "%H:%M"
    };
    at.format(format).to_string()
}

/// `Friday, December 25`, or `Friday 25 December`.
pub fn day(date: NaiveDate) -> String {
    let format = if MONTH_FIRST.contains(&region()) {
        "%A, %B %-d"
    } else {
        "%A %-d %B"
    };
    date.format(format).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_region_in_a_locale() {
        for locale in ["de-DE", "de_DE.UTF-8", "de_DE@euro", "sr-Latn-DE"] {
            assert_eq!(of_locale(locale), Some("DE"), "{locale}");
        }
        for locale in ["", "C.UTF-8", "en", "POSIX"] {
            assert_eq!(of_locale(locale), None, "{locale}");
        }
    }
}
