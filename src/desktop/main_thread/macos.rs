//! Sabiko as an app of macOS: its menus, and what the Dock asks of it.

use std::sync::{Mutex, PoisonError};

use eframe::UserEvent;
use egui::{Event, Key, Modifiers, ViewportCommand};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, Sel};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSApplication, NSApplicationWillFinishLaunchingNotification, NSEventModifierFlags, NSEventType,
    NSMenu, NSMenuItem,
};
use objc2_foundation::{
    NSAppleEventDescriptor, NSAppleEventManager, NSNotification, NSNotificationCenter, NSString,
};
use winit::application::ApplicationHandler;
use winit::event::WindowEvent;
use winit::event_loop::{ActiveEventLoop, EventLoop, EventLoopBuilder};
use winit::platform::macos::EventLoopBuilderExtMacOS;
use winit::platform::run_on_demand::EventLoopExtRunOnDemand;
use winit::window::WindowId;

use crate::backend::Backend;
use crate::desktop::{Request, Wanted, Window};

/// What macOS calls its own requests: `aevt`, and in it `rapp` for a click on
/// the Dock's icon or opening Sabiko again, `odoc` for files to open with it,
/// which are under `----`, and `quit`.
const CORE_EVENTS: u32 = u32::from_be_bytes(*b"aevt");
const OPEN_AGAIN: u32 = u32::from_be_bytes(*b"rapp");
const OPEN_FILES: u32 = u32::from_be_bytes(*b"odoc");
const FILES: u32 = u32::from_be_bytes(*b"----");
const QUIT: u32 = u32::from_be_bytes(*b"quit");

/// An item of the menus that does what a key does in the window.
struct Shortcut {
    title: &'static str,
    /// What's pressed with Command, as macOS writes it.
    key: &'static str,
    shift: bool,
    does: Does,
}

#[derive(Clone, Copy)]
enum Does {
    Press(Key),
    Command(fn() -> ViewportCommand),
}

const fn shortcut(title: &'static str, key: &'static str, does: Does) -> Shortcut {
    Shortcut {
        title,
        key,
        shift: false,
        does,
    }
}

const SHORTCUTS: [Shortcut; 10] = [
    shortcut("Settings…", ",", Does::Press(Key::Comma)),
    shortcut("Undo", "z", Does::Press(Key::Z)),
    Shortcut {
        shift: true,
        ..shortcut("Redo", "z", Does::Press(Key::Z))
    },
    shortcut("Cut", "x", Does::Command(|| ViewportCommand::RequestCut)),
    shortcut("Copy", "c", Does::Command(|| ViewportCommand::RequestCopy)),
    shortcut(
        "Paste",
        "v",
        Does::Command(|| ViewportCommand::RequestPaste),
    ),
    shortcut("Select All", "a", Does::Press(Key::A)),
    shortcut("Actual Size", "0", Does::Press(Key::Num0)),
    shortcut("Zoom In", "+", Does::Press(Key::Plus)),
    shortcut("Zoom Out", "-", Does::Press(Key::Minus)),
];

/// The keys picked in the menus since the last frame.
static PICKED: Mutex<Vec<Event>> = Mutex::new(Vec::new());

pub fn picked_keys() -> Vec<Event> {
    std::mem::take(&mut *PICKED.lock().unwrap_or_else(PoisonError::into_inner))
}

struct Links {
    ask: Box<dyn Fn(Request)>,
    window: Window,
}

define_class!(
    /// Who the menus and the system tell.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Links]
    struct Listener;

    impl Listener {
        #[unsafe(method(pick:))]
        fn pick(&self, item: &NSMenuItem) {
            let shortcut = usize::try_from(item.tag()).ok().and_then(|i| SHORTCUTS.get(i));
            if let Some(shortcut) = shortcut {
                self.do_shortcut(shortcut);
            }
        }

        #[unsafe(method(quit:))]
        fn quit(&self, _: &AnyObject) {
            (self.ivars().ask)(Request::Quit);
        }

        #[unsafe(method(openAgain:reply:))]
        fn open_again(&self, _: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            (self.ivars().ask)(Request::Open(None));
        }

        #[unsafe(method(openFiles:reply:))]
        fn open_files(&self, event: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            // One video plays at a time.
            let file = event.paramDescriptorForKeyword(FILES).and_then(|files| {
                let first = files.descriptorAtIndex(1).unwrap_or(files);
                Some(first.fileURLValue()?.path()?.to_string())
            });
            (self.ivars().ask)(Request::Open(file.map(|file| Wanted::File(file.into()))));
        }

        #[unsafe(method(starting:))]
        fn starting(&self, _: &NSNotification) {
            listen(self);
        }

        #[unsafe(method(quitAsked:reply:))]
        fn quit_asked(&self, _: &NSAppleEventDescriptor, _: &NSAppleEventDescriptor) {
            (self.ivars().ask)(Request::Quit);
        }
    }
);

