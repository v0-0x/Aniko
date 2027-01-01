//! Parental controls: what a device may watch, as set on the computer that
//! shares its library with it.

use data_encoding::HEXLOWER;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::identity::random;
use crate::anilist::{Media, MediaId};
use crate::util::{Error, Result};

/// AniList's genres, to choose from.
pub const GENRES: [&str; 19] = [
    "Action",
    "Adventure",
    "Comedy",
    "Drama",
    "Ecchi",
    "Fantasy",
    "Hentai",
    "Horror",
    "Mahou Shoujo",
    "Mecha",
    "Music",
    "Mystery",
    "Psychological",
    "Romance",
    "Sci-Fi",
    "Slice of Life",
    "Sports",
    "Supernatural",
    "Thriller",
];

/// Those that count as 18+ whatever AniList says of the anime itself.
const ADULT_GENRES: [&str; 2] = ["Hentai", "Ecchi"];

const MAX_GENRES: usize = 64;
const MAX_IDS: usize = 5000;

fn is_off(on: &bool) -> bool {
    !on
}

fn is_zero(n: &i64) -> bool {
    *n == 0
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Rules {
    /// Nothing that's 18+.
    #[serde(skip_serializing_if = "is_off")]
    pub no_adult: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub genres: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub blocked: Vec<MediaId>,
    /// Nothing but what's allowed, and that whatever it is.
    #[serde(skip_serializing_if = "is_off")]
    pub only_allowed: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub allowed: Vec<MediaId>,
    /// What's kept of the PIN that lifts them on the device: a salt, and the
    /// hash of both.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub pin: String,
    /// In milliseconds.
    #[serde(skip_serializing_if = "is_zero")]
    pub set_at: i64,
}

/// Why an anime can't be watched.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reason {
    Blocked,
    Adult,
    Genre(String),
}

impl Reason {
    pub fn message(&self) -> String {
        match self {
            Self::Blocked => "This anime is blocked on this device (parental controls).".to_owned(),
            Self::Adult => {
                "This anime is 18+: it's blocked on this device (parental controls).".to_owned()
            }
            Self::Genre(genre) => {
                format!("This anime is blocked on this device: {genre} (parental controls).")
            }
        }
    }
}

/// What the rules look at.
#[derive(Debug, Clone, Copy)]
pub struct Subject<'a> {
    pub id: MediaId,
    pub genres: &'a [String],
    /// By AniList's own word, or by its tags.
    pub is_adult: bool,
}

impl<'a> Subject<'a> {
    pub fn new(media: &'a Media, is_mature: bool) -> Self {
        Self {
            id: media.id,
            genres: &media.genres,
            is_adult: media.is_adult || is_mature,
        }
    }
}

impl Rules {
    /// Whether they keep anything away.
    pub fn is_active(&self) -> bool {
        self.no_adult || self.only_allowed || !self.genres.is_empty() || !self.blocked.is_empty()
    }

    /// What they keep away, in a sentence without its end.
    pub fn in_words(&self) -> String {
        let mut parts = Vec::new();
        if self.only_allowed {
            parts.push("only some anime are allowed".to_owned());
        } else {
            if self.no_adult {
                parts.push("18+ anime are blocked".to_owned());
            }
            if !self.genres.is_empty() {
                parts.push(format!("blocked genres: {}", self.genres.join(", ")));
            }
        }
        if !self.blocked.is_empty() {
            parts.push(format!("{} anime blocked", self.blocked.len()));
        }
        let words = parts.join(" · ");
        match words.split_at_checked(1) {
            Some((first, rest)) => first.to_uppercase() + rest,
            None => words,
        }
    }

    /// Whether they depend on more than an anime's id.
    pub fn look_inside(&self) -> bool {
        !self.only_allowed && (self.no_adult || !self.genres.is_empty())
    }

    pub fn reason(&self, anime: Subject<'_>) -> Option<Reason> {
        if self.blocked.contains(&anime.id) {
            return Some(Reason::Blocked);
        }
        if self.only_allowed {
            let is_allowed = self.allowed.contains(&anime.id);
            return (!is_allowed).then_some(Reason::Blocked);
        }
        if self.no_adult && anime.is_adult {
            return Some(Reason::Adult);
        }
        let is_same = |a: &str, b: &str| a.eq_ignore_ascii_case(b);
        let blocked = |genre: &&String| self.genres.iter().any(|g| is_same(g, genre));
        if let Some(genre) = anime.genres.iter().find(blocked) {
            return Some(Reason::Genre(genre.clone()));
        }
        let is_adult = |genre: &String| ADULT_GENRES.iter().any(|g| is_same(g, genre));
        (self.no_adult && anime.genres.iter().any(is_adult)).then_some(Reason::Adult)
    }

    /// The same without what can't be right, in order.
    pub fn clean(mut self) -> Self {
        for genre in &mut self.genres {
            *genre = genre.trim().to_owned();
        }
        self.genres.retain(|g| !g.is_empty() && g.len() <= 40);
        self.genres.sort();
        self.genres.dedup();
        self.genres.truncate(MAX_GENRES);
        for ids in [&mut self.blocked, &mut self.allowed] {
            ids.retain(|id| *id > 0);
            ids.sort_unstable();
            ids.dedup();
            ids.truncate(MAX_IDS);
        }
        self
    }

