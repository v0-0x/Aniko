//! Nothing has to run on the main thread while there's no window.

use std::sync::{Arc, mpsc};

use eframe::{AppCreator, NativeOptions};

use crate::backend::Backend;
use crate::desktop::Request;

pub struct MainThread {
    backend: Arc<Backend>,
    /// Something comes for each request.
    requests: mpsc::Receiver<()>,
}

impl MainThread {
    pub fn new(backend: &Arc<Backend>) -> eframe::Result<Self> {
        let (tell, requests) = mpsc::channel();
        backend.requests().on_new(move || {
            // Only fails once nobody waits any more.
            let _ = tell.send(());
        });
        Ok(Self {
            backend: Arc::clone(backend),
            requests,
        })
    }

    /// Shows the window until it's closed.
    pub fn show(&mut self, options: NativeOptions, start: AppCreator<'_>) -> eframe::Result {
        eframe::run_native("Sabiko", options, start)
    }

    /// The next thing that's asked, whenever that is.
    pub fn wait(&mut self) -> eframe::Result<Request> {
        loop {
            if let Some(request) = self.backend.requests().take() {
                return Ok(request);
            }
            if self.requests.recv().is_err() {
                return Ok(Request::Quit);
            }
        }
    }
}