impl Listener {
    fn new(backend: &Backend, main: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(main).set_ivars(Links {
            ask: Box::new(backend.asker()),
            window: backend.window().clone(),
        });
        // SAFETY: `NSObject`'s `init` has no requirements.
        unsafe { msg_send![super(this), init] }
    }

    fn do_shortcut(&self, shortcut: &Shortcut) {
        let app = NSApplication::sharedApplication(self.mtm());
        let Some(window) = app.keyWindow() else {
            return (self.ivars().ask)(Request::Open(None));
        };
        // The keys themselves were pressed: the window knows them.
        if let Some(event) = app.currentEvent()
            && event.r#type() == NSEventType::KeyDown
        {
            return window.sendEvent(&event);
        }
        match shortcut.does {
            Does::Command(command) => self.ivars().window.command(command()),
            Does::Press(key) => {
                let mut modifiers = Modifiers::MAC_CMD | Modifiers::COMMAND;
                modifiers.shift = shortcut.shift;
                let press = Event::Key {
                    key,
                    physical_key: None,
                    pressed: true,
                    repeat: false,
                    modifiers,
                };
                PICKED
                    .lock()
                    .unwrap_or_else(PoisonError::into_inner)
                    .push(press);
                self.ivars().window.redraw();
            }
        }
    }
}

/// Before the event loop is made.
pub fn prepare(builder: &mut EventLoopBuilder<UserEvent>) {
    // Started at login, nothing comes to the front.
    builder
        .with_default_menu(false)
        .with_activate_ignoring_other_apps(false);
}

/// Before a window opens: also when a notification or the menu bar asked for
/// it while another app is in front.
pub fn come_to_front() {
    if let Some(main) = MainThreadMarker::new() {
        #[expect(deprecated, reason = "its successor needs macOS 14")]
        NSApplication::sharedApplication(main).activateIgnoringOtherApps(true);
    }
}

/// The menus and the Dock work as long as this lives.
pub struct App {
    _listener: Option<Retained<Listener>>,
}

impl App {
    pub fn start(events: &mut EventLoop<UserEvent>, backend: &Backend) -> eframe::Result<Self> {
        let listener = MainThreadMarker::new().map(|main| Listener::new(backend, main));
        if let Some(listener) = &listener {
            // What Sabiko was started for is asked while it starts, right
            // after macOS put its own answers in place.
            // SAFETY: the method is there, and takes the notification.
            unsafe {
                NSNotificationCenter::defaultCenter().addObserver_selector_name_object(
                    listener,
                    sel!(starting:),
                    Some(NSApplicationWillFinishLaunchingNotification),
                    None,
                );
            }
        }
        events.run_app_on_demand(&mut Started)?;
        if let Some(listener) = &listener {
            // It had started before, if there was a window already.
            listen(listener);
            let main = listener.mtm();
            let app = NSApplication::sharedApplication(main);
            Menus { main, listener }.show(&app);
        }
        Ok(Self {
            _listener: listener,
        })
    }
}

/// Ends as soon as macOS has started the app.
struct Started;

impl ApplicationHandler<UserEvent> for Started {
    fn resumed(&mut self, events: &ActiveEventLoop) {
        events.exit();
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, _: WindowEvent) {}
}

fn listen(listener: &Listener) {
    let manager = NSAppleEventManager::sharedAppleEventManager();
    for (event, action) in [
        (OPEN_AGAIN, sel!(openAgain:reply:)),
        (OPEN_FILES, sel!(openFiles:reply:)),
        (QUIT, sel!(quitAsked:reply:)),
    ] {
        // SAFETY: the methods are there, and take the event and its answer.
        unsafe {
            manager.setEventHandler_andSelector_forEventClass_andEventID(
                listener,
                action,
                CORE_EVENTS,
                event,
            );
        }
    }
}

