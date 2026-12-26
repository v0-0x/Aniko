//! Windows and macOS talk to the main thread also while there's no window: the
//! tray and the Dock would hang if nobody listened. The same event loop runs
//! with a window and without one, as there can only be one.

use std::time::Instant;

use eframe::{AppCreator, NativeOptions, UserEvent};
use egui::ViewportId;
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::window::WindowId;

use crate::backend::Backend;
use crate::desktop::Request;
use crate::util::Error;

pub struct MainThread {
    events: EventLoop<UserEvent>,
    #[cfg(target_os = "macos")]
    app: Option<super::macos::App>,
}

impl MainThread {
    pub fn new() -> eframe::Result<Self> {
        let mut builder = EventLoop::with_user_event();
        #[cfg(target_os = "macos")]
        super::macos::prepare(&mut builder);
        Ok(Self {
            events: builder.build()?,
            #[cfg(target_os = "macos")]
            app: None,
        })
    }

    /// Hears of what's asked from now on.
    pub fn listen(&mut self, backend: &Backend) -> eframe::Result {
        let proxy = self.events.create_proxy();
        backend.requests().on_new(move || {
            let wake = UserEvent::RequestRepaint {
                viewport_id: ViewportId::ROOT,
                when: Instant::now(),
                cumulative_pass_nr: 0,
            };
            // Only fails once the loop is gone.
            let _ = proxy.send_event(wake);
        });
        #[cfg(target_os = "macos")]
        {
            self.app = Some(super::macos::App::start(&mut self.events, backend)?);
        }
        Ok(())
    }

    /// Shows the window until it's closed.
    pub fn show(&mut self, options: NativeOptions, start: AppCreator<'_>) -> eframe::Result {
        #[cfg(target_os = "macos")]
        super::macos::come_to_front();
        let mut result = Err(eframe::Error::AppCreation(Box::new(Error::new(
            "The window couldn't be opened: OpenGL doesn't work here.",
        ))));
        let start: AppCreator<'_> = Box::new(|cc| match start(cc) {
            Ok(app) => {
                result = Ok(());
                Ok(app)
            }
            Err(e) => {
                result = Err(eframe::Error::AppCreation(e.to_string().into()));
                Err(e)
            }
        });
        let mut app = eframe::create_native("Sabiko", options, start, &self.events);
        self.events.run_app_on_demand(&mut app)?;
        drop(app);
        result
    }

    /// The next thing that's asked, whenever that is.
    pub fn wait(&mut self, backend: &Backend) -> eframe::Result<Request> {
        let mut waiting = Waiting {
            backend,
            request: None,
        };
        self.events.run_app_on_demand(&mut waiting)?;
        // Without one, the system ends Sabiko.
        Ok(waiting.request.unwrap_or(Request::Quit))
    }
}

/// Runs until something is asked.
struct Waiting<'b> {
    backend: &'b Backend,
    request: Option<Request>,
}

impl Waiting<'_> {
    fn look(&mut self, events: &ActiveEventLoop) {
        events.set_control_flow(ControlFlow::Wait);
        if self.request.is_none() {
            self.request = self.backend.requests().take();
        }
        if self.request.is_some() {
            events.exit();
        }
    }
}

impl ApplicationHandler<UserEvent> for Waiting<'_> {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        self.look(events);
    }

    fn user_event(&mut self, events: &ActiveEventLoop, _: UserEvent) {
        self.look(events);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}
