//! Work done off the window's thread, and what comes of it.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;

use crate::desktop::Window;
use crate::util::{Error, Result};

type Job = Box<dyn FnOnce() + Send>;

/// A few threads that take jobs in turn.
pub struct Pool {
    jobs: Sender<Job>,
    window: Window,
}

impl Pool {
    pub fn new(name: &str, threads: usize, window: Window) -> Self {
        let (jobs, queue) = mpsc::channel::<Job>();
        let queue = Arc::new(Mutex::new(queue));
        for _ in 0..threads {
            let queue = Arc::clone(&queue);
            let spawned = thread::Builder::new().name(name.to_owned()).spawn(move || {
                while let Some(job) = next_job(&queue) {
                    job()
                }
            });
            if let Err(e) = spawned {
                crate::log!("{name}: {e}");
            }
        }
        Self { jobs, window }
    }

    /// Does a job, and has the window drawn once it's done.
    pub fn run<T: Send + 'static>(&self, job: impl FnOnce() -> T + Send + 'static) -> Task<T> {
        self.start(job, false)
    }

    /// The same, but not if its task is gone by the time it's its turn: others
    /// don't wait for what nobody looks at any more.
    pub fn run_if_wanted<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> Task<T> {
        self.start(job, true)
    }

    fn start<T: Send + 'static>(
        &self,
        job: impl FnOnce() -> T + Send + 'static,
        only_if_wanted: bool,
    ) -> Task<T> {
        let (sender, result) = mpsc::sync_channel(1);
        let wanted = Arc::new(());
        let still_wanted = Arc::downgrade(&wanted);
        let window = self.window.clone();
        // Fails only without threads, and then nothing ever comes of it.
        let _ = self.jobs.send(Box::new(move || {
            if only_if_wanted && still_wanted.strong_count() == 0 {
                return;
            }
            // Nobody may be waiting any more.
            let _ = sender.send(job());
            window.redraw();
        }));
        Task {
            result,
            _wanted: wanted,
        }
    }
}

fn next_job(queue: &Mutex<Receiver<Job>>) -> Option<Job> {
    let queue = queue.lock().unwrap_or_else(PoisonError::into_inner);
    queue.recv().ok()
}

/// The result of a job, once it's there.
pub struct Task<T> {
    result: Receiver<T>,
    /// There for as long as someone waits for the result.
    _wanted: Arc<()>,
}

impl<T> Task<T> {
    /// The result, the first time this is asked after it came.
    pub fn take(&self) -> Option<T> {
        self.result.try_recv().ok()
    }
}

/// Something that's fetched, with what was there before while that lasts.
pub struct Fetch<T> {
    value: Option<T>,
    error: Option<Error>,
    task: Option<Task<Result<T>>>,
}

impl<T> Default for Fetch<T> {
    fn default() -> Self {
        Self {
            value: None,
            error: None,
            task: None,
        }
    }
}

impl<T> Fetch<T> {
    /// Fetches it, instead of what was being fetched.
    pub fn start(&mut self, task: Task<Result<T>>) {
        self.task = Some(task);
    }

    /// Takes in what came. Says whether anything did.
    pub fn poll(&mut self) -> bool {
        let Some(result) = self.task.as_ref().and_then(Task::take) else {
            return false;
        };
        self.task = None;
        match result {
            Ok(value) => (self.value, self.error) = (Some(value), None),
            Err(e) => self.error = Some(e),
        }
        true
    }

    /// Shows this until something is fetched.
    pub fn set(&mut self, value: T) {
        self.value = Some(value);
    }

    pub fn get(&self) -> Option<&T> {
        self.value.as_ref()
    }

    pub fn error(&self) -> Option<&Error> {
        self.error.as_ref()
    }

    /// Nothing was asked for yet.
    pub fn is_idle(&self) -> bool {
        self.value.is_none() && self.error.is_none() && self.task.is_none()
    }

    pub fn is_loading(&self) -> bool {
        self.task.is_some()
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    fn wait(fetch: &mut Fetch<i32>) {
        while !fetch.poll() {
            thread::sleep(Duration::from_millis(1));
        }
    }

    #[test]
    fn leaves_out_what_nobody_waits_for() {
        let pool = Pool::new("test", 1, Window::default());
        let (sender, done) = mpsc::channel();
        let job = |name: &'static str| {
            let sender = sender.clone();
            move || sender.send(name).unwrap()
        };
        let (go, wait) = mpsc::channel::<()>();
        let _first = pool.run(move || wait.recv());
        drop(pool.run_if_wanted(job("scrolled past")));
        drop(pool.run(job("to be done anyway")));
        let _task = pool.run_if_wanted(job("on the screen"));
        go.send(()).unwrap();
        let done = [done.recv().unwrap(), done.recv().unwrap()];
        assert_eq!(done, ["to be done anyway", "on the screen"]);
    }

    #[test]
    fn keeps_the_old_value_when_fetching_fails() {
        let pool = Pool::new("test", 2, Window::default());
        let mut fetch = Fetch::default();
        fetch.start(pool.run(|| Ok(1)));
        assert!(fetch.is_loading());
        wait(&mut fetch);
        assert_eq!((fetch.get(), fetch.is_loading()), (Some(&1), false));
        fetch.start(pool.run(|| Err(Error::new("no"))));
        wait(&mut fetch);
        assert_eq!(fetch.get(), Some(&1));
        assert_eq!(fetch.error().unwrap().0, "no");
    }
}