struct Menus<'l> {
    main: MainThreadMarker,
    listener: &'l Listener,
}

impl Menus<'_> {
    fn show(&self, app: &NSApplication) {
        let services = self.menu("Services", &[]);
        let service_item = self.item("Services", None, "");
        service_item.setSubmenu(Some(&services));
        let option_h = self.item("Hide Others", Some(sel!(hideOtherApplications:)), "h");
        option_h.setKeyEquivalentModifierMask(
            NSEventModifierFlags::Command | NSEventModifierFlags::Option,
        );
        let quit = self.item("Quit Sabiko", Some(sel!(quit:)), "q");
        self.tell(&quit);
        let full = self.item("Enter Full Screen", Some(sel!(toggleFullScreen:)), "f");
        full.setKeyEquivalentModifierMask(
            NSEventModifierFlags::Command | NSEventModifierFlags::Control,
        );
        let about = sel!(orderFrontStandardAboutPanel:);
        let line = || NSMenuItem::separatorItem(self.main);
        let window = self.menu(
            "Window",
            &[
                self.item("Minimize", Some(sel!(performMiniaturize:)), "m"),
                self.item("Zoom", Some(sel!(performZoom:)), ""),
                line(),
                self.item("Bring All to Front", Some(sel!(arrangeInFront:)), ""),
            ],
        );
        let menus = [
            self.menu(
                "Sabiko",
                &[
                    self.item("About Sabiko", Some(about), ""),
                    line(),
                    self.shortcut("Settings…"),
                    line(),
                    service_item,
                    line(),
                    self.item("Hide Sabiko", Some(sel!(hide:)), "h"),
                    option_h,
                    self.item("Show All", Some(sel!(unhideAllApplications:)), ""),
                    line(),
                    quit,
                ],
            ),
            self.menu(
                "File",
                &[self.item("Close Window", Some(sel!(performClose:)), "w")],
            ),
            self.menu(
                "Edit",
                &[
                    self.shortcut("Undo"),
                    self.shortcut("Redo"),
                    line(),
                    self.shortcut("Cut"),
                    self.shortcut("Copy"),
                    self.shortcut("Paste"),
                    self.shortcut("Select All"),
                ],
            ),
            self.menu(
                "View",
                &[
                    self.shortcut("Actual Size"),
                    self.shortcut("Zoom In"),
                    self.shortcut("Zoom Out"),
                    line(),
                    full,
                ],
            ),
            window.clone(),
        ];
        let items = menus.map(|menu| {
            let item = NSMenuItem::new(self.main);
            item.setSubmenu(Some(&menu));
            item
        });
        app.setMainMenu(Some(&self.menu("", &items)));
        app.setServicesMenu(Some(&services));
        app.setWindowsMenu(Some(&window));
    }

    fn menu(&self, title: &str, items: &[Retained<NSMenuItem>]) -> Retained<NSMenu> {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(self.main), &NSString::from_str(title));
        for item in items {
            menu.addItem(item);
        }
        menu
    }

    /// `key` is pressed with Command. Whoever knows `action` does it.
    fn item(&self, title: &str, action: Option<Sel>, key: &str) -> Retained<NSMenuItem> {
        let (title, key) = (NSString::from_str(title), NSString::from_str(key));
        // SAFETY: the actions are ones `NSApplication`, `NSWindow` or
        // `Listener` has, and take who sent them.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(self.main),
                &title,
                action,
                &key,
            )
        }
    }

    fn shortcut(&self, title: &str) -> Retained<NSMenuItem> {
        let found = SHORTCUTS.iter().zip(0..).find(|(s, _)| s.title == title);
        let (key, shift, number) = found.map_or(("", false, -1), |(s, i)| (s.key, s.shift, i));
        let item = self.item(title, Some(sel!(pick:)), key);
        if shift {
            item.setKeyEquivalentModifierMask(
                NSEventModifierFlags::Command | NSEventModifierFlags::Shift,
            );
        }
        item.setTag(number);
        self.tell(&item);
        item
    }

    fn tell(&self, item: &NSMenuItem) {
        // SAFETY: the listener has the item's action. It isn't kept alive by
        // the item, but by `App`.
        unsafe { item.setTarget(Some(self.listener)) };
    }
}
