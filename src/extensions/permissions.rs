//! What a plugin asks for. It only runs once the user allowed all of that,
//! and is asked again when it asks for something else.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use super::reach::is_everywhere;
use crate::db::{Db, to_json};
use crate::util::Result;

/// What a plugin's manifest says of it as one.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct PluginPart {
    /// Of the API it's made for.
    pub version: String,
    pub permissions: Permissions,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Permissions {
    pub scopes: Vec<String>,
    pub allow: Allow,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Allow {
    pub network_access: NetworkAccess,
    /// Changes to Seanime's pages, which don't exist here.
    pub unsafe_flags: Vec<UnsafeFlag>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct NetworkAccess {
    pub allowed_domains: Vec<String>,
    /// Why it needs them.
    pub reasoning: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct UnsafeFlag {
    pub flag: String,
    pub reason: String,
}

pub const ANILIST: &str = "anilist";
pub const ANILIST_TOKEN: &str = "anilist-token";
pub const DATABASE: &str = "database";
pub const STORAGE: &str = "storage";

/// What's of use here; the others are of parts of Seanime that Sabiko lacks.
const SUPPORTED: [&str; 4] = [ANILIST, ANILIST_TOKEN, DATABASE, STORAGE];

impl Permissions {
    pub fn has(&self, scope: &str) -> bool {
        self.scopes.iter().any(|s| s == scope)
    }

    /// Where it may send requests. All of the internet only with a reason.
    pub fn domains(&self) -> Vec<String> {
        let access = &self.allow.network_access;
        let has_reason = !access.reasoning.trim().is_empty();
        let mut domains = access.allowed_domains.clone();
        domains.retain(|domain| !is_everywhere(domain) || has_reason);
        domains
    }

    /// Whether that's any website.
    pub fn is_for_any_site(&self) -> bool {
        self.domains().iter().any(|domain| is_everywhere(domain))
    }

    /// The scopes that Sabiko has nothing for.
    pub fn unsupported(&self) -> impl Iterator<Item = &str> {
        let scopes = self.scopes.iter().map(String::as_str);
        scopes.filter(|scope| !SUPPORTED.contains(scope))
    }

    /// What the user allowed when they allowed this.
    fn fingerprint(&self) -> String {
        let digest = Sha256::digest(to_json(self));
        digest.iter().map(|byte| format!("{byte:02x}")).collect()
    }
}

fn key(id: &str) -> String {
    format!("ext_grant:{id}")
}

pub fn grant(db: &Db, id: &str, asked_for: &Permissions) -> Result<()> {
    db.set_kv(&key(id), &asked_for.fingerprint())
}

pub fn is_granted(db: &Db, id: &str, asked_for: &Permissions) -> bool {
    let granted: Option<String> = db.get_kv(&key(id));
    granted.is_some_and(|granted| granted == asked_for.fingerprint())
}

pub fn revoke(db: &Db, id: &str) -> Result<()> {
    db.delete_kv(&key(id))
}

/// What none of them gets.
pub const LIMITS: &str = "Plugins see which page is open here. They can't open your files, run programs or reach your home network.";

/// One thing that a plugin asks for, in words.
#[derive(Debug, PartialEq, Serialize)]
pub struct Point {
    pub topic: Topic,
    pub text: String,
    /// Why, as the plugin says.
    pub reason: String,
    /// It's not to be allowed lightly.
    #[serde(rename = "isRisky")]
    pub is_risky: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Topic {
    Usual,
    Login,
    Web,
}

impl Permissions {
    /// What it asks for; one that it's nothing, when that's so.
    pub fn points(&self) -> Vec<Point> {
        let unsupported: Vec<_> = self.unsupported().collect();
        let known = self.scopes.iter().map(String::as_str);
        let scopes = known.filter(|scope| !unsupported.contains(scope));
        let mut points: Vec<_> = scopes
            .map(|scope| Point {
                topic: if scope == ANILIST_TOKEN {
                    Topic::Login
                } else {
                    Topic::Usual
                },
                text: describe(scope).to_owned(),
                reason: String::new(),
                is_risky: scope == ANILIST_TOKEN,
            })
            .collect();
        let domains = self.domains();
        if !domains.is_empty() {
            let is_risky = self.is_for_any_site();
            points.push(Point {
                topic: Topic::Web,
                text: if is_risky {
                    "Connect to any website".to_owned()
                } else {
                    format!("Connect to {}", domains.join(", "))
                },
                reason: self.allow.network_access.reasoning.trim().to_owned(),
                is_risky,
            });
        }
        if self.scopes.is_empty() && domains.is_empty() {
            points.push(Point {
                topic: Topic::Usual,
                text: "Nothing special".to_owned(),
                reason: String::new(),
                is_risky: false,
            });
        }
        points
    }

    /// What else there is to know before it's allowed.
    pub fn remarks(&self) -> Vec<String> {
        let mut remarks = Vec::new();
        if self.has(ANILIST_TOKEN) {
            let text = "It can act as you on AniList. Only allow that if you trust its author.";
            remarks.push(text.to_owned());
        }
        let mut missing: Vec<_> = self.unsupported().collect();
        missing.sort_unstable();
        if !missing.is_empty() {
            let missing = missing.join(", ");
            remarks.push(format!(
                "Aniko has nothing for {missing}: what needs that doesn't work."
            ));
        }
        if !self.allow.unsafe_flags.is_empty() {
            let text = "It also wants to change Seanime's pages, which Aniko doesn't have.";
            remarks.push(text.to_owned());
        }
        remarks.push(LIMITS.to_owned());
        remarks
    }
}

/// What a scope lets a plugin do.
pub fn describe(scope: &str) -> &str {
    match scope {
        ANILIST => "Read and change your AniList lists",
        ANILIST_TOKEN => "Use your AniList login itself",
        DATABASE => "Read your user name, and which files you have and where",
        STORAGE => "Keep its own settings and data",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn asks_again_when_more_is_asked_for() {
        let db = Db::in_memory();
        let mut asked_for = Permissions {
            scopes: vec![STORAGE.to_owned()],
            ..Permissions::default()
        };
        assert!(!is_granted(&db, "one", &asked_for));
        grant(&db, "one", &asked_for).unwrap();
        assert!(is_granted(&db, "one", &asked_for) && !is_granted(&db, "two", &asked_for));
        asked_for.scopes.push(ANILIST_TOKEN.to_owned());
        assert!(!is_granted(&db, "one", &asked_for));
    }

    #[test]
    fn says_what_is_asked_for() {
        let mut asked_for = Permissions::default();
        assert_eq!(asked_for.points()[0].text, "Nothing special");
        assert_eq!(asked_for.remarks().len(), 1);
        asked_for.scopes = [ANILIST_TOKEN, "playback"].map(str::to_owned).to_vec();
        asked_for.allow.network_access = NetworkAccess {
            allowed_domains: vec!["*".to_owned()],
            reasoning: "Any instance".to_owned(),
        };
        let points = asked_for.points();
        let topics: Vec<_> = points.iter().map(|p| (p.topic, p.is_risky)).collect();
        assert_eq!(topics, [(Topic::Login, true), (Topic::Web, true)]);
        assert_eq!(points[1].reason, "Any instance");
        assert!(asked_for.remarks()[1].contains("playback"));
    }

    #[test]
    fn all_of_the_internet_needs_a_reason() {
        let mut asked_for = Permissions::default();
        let access = &mut asked_for.allow.network_access;
        access.allowed_domains = vec!["*".to_owned(), "a.example".to_owned()];
        assert_eq!(asked_for.domains(), ["a.example"]);
        asked_for.allow.network_access.reasoning = "Any instance".to_owned();
        assert_eq!(asked_for.domains(), ["*", "a.example"]);
        for hidden in ["https://*", "*/", "*:443"] {
            let access = &mut asked_for.allow.network_access;
            access.allowed_domains = vec![hidden.to_owned()];
            let points = asked_for.points();
            assert_eq!(
                (&*points[0].text, points[0].is_risky),
                ("Connect to any website", true)
            );
            asked_for.allow.network_access.reasoning.clear();
            assert!(asked_for.domains().is_empty());
            asked_for.allow.network_access.reasoning = "Any instance".to_owned();
        }
    }
}
