//! Through macOS' notification center, which asks the user the first time.
//! It only knows apps: a Sabiko that's no `.app` has none.

use std::collections::VecDeque;
use std::io;
use std::process;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, Once, PoisonError};

use block2::{DynBlock, RcBlock};
use objc2::rc::Retained;
use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{AnyThread, define_class, msg_send};
use objc2_foundation::{NSBundle, NSError, NSString};
use objc2_user_notifications::{
    UNAuthorizationOptions, UNMutableNotificationContent, UNNotification,
    UNNotificationDefaultActionIdentifier, UNNotificationPresentationOptions,
    UNNotificationRequest, UNNotificationResponse, UNUserNotificationCenter,
    UNUserNotificationCenterDelegate,
};

type OnClick = Box<dyn FnOnce() + Send>;

/// No more than this many can still be clicked.
const KEEP: usize = 100;

/// What a click on each does, by its name, the newest last.
static CLICKS: Mutex<VecDeque<(String, OnClick)>> = Mutex::new(VecDeque::new());
static NUMBER: AtomicU64 = AtomicU64::new(1);

fn clicks() -> MutexGuard<'static, VecDeque<(String, OnClick)>> {
    CLICKS.lock().unwrap_or_else(PoisonError::into_inner)
}

define_class!(
    #[unsafe(super(NSObject))]
    struct Listener;

    unsafe impl NSObjectProtocol for Listener {}

    unsafe impl UNUserNotificationCenterDelegate for Listener {
        /// Also while Sabiko is in front.
        #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
        fn will_present(
            &self,
            _: &UNUserNotificationCenter,
            _: &UNNotification,
            answer: &DynBlock<dyn Fn(UNNotificationPresentationOptions)>,
        ) {
            answer
                .call((UNNotificationPresentationOptions::Banner
                    | UNNotificationPresentationOptions::List,));
        }

        #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
        fn was_clicked(
            &self,
            _: &UNUserNotificationCenter,
            response: &UNNotificationResponse,
            done: &DynBlock<dyn Fn()>,
        ) {
            // SAFETY: it's a constant of the system's.
            let click = unsafe { UNNotificationDefaultActionIdentifier };
            if response.actionIdentifier().isEqualToString(click) {
                let name = response.notification().request().identifier();
                if let Some(on_click) = take_click(&name.to_string()) {
                    on_click();
                }
            }
            done.call(());
        }
    }
);

/// Those of an earlier Sabiko have none any more.
fn take_click(name: &str) -> Option<OnClick> {
    let mut clicks = clicks();
    let index = clicks.iter().position(|(known, _)| known == name)?;
    clicks.remove(index).map(|(_, on_click)| on_click)
}

/// Hears of clicks, for as long as Sabiko runs.
fn listen(center: &UNUserNotificationCenter) {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: `NSObject`'s `init` has no requirements.
        let listener: Retained<Listener> = unsafe { msg_send![Listener::alloc(), init] };
        center.setDelegate(Some(ProtocolObject::from_ref(&*listener)));
        // The center doesn't keep it.
        let _ = Retained::into_raw(listener);
    });
}

pub fn show(title: &str, text: &str, on_click: impl FnOnce() + Send + 'static) -> io::Result<()> {
    if NSBundle::mainBundle().bundleIdentifier().is_none() {
        return Err(io::Error::other("only Sabiko.app has them"));
    }
    let number = NUMBER.fetch_add(1, Ordering::Relaxed);
    let name = format!("{}.{number}", process::id());
    {
        let mut clicks = clicks();
        clicks.push_back((name.clone(), Box::new(on_click)));
        if clicks.len() > KEEP {
            clicks.pop_front();
        }
    }
    let center = UNUserNotificationCenter::currentNotificationCenter();
    listen(&center);
    let content = UNMutableNotificationContent::new();
    content.setTitle(&NSString::from_str(title));
    content.setBody(&NSString::from_str(text));
    let request = UNNotificationRequest::requestWithIdentifier_content_trigger(
        &NSString::from_str(&name),
        &content,
        None,
    );
    // It only asks the user once, and says what they said after that.
    let show = RcBlock::new(move |may: Bool, error: *mut NSError| {
        if may.as_bool() {
            let center = UNUserNotificationCenter::currentNotificationCenter();
            center.addNotificationRequest_withCompletionHandler(&request, None);
        // SAFETY: if there is one, it lives until this returns.
        } else if let Some(error) = unsafe { error.as_ref() } {
            crate::log!("notifications: {}", error.localizedDescription());
        }
    });
    center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert, &show);
    Ok(())
}
