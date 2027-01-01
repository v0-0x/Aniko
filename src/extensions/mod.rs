//! Extensions: sources of torrents, streams and manga, and plugins, written in
//! JavaScript. They're from the marketplace of Seanime, whose API they're made
//! for.

mod agent;
pub mod browser;
pub mod cipher;
mod compile;
mod document;
mod extension;
mod fetch;
mod host;
mod manifest;
mod marketplace;
pub mod permissions;
pub mod plugins;
mod providers;
mod reach;
mod runtime;
mod storage;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use serde_json::Value;

pub use self::agent::agent as public_agent;
pub use self::extension::Extension;
use self::extension::State;
pub use self::fetch::picture;
/// Asking sites as browsers do.
pub mod web {
    pub use super::fetch::{BROWSER, get, post};
}
use self::manifest::SavedConfig;
pub use self::manifest::{ConfigField, Kind, Manifest};
pub use self::marketplace::{Entry, marketplace, missing_scopes, update_all, updates};
use self::permissions::Permissions;
use self::plugins::Plugin;
use self::providers::Provider;
pub use self::reach::Reach;
pub use self::runtime::LogLine;
use self::storage::Storage;
use crate::anilist::MediaKind;
use crate::backend::Backend;
use crate::db::Db;
use crate::providers::{MangaProvider, OnlineProvider, TorrentProvider};
use crate::util::http;
use crate::util::{Error, Result, unix_now};

pub struct Extensions {
    db: Arc<Db>,
    /// By id. A change replaces the whole extension, and stops the old one.
    installed: Mutex<BTreeMap<String, Arc<Extension>>>,
    /// The plugins that run.
    plugins: Mutex<Arc<Vec<Arc<Plugin>>>>,
    /// What plugins act on, once that's there.
    backend: OnceLock<Weak<Backend>>,
}

