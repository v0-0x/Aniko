//! Asks the desktop, which has a service for it.

use zbus::Result;
use zbus::blocking::Connection;

const SERVICE: &str = "org.freedesktop.ScreenSaver";
const PATH: &str = "/org/freedesktop/ScreenSaver";

/// The screen stays on as long as this lives.
pub struct Kept {
    connection: Connection,
    /// What the desktop gave to say that the screen may go off again.
    cookie: u32,
}

impl Kept {
    pub fn start() -> Result<Self> {
        let connection = Connection::session()?;
        let reason = ("Sabiko", "Playing a video");
        let answer =
            connection.call_method(Some(SERVICE), PATH, Some(SERVICE), "Inhibit", &reason)?;
        let cookie = answer.body().deserialize()?;
        Ok(Self { connection, cookie })
    }
}

impl Drop for Kept {
    fn drop(&mut self) {
        let told = self.connection.call_method(
            Some(SERVICE),
            PATH,
            Some(SERVICE),
            "UnInhibit",
            &self.cookie,
        );
        if let Err(e) = told {
            crate::log!("screen: {e}");
        }
    }
}
