//! Asks the desktop, which has a service for it, or else the system: Sway and
//! others without such a service have swayidle, which listens to that.

use zbus::Result;
use zbus::blocking::Connection;
use zbus::zvariant::OwnedFd;

const SERVICE: &str = "org.freedesktop.ScreenSaver";
const PATH: &str = "/org/freedesktop/ScreenSaver";

const WHO: &str = "Sabiko";
const WHY: &str = "Playing a video";

/// The screen stays on as long as this lives.
pub enum Kept {
    ByDesktop {
        connection: Connection,
        /// What the desktop gave to say that the screen may go off again.
        cookie: u32,
    },
    /// Until it's closed.
    BySystem(#[expect(dead_code, reason = "closing it ends the request")] OwnedFd),
}

impl Kept {
    pub fn start() -> Result<Self> {
        Self::ask_desktop().or_else(|e| {
            crate::log!("screen: {e}");
            Self::ask_system()
        })
    }

    fn ask_desktop() -> Result<Self> {
        let connection = Connection::session()?;
        let reason = (WHO, WHY);
        let answer =
            connection.call_method(Some(SERVICE), PATH, Some(SERVICE), "Inhibit", &reason)?;
        let cookie = answer.body().deserialize()?;
        Ok(Self::ByDesktop { connection, cookie })
    }

    fn ask_system() -> Result<Self> {
        let answer = Connection::system()?.call_method(
            Some("org.freedesktop.login1"),
            "/org/freedesktop/login1",
            Some("org.freedesktop.login1.Manager"),
            "Inhibit",
            &("idle", WHO, WHY, "block"),
        )?;
        Ok(Self::BySystem(answer.body().deserialize()?))
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let Self::ByDesktop { connection, cookie } = self else {
            return;
        };
        let told =
            connection.call_method(Some(SERVICE), PATH, Some(SERVICE), "UnInhibit", &*cookie);
        if let Err(e) = told {
            crate::log!("screen: {e}");
        }
    }
}
