//! Extensions: sources of torrents, streams and manga written in JavaScript,
//! from the marketplace of Seanime, whose API they're made for.

mod cipher;
mod compile;
mod document;
mod fetch;
mod host;
mod manifest;
mod marketplace;
mod providers;
mod runtime;
mod storage;

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use rusqlite::params;

pub use self::fetch::{agent as public_agent, picture};
use self::manifest::SavedConfig;
pub use self::manifest::{ConfigField, Kind, Manifest};
pub use self::marketplace::{Entry, marketplace, update_all, updates};
use self::providers::Provider;
pub use self::runtime::LogLine;
use self::runtime::{Log, Runtime};
use self::storage::Storage;
use crate::db::{Db, to_json};
use crate::providers::{MangaProvider, OnlineProvider, TorrentProvider};
use crate::util::http;
use crate::util::{Error, Result, unix_now};

pub struct Extensions {
    db: Arc<Db>,
    /// By id. A change replaces the whole extension, which stops it.
    installed: Mutex<BTreeMap<String, Arc<Extension>>>,
}

/// One that's installed.
pub struct Extension {
    pub manifest: Manifest,
    pub is_on: bool,
    pub config: SavedConfig,
    code: String,
    installed_at: i64,
    db: Arc<Db>,
    log: Arc<Log>,
    /// Once it was needed.
    runtime: Mutex<Option<Arc<Runtime>>>,
}

impl Extension {
    /// Starts it if it isn't running yet.
    fn runtime(&self) -> Result<Arc<Runtime>> {
        // Held while it starts: others that need it wait for that.
        let mut runtime = lock(&self.runtime);
        if let Some(runtime) = &*runtime {
            return Ok(Arc::clone(runtime));
        }
        let named = |text: String| Error(format!("{}: {text}", self.manifest.name));
        if let Some(problem) = self.config_error() {
            return Err(named(problem.to_owned()));
        }
        let values = self.manifest.values(&self.config);
        let mut code = manifest::fill_in(&self.code, &values);
        let id = &self.manifest.id;
        let storage = Storage::new(Arc::clone(&self.db), id);
        let start = || {
            if self.manifest.is_typescript() {
                code = compile::to_javascript(&code)?;
            }
            Runtime::start(id, code, values, storage, Arc::clone(&self.log))
        };
        let started = start().map_err(|e| {
            self.log.add("error", e.0.clone());
            named(e.0)
        })?;
        Ok(Arc::clone(runtime.insert(Arc::new(started))))
    }

    pub fn config_error(&self) -> Option<&'static str> {
        self.manifest.config_error(&self.config)
    }

    pub fn log_lines(&self) -> Vec<LogLine> {
        self.log.lines()
    }

    /// What it's set to, or would be by default.
    pub fn values(&self) -> BTreeMap<String, String> {
        self.manifest.values(&self.config)
    }

    /// The same one, to be started anew.
    fn changed(&self, is_on: bool, config: SavedConfig) -> Self {
        Self {
            manifest: self.manifest.clone(),
            is_on,
            config,
            code: self.code.clone(),
            installed_at: self.installed_at,
            db: Arc::clone(&self.db),
            log: Arc::clone(&self.log),
            runtime: Mutex::default(),
        }
    }

    fn save(&self) -> Result<()> {
        self.db.conn().execute(
            "INSERT INTO extensions(id, manifest, payload, enabled, user_config, installed_at, updated_at)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7)
             ON CONFLICT(id) DO UPDATE SET manifest = excluded.manifest, payload = excluded.payload,
                enabled = excluded.enabled, user_config = excluded.user_config, updated_at = excluded.updated_at",
            params![
                self.manifest.id,
                to_json(&self.manifest),
                self.code,
                self.is_on,
                to_json(&self.config),
                self.installed_at,
                unix_now(),
            ],
        )?;
        Ok(())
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
        }
    }

    /// All that are installed, by name.
    pub fn installed(&self) -> Vec<Arc<Extension>> {
        let mut installed: Vec<_> = lock(&self.installed).values().cloned().collect();
        installed.sort_by_key(|e| e.manifest.name.to_lowercase());
        installed
    }

    fn get(&self, id: &str) -> Result<Arc<Extension>> {
        let installed = lock(&self.installed);
        let found = installed.get(id).cloned();
        found.ok_or_else(|| Error::new("The extension isn't installed anymore."))
    }

    fn put(&self, extension: Extension) -> Result<()> {
        extension.save()?;
        let id = extension.manifest.id.clone();
        // The old one is only let go, and stops, after the lock is.
        let _old = lock(&self.installed).insert(id, Arc::new(extension));
        Ok(())
    }

    /// Installs an extension from the address of its manifest, or its latest
    /// version over the one that's there. Gives its name.
    pub fn install(&self, manifest_uri: &str) -> Result<String> {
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
        let name = manifest.name.clone();
        self.put(Extension {
            is_on: old.as_ref().is_none_or(|old| old.is_on),
            config: old
                .as_ref()
                .map(|old| old.config.clone())
                .unwrap_or_default(),
            installed_at: old.as_ref().map_or_else(unix_now, |old| old.installed_at),
            log: old.map_or_else(Arc::default, |old| Arc::clone(&old.log)),
            manifest,
            code,
            db: Arc::clone(&self.db),
            runtime: Mutex::default(),
        })?;
        Ok(name)
    }

    /// Removes an extension and what it kept.
    pub fn uninstall(&self, id: &str) -> Result<()> {
        self.db
            .conn()
            .execute("DELETE FROM extensions WHERE id = ?1", [id])?;
        let _old = lock(&self.installed).remove(id);
        Storage::new(Arc::clone(&self.db), id).clear()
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
                runtime: Mutex::default(),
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
    let manifest: serde_json::Value = http::get_json(manifest_uri)?;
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
