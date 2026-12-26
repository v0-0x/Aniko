//! An extension running: a JavaScript engine on a thread of its own, with
//! its timers and requests.

use std::cell::Cell;
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use rquickjs::context::EvalOptions;
use rquickjs::function::IntoArgs;
use rquickjs::{CatchResultExt, CaughtError, Context, Ctx, Function, Object, Value};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::browser;
use super::fetch::Answer;
use super::host::{Bytes, Ended, Host, Timers};
use super::plugins;
use super::reach::Reach;
use super::storage::Storage;
use crate::db::to_json;
use crate::util::{Error, Result, unix_now};

const PRELUDE: &str = include_str!("prelude.js");

/// How long an answer may take, with its requests.
const CALL_TIMEOUT: Duration = Duration::from_secs(90);
/// How long it may compute without a pause.
const RUN_TIMEOUT: Duration = Duration::from_secs(30);
const MAX_MEMORY: usize = 512 << 20;
const MAX_STACK: usize = 2 << 20;

/// Until when what runs now may go on.
#[derive(Clone)]
pub struct Deadline(Rc<Cell<Instant>>);

impl Deadline {
    fn new() -> Self {
        Self(Rc::new(Cell::new(Instant::now() + RUN_TIMEOUT)))
    }

    fn renew(&self) {
        self.0.set(Instant::now() + RUN_TIMEOUT);
    }

    /// Does something of Sabiko's meanwhile, which doesn't count.
    pub fn outside<T>(&self, work: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let done = work();
        self.0.set(self.0.get() + started.elapsed());
        done
    }
}

pub enum Event {
    Call {
        method: &'static str,
        /// Its arguments, as a JSON list.
        args: String,
        reply: Sender<Result<String, String>>,
    },
    /// How a request ended, by its number.
    Answered(u32, Result<Box<(Answer, Vec<u8>)>>),
    /// The same for what a browser was to do.
    Browsed(u32, Result<browser::Answer>),
    /// Something happened in a browser's page, by its number, as JSON.
    InBrowser(u32, String),
    /// Something happened in what a plugin shows, as JSON.
    Shown(String),
    /// Something happened in the app, and what that was about.
    Hook(&'static str, String),
    Stop,
}

/// What an extension wrote to its console.
#[derive(Default)]
pub struct Log(Mutex<VecDeque<LogLine>>);

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct LogLine {
    pub at: i64,
    /// `info`, `warn` or `error`.
    pub level: String,
    pub text: String,
}

impl Log {
    const MAX: usize = 300;

    pub fn add(&self, level: &str, text: String) {
        let mut lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        if lines.len() == Self::MAX {
            lines.pop_front();
        }
        lines.push_back(LogLine {
            at: unix_now(),
            level: level.to_owned(),
            text,
        });
    }

    pub fn lines(&self) -> Vec<LogLine> {
        let lines = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        lines.iter().cloned().collect()
    }
}

/// What runs, and what it gets.
pub struct Program {
    pub id: String,
    /// JavaScript.
    pub code: String,
    pub preferences: BTreeMap<String, String>,
    /// Where it may keep something.
    pub storage: Option<Storage>,
    pub reach: Reach,
    pub log: Arc<Log>,
    /// Set to have it stop, also while it starts.
    pub is_stopped: Arc<AtomicBool>,
    /// What a plugin gets besides.
    pub plugin: Option<plugins::Host>,
}

/// Stops the extension when it's dropped.
pub struct Runtime {
    events: Sender<Event>,
    is_stopped: Arc<AtomicBool>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.stop();
    }
}

impl Runtime {
    /// Starts an extension, and waits until it's ready.
    pub fn start(program: Program) -> Result<Self> {
        let (events, received) = mpsc::channel();
        let (ready, is_ready) = mpsc::channel();
        let sender = events.clone();
        let is_stopped = Arc::clone(&program.is_stopped);
        std::thread::Builder::new()
            .name(format!("extension {}", program.id))
            .stack_size(2 * MAX_STACK)
            .spawn(move || run(program, sender, &received, &ready))?;
        // The thread ends without a word only if it panics.
        let ended = Err("it stopped".to_owned());
        is_ready.recv().unwrap_or(ended).map_err(Error)?;
        Ok(Self { events, is_stopped })
    }

    pub fn stop(&self) {
        self.is_stopped.store(true, Ordering::Release);
        let _ = self.events.send(Event::Stop);
    }

    /// Tells a plugin of something in what it shows.
    pub fn event(&self, json: String) {
        let _ = self.events.send(Event::Shown(json));
    }

    pub fn hook(&self, name: &'static str, about: String) {
        let _ = self.events.send(Event::Hook(name, about));
    }