/// Starts the plugins that are on.
pub fn start(backend: &Arc<Backend>) {
    let extensions = &backend.extensions;
    if extensions.backend.set(Arc::downgrade(backend)).is_ok() {
        for extension in extensions.installed() {
            extensions.start_plugin(extension);
        }
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Extensions {
    pub fn new(db: Arc<Db>) -> Self {
        let installed = load(&db).unwrap_or_else(|e| {
            crate::log!("extensions: {e}");
            BTreeMap::new()
        });
        Self {
            db,
            installed: Mutex::new(installed),
            plugins: Mutex::default(),
            backend: OnceLock::new(),
        }
    }

    /// All that are installed, by name.
    pub fn installed(&self) -> Vec<Arc<Extension>> {
        let mut installed: Vec<_> = lock(&self.installed).values().cloned().collect();
        installed.sort_by_key(|e| e.manifest.name.to_lowercase());
        installed
    }

    pub fn get(&self, id: &str) -> Result<Arc<Extension>> {
        let installed = lock(&self.installed);
        let found = installed.get(id).cloned();
        found.ok_or_else(|| Error::new("The extension isn't installed anymore."))
    }

    fn put(&self, extension: Extension) -> Result<()> {
        extension.save()?;
        let id = extension.manifest.id.clone();
        let extension = Arc::new(extension);
        let old = lock(&self.installed).insert(id, Arc::clone(&extension));
        if let Some(old) = old {
            self.stop(&old);
        }
        self.start_plugin(extension);
        Ok(())
    }

    fn stop(&self, extension: &Extension) {
        extension.stop();
        self.change_plugins(|plugins| plugins.retain(|p| p.id != extension.manifest.id));
    }

    fn change_plugins(&self, change: impl FnOnce(&mut Vec<Arc<Plugin>>)) {
        let mut plugins = lock(&self.plugins);
        let mut changed = Vec::clone(&plugins);
        change(&mut changed);
        *plugins = Arc::new(changed);
        drop(plugins);
        plugins::count_change();
    }

    /// The plugins that run now.
    pub fn plugins(&self) -> Arc<Vec<Arc<Plugin>>> {
        Arc::clone(&lock(&self.plugins))
    }

    /// Starts a plugin, on a thread of its own: it may take long. Others only
    /// start when they're needed.
    fn start_plugin(&self, extension: Arc<Extension>) {
        let is_wanted = extension.is_plugin() && extension.is_on && extension.is_granted();
        let Some(backend) = self.backend.get().filter(|_| is_wanted).cloned() else {
            return;
        };
        std::thread::spawn(move || {
            let started = extension.plugin(backend.clone());
            let Some(backend) = backend.upgrade() else {
                return;
            };
            match started {
                Ok(plugin) => backend.extensions.add_plugin(&backend, &extension, plugin),
                Err(e) => crate::log!("{e}"),
            }
            backend.changed();
        });
    }

    fn add_plugin(&self, backend: &Backend, extension: &Arc<Extension>, plugin: Plugin) {
        let plugin = Arc::new(plugin);
        {
            // Held, so that it isn't replaced meanwhile.
            let installed = lock(&self.installed);
            let id = &extension.manifest.id;
            if !installed
                .get(id)
                .is_some_and(|now| Arc::ptr_eq(now, extension))
            {
                return plugin.runtime.stop();
            }
            self.change_plugins(|plugins| {
                plugins.push(Arc::clone(&plugin));
                plugins.sort_by_key(|plugin| plugin.name.to_lowercase());
            });
        }
        if plugin.reads_lists {
            plugin.tell_lists(&plugins::collection(backend, MediaKind::Anime));
        }
    }

    /// Runs what plugins have for when something happened to the user's
    /// lists.
    pub fn hook(&self, name: &'static str, about: &Value) {
        for plugin in self.plugins().iter() {
            plugin.hook(name, about);
        }
    }

    /// Installs an extension from the address of its manifest, or its latest
    /// version over the one that's there.
    pub fn install(&self, manifest_uri: &str) -> Result<Arc<Extension>> {
        let (manifest, code) = download(manifest_uri.trim())?;
        // So that a mistake shows before the old one is gone.
        if manifest.is_typescript() {
            let values = manifest.values(&SavedConfig::default());
            compile::to_javascript(&manifest::fill_in(&code, &values))?;
        }
        let old = self.get(&manifest.id).ok();
        // Another one of that id would get what was typed in for this one.
        if let Some(old) = old
            .as_ref()
            .filter(|old| old.manifest.manifest_uri != manifest.manifest_uri)
        {
            return Err(Error(format!(
                "{} is installed already, from {}. Remove it first.",
                old.manifest.name, old.manifest.manifest_uri
            )));
        }
        let id = manifest.id.clone();
        self.put(Extension {
            // A plugin first has to be allowed what it asks for.
            is_on: old
                .as_ref()
                .map_or(manifest.kind != Kind::Plugin, |old| old.is_on),
            config: old
                .as_ref()
                .map(|old| old.config.clone())
                .unwrap_or_default(),
            installed_at: old.as_ref().map_or_else(unix_now, |old| old.installed_at),
            log: old.map_or_else(Arc::default, |old| Arc::clone(&old.log)),
            manifest,
            code,
            db: Arc::clone(&self.db),
            state: State::default(),
        })?;
        self.get(&id)
    }

    /// Removes an extension and what it kept.
    pub fn uninstall(&self, id: &str) -> Result<()> {
        self.db
            .conn()
            .execute("DELETE FROM extensions WHERE id = ?1", [id])?;
        let old = lock(&self.installed).remove(id);
        if let Some(old) = old {
            self.stop(&old);
        }
        permissions::revoke(&self.db, id)?;
        Storage::new(Arc::clone(&self.db), id).clear()
    }

    /// Allows a plugin what the user saw it asks for, and turns it on.
    pub fn grant(&self, id: &str, seen: &Permissions) -> Result<()> {
        permissions::grant(&self.db, id, seen)?;
        self.turn(id, true)
    }

    pub fn turn(&self, id: &str, is_on: bool) -> Result<()> {
        let extension = self.get(id)?;
        self.put(extension.changed(is_on, extension.config.clone()))
    }

    pub fn configure(&self, id: &str, values: BTreeMap<String, String>) -> Result<()> {
        let extension = self.get(id)?;
        let version = extension
            .manifest
            .user_config
            .as_ref()
            .map_or(0, |c| c.version);
        let config = SavedConfig { version, values };
        self.put(extension.changed(extension.is_on, config))
    }

    fn providers(&self, kind: Kind) -> impl Iterator<Item = Arc<Provider>> {
        let installed = self.installed().into_iter();
        let is_wanted = move |e: &Arc<Extension>| e.is_on && e.manifest.kind == kind;
        installed
            .filter(is_wanted)
            .map(|e| Arc::new(Provider::new(e)))
    }

    /// The ones that are on, by name; so are those below.
    pub fn torrent_providers(&self) -> Vec<Arc<dyn TorrentProvider>> {
        self.providers(Kind::Torrents).map(|p| p as _).collect()
    }

    pub fn online_providers(&self) -> Vec<Arc<dyn OnlineProvider>> {
        self.providers(Kind::Online).map(|p| p as _).collect()
    }

    pub fn manga_providers(&self) -> Vec<Arc<dyn MangaProvider>> {
        self.providers(Kind::Manga).map(|p| p as _).collect()
    }
}

fn load(db: &Arc<Db>) -> Result<BTreeMap<String, Arc<Extension>>> {
    let conn = db.conn();
    let mut stmt = conn
        .prepare("SELECT manifest, payload, enabled, user_config, installed_at FROM extensions")?;
    let rows = stmt.query_map([], |row| {
        let (manifest, config): (String, String) = (row.get(0)?, row.get(3)?);
        Ok(serde_json::from_str(&manifest)
            .ok()
            .map(|manifest| Extension {
                manifest,
                code: row.get(1).unwrap_or_default(),
                is_on: row.get(2).unwrap_or_default(),
                config: serde_json::from_str(&config).unwrap_or_default(),
                installed_at: row.get(4).unwrap_or_default(),
                db: Arc::clone(db),
                log: Arc::default(),
                state: State::default(),
            }))
    })?;
    let mut installed = BTreeMap::new();
    for extension in rows {
        if let Some(extension) = extension? {
            installed.insert(extension.manifest.id.clone(), Arc::new(extension));
        }
    }
    Ok(installed)
}

/// An extension's manifest and code.
fn download(manifest_uri: &str) -> Result<(Manifest, String)> {
    if !["https://", "http://"]
        .iter()
        .any(|s| manifest_uri.starts_with(s))
    {
        return Err(Error::new("The address has to start with https://."));
    }
    // By way of a value: some manifests have a field twice.
    let mut manifest: Value = http::get_json(manifest_uri)?;
    runtime::drop_nulls(&mut manifest);
    let mut manifest: Manifest = serde_json::from_value(manifest)
        .map_err(|e| Error(format!("That isn't an extension's manifest: {e}.")))?;
    manifest.check()?;
    // Where it came from is where its updates come from.
    manifest.manifest_uri = manifest_uri.to_owned();
    let mut code = std::mem::take(&mut manifest.payload);
    if code.is_empty() && !manifest.payload_uri.is_empty() {
        let bytes = http::get_bytes(&manifest.payload_uri)?;
        code = String::from_utf8_lossy(&bytes).into_owned();
    }
    if code.trim().is_empty() {
        return Err(Error::new("The extension has no code."));
    }
    Ok((manifest, code))
}