    /// The strictest of several computers' rules; `None` when they keep
    /// nothing away.
    pub fn merged<'a>(all: impl IntoIterator<Item = &'a Self>) -> Option<Self> {
        let mut merged = Self::default();
        for rules in all.into_iter().filter(|r| r.is_active()) {
            merged.no_adult |= rules.no_adult;
            merged.genres.extend_from_slice(&rules.genres);
            merged.blocked.extend_from_slice(&rules.blocked);
            if merged.only_allowed && rules.only_allowed {
                merged.allowed.retain(|id| rules.allowed.contains(id));
            } else if rules.only_allowed {
                merged.only_allowed = true;
                merged.allowed.clone_from(&rules.allowed);
            }
            merged.set_at = merged.set_at.max(rules.set_at);
        }
        merged.is_active().then(|| merged.clean())
    }

    /// Whether this is the PIN they were set with.
    pub fn is_pin(&self, pin: &str) -> bool {
        let Some((salt, hash)) = self.pin.split_once(':') else {
            return false;
        };
        // Compared by their hashes, which tell nothing of where they differ.
        !pin.is_empty() && Sha256::digest(hash_of(salt, pin)) == Sha256::digest(hash)
    }
}

/// What's kept of a PIN.
pub fn hash_pin(pin: &str) -> Result<String> {
    if !(4..=12).contains(&pin.chars().count()) {
        return Err(Error::new("A PIN has 4 to 12 characters."));
    }
    let salt = HEXLOWER.encode(&random::<8>()?);
    let hash = hash_of(&salt, pin);
    Ok(format!("{salt}:{hash}"))
}

fn hash_of(salt: &str, pin: &str) -> String {
    HEXLOWER.encode(&Sha256::digest(format!("{salt}{pin}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reason(rules: &Rules, id: MediaId, genres: &[&str], is_adult: bool) -> Option<Reason> {
        let genres: Vec<String> = genres.iter().map(|g| (*g).to_owned()).collect();
        rules.reason(Subject {
            id,
            genres: &genres,
            is_adult,
        })
    }

    #[test]
    fn keeps_away_what_they_say() {
        let rules = Rules {
            no_adult: true,
            genres: vec!["Horror".into()],
            blocked: vec![5],
            ..Rules::default()
        };
        let genre = |name: &str| Some(Reason::Genre(name.to_owned()));
        assert_eq!(reason(&rules, 1, &["Action"], false), None);
        assert_eq!(reason(&rules, 2, &[], true), Some(Reason::Adult));
        assert_eq!(
            reason(&rules, 3, &["horror", "Drama"], false),
            genre("horror")
        );
        assert_eq!(
            reason(&rules, 6, &["Comedy", "ecchi"], false),
            Some(Reason::Adult)
        );
        assert_eq!(reason(&rules, 5, &[], false), Some(Reason::Blocked));

        let only = Rules {
            only_allowed: true,
            allowed: vec![7],
            no_adult: true,
            ..Rules::default()
        };
        assert_eq!(reason(&only, 7, &[], true), None);
        assert_eq!(reason(&only, 8, &[], false), Some(Reason::Blocked));
        assert!(!Rules::default().is_active());
    }

    #[test]
    fn takes_the_strictest_of_several() {
        let all = [
            Rules {
                no_adult: true,
                blocked: vec![3],
                ..Rules::default()
            },
            Rules {
                genres: vec!["Ecchi".into()],
                only_allowed: true,
                allowed: vec![1, 2, 3],
                ..Rules::default()
            },
            Rules {
                only_allowed: true,
                allowed: vec![2, 3, 4],
                ..Rules::default()
            },
            Rules::default(),
        ];
        let merged = Rules::merged(&all).unwrap();
        assert!(merged.no_adult && merged.only_allowed);
        assert_eq!((merged.blocked, merged.allowed), (vec![3], vec![2, 3]));
        assert_eq!(merged.genres, ["Ecchi"]);
        assert_eq!(Rules::merged(&all[3..]), None);
    }

    #[test]
    fn knows_the_pin() {
        let rules = Rules {
            pin: hash_pin("4821").unwrap(),
            ..Rules::default()
        };
        assert!(rules.is_pin("4821") && !rules.is_pin("4822") && !rules.is_pin(""));
        assert!(!Rules::default().is_pin(""));
        assert!(hash_pin("123").is_err());
        // As the Electron Aniko keeps it.
        let hash = "f4245c08b7305a4d43da59eb771f4034053e018ab870443a335526337b816690";
        let aniko = Rules {
            pin: format!("0011223344556677:{hash}"),
            ..Rules::default()
        };
        assert!(aniko.is_pin("4821"));
    }

    #[test]
    fn is_written_like_anikos() {
        let rules = Rules {
            no_adult: true,
            allowed: vec![3, 1, 3, -1],
            genres: vec![" Horror ".into(), String::new()],
            ..Rules::default()
        };
        let json = serde_json::to_string(&rules.clean()).unwrap();
        assert_eq!(
            json,
            r#"{"noAdult":true,"genres":["Horror"],"allowed":[1,3]}"#
        );
        assert_eq!(serde_json::to_string(&Rules::default()).unwrap(), "{}");
    }
}