    /// Calls a method of the extension's provider with the list of `args`.
    pub fn call<T: DeserializeOwned>(
        &self,
        method: &'static str,
        args: &impl Serialize,
    ) -> Result<T> {
        let (reply, replied) = mpsc::channel();
        let args = to_json(args);
        let call = Event::Call {
            method,
            args,
            reply,
        };
        let stopped = || Error::new("The extension was stopped.");
        self.events.send(call).map_err(|_| stopped())?;
        let result = match replied.recv_timeout(CALL_TIMEOUT) {
            Ok(result) => result.map_err(Error)?,
            Err(RecvTimeoutError::Timeout) => {
                return Err(Error(format!("{method}() took too long.")));
            }
            Err(RecvTimeoutError::Disconnected) => return Err(stopped()),
        };
        let read = || {
            let mut result = serde_json::from_str(&result)?;
            drop_nulls(&mut result);
            serde_json::from_value(result)
        };
        read().map_err(|e| Error(format!("{method}() gave something unexpected: {e}")))
    }
}

/// Extensions write null for what they don't know, whatever it is.
pub fn drop_nulls(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(fields) => {
            fields.retain(|_, value| !value.is_null());
            fields.values_mut().for_each(drop_nulls);
        }
        serde_json::Value::Array(items) => {
            items.retain(|item| !item.is_null());
            items.iter_mut().for_each(drop_nulls);
        }
        _ => {}
    }
}

/// The extension's thread.
fn run(
    program: Program,
    sender: Sender<Event>,
    events: &Receiver<Event>,
    ready: &Sender<Result<(), String>>,
) {
    let deadline = Deadline::new();
    let context = match engine(deadline.clone(), Arc::clone(&program.is_stopped)) {
        Ok(context) => context,
        Err(e) => return drop(ready.send(Err(e.to_string()))),
    };
    context.with(|ctx| {
        let started = Loop::start(&ctx, program, sender, deadline);
        match started.catch(&ctx) {
            Ok(it) => {
                let _ = ready.send(Ok(()));
                it.run(events);
            }
            Err(e) => drop(ready.send(Err(message(&e)))),
        }
    });
}

fn engine(deadline: Deadline, is_stopped: Arc<AtomicBool>) -> rquickjs::Result<Context> {
    let engine = rquickjs::Runtime::new()?;
    engine.set_memory_limit(MAX_MEMORY);
    engine.set_max_stack_size(MAX_STACK);
    engine.set_interrupt_handler(Some(Box::new(move || {
        is_stopped.load(Ordering::Acquire) || Instant::now() > deadline.0.get()
    })));
    Context::full(&engine)
}

fn message(e: &CaughtError<'_>) -> String {
    match e {
        CaughtError::Exception(e) => described(e.as_value()),
        CaughtError::Error(e) => e.to_string(),
        CaughtError::Value(value) => described(value),
    }
}

/// What was thrown: an error's message, or a text.
fn described(thrown: &Value<'_>) -> String {
    let object = thrown.as_object();
    let message = object.and_then(|e| e.get::<_, String>("message").ok());
    let text = message.or_else(|| thrown.as_string()?.to_string().ok());
    text.unwrap_or_else(|| "it failed".to_owned())
}

/// Who waits for the end of a call.
struct Waiting {
    method: &'static str,
    reply: Sender<Result<String, String>>,
}

struct Loop<'js> {
    ctx: Ctx<'js>,
    /// The functions of the prelude.
    prelude: Object<'js>,
    provider: Value<'js>,
    /// The same for a plugin's.
    plugin: Option<Object<'js>>,
    log: Arc<Log>,
    timers: Timers,
    ended: Ended,
    /// By the calls' numbers.
    waiting: HashMap<u32, Waiting>,
    last_call: u32,
    deadline: Deadline,
}

