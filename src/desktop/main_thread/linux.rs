//! Nothing has to run on the main thread while there's no window.

use std::sync::mpsc::{self, Receiver, Sender};

use eframe::{AppCreator, NativeOptions};

use crate::backend::Backend;
use crate::desktop::Request;

pub struct MainThread {
    /// Something comes for each request.
    requests: Receiver<()>,
    tell: Sender<()>,
}

impl MainThread {
    pub fn new() -> eframe::Result<Self> {
        let (tell, requests) = mpsc::channel();
        Ok(Self { requests, tell })
    }

    /// Hears of what's asked from now on.
    pub fn listen(&mut self, backend: &Backend) -> eframe::Result {
        let tell = self.tell.clone();
        backend.requests().on_new(move || {
            // Only fails once nobody waits any more.
            let _ = tell.send(());
        });
        Ok(())
    }

    /// Shows the window until it's closed.
    pub fn show(&mut self, options: NativeOptions, start: AppCreator<'_>) -> eframe::Result {
        eframe::run_native("Sabiko", options, start)
    }

    /// The next thing that's asked, whenever that is.
    pub fn wait(&mut self, backend: &Backend) -> eframe::Result<Request> {
        loop {
            if let Some(request) = backend.requests().take() {
                return Ok(request);
            }
            if self.requests.recv().is_err() {
                return Ok(Request::Quit);
            }
        }
    }
}
