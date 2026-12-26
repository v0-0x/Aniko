//! The lock screen as Linux's desktops tell of it, over D-Bus.

use zbus::blocking::{Connection, MessageIterator};
use zbus::message::Type;
use zbus::{MatchRule, message::Message};

/// Tells whenever it's locked or unlocked, for as long as that's wanted. Every
/// desktop's screen saver says it the same way, under another name.
pub fn listen(tell: impl Fn(bool) -> bool) -> zbus::Result<()> {
    let connection = Connection::session()?;
    let rule = MatchRule::builder()
        .msg_type(Type::Signal)
        .member("ActiveChanged")?
        .build();
    for message in MessageIterator::for_match_rule(rule, &connection, None)? {
        let Some(is_locked) = is_locked(&message?) else {
            continue;
        };
        if !tell(is_locked) {
            break;
        }
    }
    Ok(())
}

fn is_locked(message: &Message) -> Option<bool> {
    let header = message.header();
    let from = header.interface()?;
    let is_screen_saver = from.ends_with(".ScreenSaver");
    is_screen_saver.then(|| message.body().deserialize().ok())?
}