impl<'js> Loop<'js> {
    /// Runs the extension's code, which only defines things, and starts it if
    /// it's a plugin.
    fn start(
        ctx: &Ctx<'js>,
        program: Program,
        events: Sender<Event>,
        deadline: Deadline,
    ) -> rquickjs::Result<Self> {
        let log = Arc::clone(&program.log);
        let (timers, ended) = (Timers::default(), Ended::default());
        let host = Host {
            log: Arc::clone(&log),
            storage: program.storage,
            reach: program.reach,
            has_browser: program.plugin.is_none(),
            preferences: program.preferences,
            events,
        };
        let host = host.object(ctx, Rc::clone(&timers), Rc::clone(&ended))?;
        let prelude: Function<'js> = ctx.eval(PRELUDE)?;
        let prelude = prelude.call((host,))?;
        let plugin = program.plugin.map(|plugin| {
            let host = Object::new(ctx.clone())?;
            plugin.add_to(&host, Arc::clone(&log), deadline.clone())?;
            let prelude: Function<'js> = ctx.eval(plugins::PRELUDE)?;
            prelude.call::<_, Object<'js>>((host,))
        });
        let plugin = plugin.transpose()?;
        let mut options = EvalOptions::default();
        options.strict = false;
        ctx.eval_with_options::<(), _>(program.code, options)?;
        if let Some(plugin) = &plugin {
            deadline.renew();
            plugin.get::<_, Function<'js>>("start")?.call::<_, ()>(())?;
        }
        // A class isn't a property of the global object.
        let provider = "typeof Provider === 'undefined' ? undefined : Provider";
        Ok(Self {
            provider: ctx.eval(provider)?,
            ctx: ctx.clone(),
            prelude,
            plugin,
            log,
            timers,
            ended,
            waiting: HashMap::new(),
            last_call: 0,
            deadline,
        })
    }

    fn run(mut self, events: &Receiver<Event>) {
        loop {
            self.finish_jobs();
            for id in self.due_timers() {
                self.enter("due", (id,));
            }
            let next = self.timers.borrow().peek().map(|Reverse((due, _))| *due);
            let event = match next {
                Some(due) => {
                    let left = due.saturating_duration_since(Instant::now());
                    match events.recv_timeout(left) {
                        Err(RecvTimeoutError::Timeout) => continue,
                        event => event.ok(),
                    }
                }
                None => events.recv().ok(),
            };
            match event {
                Some(Event::Call {
                    method,
                    args,
                    reply,
                }) => {
                    self.last_call += 1;
                    let id = self.last_call;
                    self.waiting.insert(id, Waiting { method, reply });
                    self.enter("call", (id, self.provider.clone(), method, args));
                }
                Some(Event::Answered(id, Ok(answer))) => {
                    let (answer, body) = *answer;
                    self.enter("answered", (id, to_json(&answer), Bytes(body)));
                }
                Some(Event::Answered(id, Err(e))) => {
                    self.log.add("warn", e.0.clone());
                    self.enter("failed", (id, e.0));
                }
                Some(Event::Browsed(id, Ok(answer))) => {
                    let (json, bytes) = match answer {
                        browser::Answer::Json(json) => (Some(json.to_string()), None),
                        browser::Answer::Bytes(bytes) => (None, Some(Bytes(bytes))),
                    };
                    self.enter("browsed", (id, json, bytes));
                }
                Some(Event::Browsed(id, Err(e))) => {
                    self.log.add("warn", e.0.clone());
                    self.enter("failed", (id, e.0));
                }
                Some(Event::InBrowser(tab, event)) => self.enter("inBrowser", (tab, event)),
                Some(Event::Shown(event)) => self.enter_plugin("event", (event,)),
                Some(Event::Hook(name, about)) => self.enter_plugin("hook", (name, about)),
                Some(Event::Stop) | None => return,
            }
        }
    }

    /// Calls one of the prelude's functions.
    fn enter(&mut self, function: &str, args: impl IntoArgs<'js>) {
        self.call(self.prelude.clone(), function, args);
    }

    fn enter_plugin(&mut self, function: &str, args: impl IntoArgs<'js>) {
        if let Some(plugin) = self.plugin.clone() {
            self.call(plugin, function, args);
        }
    }

    fn call(&mut self, of: Object<'js>, function: &str, args: impl IntoArgs<'js>) {
        self.deadline.renew();
        let function = of.get::<_, Function<'js>>(function);
        let result = function.and_then(|f| f.call::<_, ()>(args));
        if let Err(e) = result.catch(&self.ctx) {
            self.log.add("error", message(&e));
        }
        self.finish_jobs();
    }

    /// Goes on with what waited for a promise, and tells of calls that ended.
    fn finish_jobs(&mut self) {
        while let Err(e) = self.ctx.drain_jobs() {
            let text = e.into_value(&self.ctx).map(|e| described(&e));
            let text = text.unwrap_or_else(|e| e.to_string());
            self.log.add("error", text);
        }
        for (id, result) in self.ended.take() {
            let Some(call) = self.waiting.remove(&id) else {
                continue;
            };
            if let Err(e) = &result {
                self.log.add("error", format!("{}: {e}", call.method));
            }
            let _ = call.reply.send(result);
        }
    }

    fn due_timers(&self) -> Vec<u32> {
        let now = Instant::now();
        let mut timers = self.timers.borrow_mut();
        let mut due = Vec::new();
        while let Some(Reverse((at, id))) = timers.peek().copied()
            && at <= now
        {
            timers.pop();
            due.push(id);
        }
        due
    }
}
