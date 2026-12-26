//! What a plugin asks for. It only runs once the user allowed all of that,
//! and is asked again when it asks for something else.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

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
        domains.retain(|domain| domain.trim() != "*" || has_reason);
        domains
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

/// What a scope lets a plugin do.
pub fn describe(scope: &str) -> &str {
    match scope {
        ANILIST => "Read and change your AniList lists",
        ANILIST_TOKEN => "Use your AniList login itself",
        DATABASE => "Read your user name and which files you have",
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
    fn all_of_the_internet_needs_a_reason() {
        let mut asked_for = Permissions::default();
        let access = &mut asked_for.allow.network_access;
        access.allowed_domains = vec!["*".to_owned(), "a.example".to_owned()];
        assert_eq!(asked_for.domains(), ["a.example"]);
        asked_for.allow.network_access.reasoning = "Any instance".to_owned();
        assert_eq!(asked_for.domains(), ["*", "a.example"]);
    }
}
