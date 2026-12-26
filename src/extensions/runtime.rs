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

use super::fetch::Answer;
use super::host::{Bytes, Ended, Host, Timers};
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

pub enum Event {
    Call {
        method: &'static str,
        /// Its arguments, as a JSON list.
        args: String,
        reply: Sender<Result<String, String>>,
    },
    /// How a request ended, by its number.
    Answered(u32, Result<Box<(Answer, Vec<u8>)>>),
    Stop,
}

/// What an extension wrote to its console.
#[derive(Default)]
pub struct Log(Mutex<VecDeque<LogLine>>);

#[derive(Debug, Clone, PartialEq, Eq)]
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

/// Stops the extension when it's dropped.
pub struct Runtime {
    events: Sender<Event>,
    is_stopped: Arc<AtomicBool>,
}

impl Drop for Runtime {
    fn drop(&mut self) {
        self.is_stopped.store(true, Ordering::Release);
        let _ = self.events.send(Event::Stop);
    }
}

impl Runtime {
    /// Starts an extension from its JavaScript, and waits until it's ready.
    pub fn start(
        id: &str,
        code: String,
        preferences: BTreeMap<String, String>,
        storage: Storage,
        log: Arc<Log>,
    ) -> Result<Self> {
        let (events, received) = mpsc::channel();
        let (ready, is_ready) = mpsc::channel();
        let runtime = Self {
            events: events.clone(),
            is_stopped: Arc::default(),
        };
        let is_stopped = Arc::clone(&runtime.is_stopped);
        let host = Host {
            log,
            storage,
            preferences,
            events,
        };
        std::thread::Builder::new()
            .name(format!("extension {id}"))
            .stack_size(2 * MAX_STACK)
            .spawn(move || run(&code, host, &received, &is_stopped, &ready))?;
        // The thread ends without a word only if it panics.
        let ended = Err("it stopped".to_owned());
        is_ready.recv().unwrap_or(ended).map_err(Error)?;
        Ok(runtime)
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
fn drop_nulls(value: &mut serde_json::Value) {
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
    code: &str,
    host: Host,
    events: &Receiver<Event>,
    is_stopped: &Arc<AtomicBool>,
    ready: &Sender<Result<(), String>>,
) {
    let deadline = Rc::new(Cell::new(Instant::now() + RUN_TIMEOUT));
    let context = match engine(Rc::clone(&deadline), Arc::clone(is_stopped)) {
        Ok(context) => context,
        Err(e) => return drop(ready.send(Err(e.to_string()))),
    };
    context.with(|ctx| {
        let started = Loop::start(&ctx, code, host, deadline);
        match started.catch(&ctx) {
            Ok(it) => {
                let _ = ready.send(Ok(()));
                it.run(events);
            }
            Err(e) => drop(ready.send(Err(message(&e)))),
        }
    });
}

fn engine(deadline: Rc<Cell<Instant>>, is_stopped: Arc<AtomicBool>) -> rquickjs::Result<Context> {
    let engine = rquickjs::Runtime::new()?;
    engine.set_memory_limit(MAX_MEMORY);
    engine.set_max_stack_size(MAX_STACK);
    engine.set_interrupt_handler(Some(Box::new(move || {
        is_stopped.load(Ordering::Acquire) || Instant::now() > deadline.get()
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
    log: Arc<Log>,
    timers: Timers,
    ended: Ended,
    /// By the calls' numbers.
    waiting: HashMap<u32, Waiting>,
    last_call: u32,
    /// Until when what runs now may go on.
    deadline: Rc<Cell<Instant>>,
}

impl<'js> Loop<'js> {
    /// Runs the extension's code, which only defines things.
    fn start(
        ctx: &Ctx<'js>,
        code: &str,
        host: Host,
        deadline: Rc<Cell<Instant>>,
    ) -> rquickjs::Result<Self> {
        let log = Arc::clone(&host.log);
        let (timers, ended) = (Timers::default(), Ended::default());
        let host = host.object(ctx, Rc::clone(&timers), Rc::clone(&ended))?;
        let prelude: Function<'js> = ctx.eval(PRELUDE)?;
        let prelude = prelude.call((host,))?;
        let mut options = EvalOptions::default();
        options.strict = false;
        ctx.eval_with_options::<(), _>(code, options)?;
        // A class isn't a property of the global object.
        let provider = "typeof Provider === 'undefined' ? undefined : Provider";
        Ok(Self {
            provider: ctx.eval(provider)?,
            ctx: ctx.clone(),
            prelude,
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
                Some(Event::Stop) | None => return,
            }
        }
    }

    /// Calls one of the prelude's functions.
    fn enter(&mut self, function: &str, args: impl IntoArgs<'js>) {
        self.deadline.set(Instant::now() + RUN_TIMEOUT);
        let function = self.prelude.get::<_, Function<'js>>(function);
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
