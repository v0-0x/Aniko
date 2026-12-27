//! The list of extensions there are.

use std::collections::BTreeMap;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::lock;
use super::manifest::{Kind, Manifest};
use super::runtime::drop_nulls;
use crate::backend::Backend;
use crate::util::{Error, Result, http};

const KEEP: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub version: String,
    pub author: String,
    pub description: String,
    #[serde(rename = "type")]
    pub kind: Kind,
    pub lang: String,
    pub icon: String,
    #[serde(rename = "manifestURI")]
    pub manifest_uri: String,
    pub website: String,
    /// The scan of its code for malware.
    pub permalink: String,
    /// How many scanners object to it, like "0/62".
    pub flags: String,
    /// Those who made Seanime made it too.
    pub official: bool,
    pub working_tag: bool,
    pub broken_tag: bool,
    pub deprecated_tag: bool,
    pub stars: i64,
    pub updated_at: String,
}

/// The extensions that can be installed; the last ones known when offline.
pub fn marketplace(backend: &Backend, refresh: bool) -> Result<Vec<Entry>> {
    let url = &backend.settings().extensions.marketplace_url;
    let key = format!("marketplace:{url}");
    if let Some(entries) = backend.db.cached(&key).filter(|_| !refresh) {
        return Ok(entries);
    }
    match http::get_json(url).and_then(read) {
        Ok(entries) => {
            backend.db.cache(&key, &entries, KEEP);
            Ok(entries)
        }
        Err(e) => backend.db.cached_stale(&key).ok_or(e),
    }
}

/// The list, which some have inside of something else.
fn read(mut list: Value) -> Result<Vec<Entry>> {
    if let Some(inner) = list.get_mut("extensions") {
        list = inner.take();
    }
    drop_nulls(&mut list);
    let entries: Vec<Entry> = serde_json::from_value(list)
        .map_err(|e| Error(format!("That isn't a list of extensions: {e}.")))?;
    let is_whole = |e: &Entry| !e.id.is_empty() && !e.manifest_uri.is_empty();
    Ok(entries.into_iter().filter(is_whole).collect())
}

/// What the plugins of the list ask for that Sabiko has nothing for, by the
/// addresses of their manifests, where that's kept for a day.
pub fn missing_scopes(backend: &Backend, entries: &[Entry]) -> BTreeMap<String, Vec<String>> {
    const AT_ONCE: usize = 4;
    let key = |uri: &str| format!("marketplace-scopes:{uri}");
    let missing = |uri: &str| -> Option<Vec<String>> {
        if let Some(known) = backend.db.cached(&key(uri)) {
            return Some(known);
        }
        let mut manifest = http::get_json(uri).ok()?;
        drop_nulls(&mut manifest);
        let manifest: Manifest = serde_json::from_value(manifest).ok()?;
        let missing = manifest.permissions();
        let missing: Vec<String> = missing.unsupported().map(str::to_owned).collect();
        backend.db.cache(&key(uri), &missing, 24 * KEEP);
        Some(missing)
    };
    let plugins = entries.iter().filter(|e| e.kind == Kind::Plugin);
    let left = Mutex::new(plugins.map(|e| &e.manifest_uri));
    let found = Mutex::new(BTreeMap::new());
    let look = || {
        while let Some(uri) = lock(&left).next() {
            if let Some(missing) = missing(uri) {
                lock(&found).insert(uri.clone(), missing);
            }
        }
    };
    std::thread::scope(|scope| {
        for _ in 0..AT_ONCE {
            scope.spawn(look);
        }
    });
    found.into_inner().unwrap_or_else(PoisonError::into_inner)
}

/// The ids of installed extensions that have a newer version, and that.
pub fn updates(backend: &Backend) -> Vec<(String, String)> {
    let installed = backend.extensions.installed();
    let newer = |extension: &super::Extension| {
        let known = &extension.manifest;
        let latest: Manifest = http::get_json(&known.manifest_uri).ok()?;
        let is_newer = !latest.version.is_empty() && latest.version != known.version;
        is_newer.then(|| (known.id.clone(), latest.version))
    };
    std::thread::scope(|scope| {
        let newer = &newer;
        let asked: Vec<_> = installed
            .iter()
            .map(|extension| scope.spawn(move || newer(extension)))
            .collect();
        let answers = asked.into_iter().filter_map(|asked| asked.join().ok());
        answers.flatten().collect()
    })
}

/// Installs the newer versions there are.
pub fn update_all(backend: &Backend) {
    let newer = updates(backend);
    for extension in backend.extensions.installed() {
        let manifest = &extension.manifest;
        if newer.iter().any(|(id, _)| *id == manifest.id)
            && let Err(e) = backend.extensions.install(&manifest.manifest_uri)
        {
            crate::log!("{}: {e}", manifest.name);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::{Arc, Weak};

    use serde_json::json;

    use super::*;
    use crate::db::Db;
    use crate::extensions::Extensions;
    use crate::settings::Settings;

    #[test]
    fn reads_lists() {
        let one = json!([{ "id": "a", "manifestURI": "https://a.example/", "stars": null }, {}]);
        let ids = |list: Value| -> Vec<String> {
            read(list).unwrap().into_iter().map(|e| e.id).collect()
        };
        assert_eq!(ids(one.clone()), ["a"]);
        assert_eq!(ids(json!({ "extensions": one })), ["a"]);
        assert!(read(json!("no")).is_err());
    }

    /// Whether the real ones install and start; what they find isn't looked at.
    #[test]
    #[ignore = "it downloads all of the marketplace"]
    fn runs_the_marketplaces_extensions() {
        let url = Settings::default().extensions.marketplace_url;
        let entries: Vec<Entry> = http::get_json(&url).unwrap();
        let entries: Vec<_> = entries.iter().filter(|e| e.kind.is_supported()).collect();
        let extensions = Extensions::new(Arc::new(Db::in_memory()));
        let try_out = |entry: &Entry| -> Result<()> {
            extensions.install(&entry.manifest_uri)?;
            let extension = extensions.get(&entry.id)?;
            if extension.config_error().is_some() {
                return Ok(());
            }
            if extension.is_plugin() {
                let plugin = extension.plugin(Weak::new())?;
                std::thread::sleep(Duration::from_secs(2));
                println!("{}: {}", entry.id, plugin.board.shown().summary());
                for line in extension.log_lines().iter().filter(|l| l.level == "error") {
                    println!("    {}", line.text);
                }
            } else {
                extension.runtime()?;
            }
            extension.stop();
            Ok(())
        };
        let failed: Vec<String> = std::thread::scope(|scope| {
            let try_out = &try_out;
            let chunks = entries.chunks(entries.len().div_ceil(12));
            let tried: Vec<_> = chunks
                .map(|entries| {
                    scope.spawn(move || {
                        let failed = entries.iter().filter_map(|e| Some((e, try_out(e).err()?)));
                        failed
                            .map(|(e, why)| format!("{}: {why}", e.id))
                            .collect::<Vec<_>>()
                    })
                })
                .collect();
            tried.into_iter().flat_map(|t| t.join().unwrap()).collect()
        });
        println!(
            "{} of {} failed\n{}",
            failed.len(),
            entries.len(),
            failed.join("\n")
        );
        assert!(failed.len() * 10 < entries.len());
    }
}
