//! The list of extensions there are.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use super::manifest::{Kind, Manifest};
use crate::backend::Backend;
use crate::util::Result;
use crate::util::http;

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
    match http::get_json::<Vec<Entry>>(url) {
        Ok(entries) => {
            backend.db.cache(&key, &entries, KEEP);
            Ok(entries)
        }
        Err(e) => backend.db.cached_stale(&key).ok_or(e),
    }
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
    use std::sync::Arc;

    use super::*;
    use crate::db::Db;
    use crate::extensions::Extensions;
    use crate::settings::Settings;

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
            if extension.config_error().is_none() {
                extension.runtime()?;
            }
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
