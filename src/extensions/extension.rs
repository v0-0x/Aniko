//! One extension that's installed.

use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Weak};

use rusqlite::params;

use super::manifest::{self, Kind, Manifest, SavedConfig};
use super::permissions;
use super::plugins::{Board, Gate, Host, Plugin};
use super::reach::Reach;
use super::runtime::{Log, LogLine, Program, Runtime};
use super::storage::Storage;
use super::{compile, lock};
use crate::backend::Backend;
use crate::db::{Db, to_json};
use crate::util::{Error, Result, unix_now};

pub struct Extension {
    pub manifest: Manifest,
    pub is_on: bool,
    pub config: SavedConfig,
    pub(super) code: String,
    pub(super) installed_at: i64,
    pub(super) db: Arc<Db>,
    pub(super) log: Arc<Log>,
    pub(super) state: State,
}

/// How running it goes.
#[derive(Default)]
pub(super) struct State {
    /// Once it was needed.
    runtime: Mutex<Option<Arc<Runtime>>>,
    is_stopped: Arc<AtomicBool>,
    /// Why it didn't start the last time.
    failure: Mutex<Option<String>>,
}

impl Extension {
    /// Starts it if it isn't running yet.
    pub(super) fn runtime(&self) -> Result<Arc<Runtime>> {
        self.start(None)
    }

    /// Starts it as a plugin.
    pub(super) fn plugin(&self, backend: Weak<Backend>) -> Result<Plugin> {
        let manifest = &self.manifest;
        let reach = Reach::only(&manifest.permissions().domains());
        let board = Arc::new(Board::new(Gate::new(reach, Arc::clone(&self.log))));
        let host = Host {
            name: manifest.name.clone(),
            allowed: manifest.permissions(),
            backend,
            board: Arc::clone(&board),
        };
        Ok(Plugin {
            id: manifest.id.clone(),
            name: manifest.name.clone(),
            icon: manifest.icon.clone(),
            reads_lists: manifest.permissions().has(permissions::ANILIST),
            runtime: self.start(Some(host))?,
            board,
        })
    }

    fn start(&self, plugin: Option<Host>) -> Result<Arc<Runtime>> {
        // Held while it starts: others that need it wait for that.
        let mut runtime = lock(&self.state.runtime);
        if let Some(runtime) = &*runtime {
            return Ok(Arc::clone(runtime));
        }
        let named = |text: String| Error(format!("{}: {text}", self.manifest.name));
        if let Some(problem) = self.config_error() {
            return Err(named(problem.to_owned()));
        }
        let started = self.program(plugin).and_then(Runtime::start);
        // Then it was turned off, which isn't a failure.
        if self.state.is_stopped.load(Ordering::Acquire) {
            return Err(named("it was stopped".to_owned()));
        }
        let failure = started.as_ref().err().map(|e| e.0.clone());
        if let Some(failure) = &failure {
            self.log.add("error", failure.clone());
        }
        *lock(&self.state.failure) = failure;
        let started = started.map_err(|e| named(e.0))?;
        Ok(Arc::clone(runtime.insert(Arc::new(started))))
    }

    fn program(&self, plugin: Option<Host>) -> Result<Program> {
        let preferences = self.values();
        let mut code = manifest::fill_in(&self.code, &preferences);
        if self.manifest.is_typescript() {
            code = compile::to_javascript(&code)?;
        }
        let id = &self.manifest.id;
        let (reach, may_store) = match &plugin {
            Some(plugin) => {
                let may_store = plugin.allowed.has(permissions::STORAGE);
                (plugin.board.gate.reach().clone(), may_store)
            }
            None => (Reach::default(), true),
        };
        Ok(Program {
            id: id.clone(),
            code,
            preferences,
            storage: may_store.then(|| Storage::new(Arc::clone(&self.db), id)),
            reach,
            log: Arc::clone(&self.log),
            is_stopped: Arc::clone(&self.state.is_stopped),
            plugin,
        })
    }

    /// Stops it for good, also while it starts.
    pub(super) fn stop(&self) {
        self.state.is_stopped.store(true, Ordering::Release);
        // Held by who starts it, who then stops.
        if let Ok(runtime) = self.state.runtime.try_lock()
            && let Some(runtime) = &*runtime
        {
            runtime.stop();
        }
    }

    pub fn is_running(&self) -> bool {
        let runtime = self.state.runtime.try_lock();
        runtime.is_ok_and(|runtime| runtime.is_some())
    }

    pub fn is_plugin(&self) -> bool {
        self.manifest.kind == Kind::Plugin
    }

    /// Whether the user allowed what it asks for; only plugins ask.
    pub fn is_granted(&self) -> bool {
        let asked_for = self.manifest.permissions();
        !self.is_plugin() || permissions::is_granted(&self.db, &self.manifest.id, &asked_for)
    }

    /// Why it didn't start the last time it was to.
    pub fn failure(&self) -> Option<String> {
        lock(&self.state.failure).clone()
    }

    pub fn config_error(&self) -> Option<&'static str> {
        self.manifest.config_error(&self.config)
    }

    /// What keeps it from doing its work while it's on.
    pub fn problem(&self, is_granted: bool) -> Option<String> {
        let unset = self.config_error().map(str::to_owned);
        if !self.is_on {
            return unset;
        }
        let not_allowed = (!is_granted).then(|| "Waits for your permission".to_owned());
        let failure = || Some(format!("Doesn't start: {}", self.failure()?));
        not_allowed.or(unset).or_else(failure)
    }

    /// Whether there's something to set up.
    pub fn has_settings(&self) -> bool {
        let config = self.manifest.user_config.as_ref();
        config.is_some_and(|c| !c.fields.is_empty())
    }

    pub fn log_lines(&self) -> Vec<LogLine> {
        self.log.lines()
    }

    /// What it's set to, or would be by default.
    pub fn values(&self) -> BTreeMap<String, String> {
        self.manifest.values(&self.config)
    }

    /// The same one, to be started anew.
    pub(super) fn changed(&self, is_on: bool, config: SavedConfig) -> Self {
        Self {
            manifest: self.manifest.clone(),
            is_on,
            config,
            code: self.code.clone(),
            installed_at: self.installed_at,
            db: Arc::clone(&self.db),
            log: Arc::clone(&self.log),
            state: State::default(),
        }
    }

    pub(super) fn save(&self) -> Result<()> {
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
