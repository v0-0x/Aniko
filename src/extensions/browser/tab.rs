//! One page in the browser, apart from all others: what one keeps, the
//! others don't see.

use std::sync::Arc;
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Value, json};

use super::connection::TIMEOUT;
use super::guard::Guard;
use super::{Browser, LINGER};
use crate::util::{Error, Result};

/// How often it's looked whether something is there yet.
const PAUSE: Duration = Duration::from_millis(100);

pub struct Tab {
    browser: Arc<Browser>,
    context: String,
    /// The page itself.
    target: String,
    session: String,
    /// What leads it to the internet, if it has its own.
    _guard: Option<Guard>,
}

impl Drop for Tab {
    fn drop(&mut self) {
        let connection = &self.browser.connection;
        connection.stop_listening(&self.session);
        let context = json!({ "browserContextId": self.context });
        connection.tell(None, "Target.disposeBrowserContext", context);
        let browser = Arc::clone(&self.browser);
        std::thread::spawn(move || {
            std::thread::sleep(LINGER);
            drop(browser);
        });
    }
}

/// A text of an answer.
fn text(answer: &Value, name: &str) -> String {
    answer[name].as_str().unwrap_or("").to_owned()
}

impl Tab {
    /// `guard` leads it to the internet instead of the browser's.
    pub fn open(is_seen: bool, guard: Option<Guard>) -> Result<Self> {
        let browser = Browser::get(is_seen)?;
        let call = |method, params| browser.connection.call(None, method, params, TIMEOUT);
        let way = guard.as_ref().map_or_else(
            || json!({}),
            |guard| {
                json!({
                    "proxyServer": format!("http://127.0.0.1:{}", guard.port),
                    "proxyBypassList": super::NO_BYPASS,
                })
            },
        );
        let context = call("Target.createBrowserContext", way)?;
        let context = text(&context, "browserContextId");
        let mut tab = Self {
            browser: Arc::clone(&browser),
            context: context.clone(),
            target: String::new(),
            session: String::new(),
            _guard: guard,
        };
        let nothing = json!({ "behavior": "deny", "browserContextId": context });
        call("Browser.setDownloadBehavior", nothing)?;
        let blank = json!({
            "url": "about:blank",
            "browserContextId": context,
            "width": 1280,
            "height": 800,
            // There's none yet, in what was made for it.
            "newWindow": true,
        });
        tab.target = text(&call("Target.createTarget", blank)?, "targetId");
        let attach = json!({ "targetId": tab.target, "flatten": true });
        tab.session = text(&call("Target.attachToTarget", attach)?, "sessionId");
        tab.call("Page.enable", json!({}))?;
        tab.listen(|_, _| {});
        tab.name(&browser.user_agent)?;
        if !is_seen {
            tab.resize([1280, 800], 1.0)?;
        }
        Ok(tab)
    }

    /// Has it say to sites that it's another browser.
    pub fn name(&self, user_agent: &str) -> Result<()> {
        let agent = json!({ "userAgent": user_agent });
        self.call("Emulation.setUserAgentOverride", agent).map(drop)
    }

    /// `scale` is how many pixels a point has.
    pub fn resize(&self, [width, height]: [u32; 2], scale: f32) -> Result<()> {
        let size = json!({
            "width": width,
            "height": height,
            "deviceScaleFactor": scale,
            "mobile": false,
        });
        let resize = "Emulation.setDeviceMetricsOverride";
        self.call(resize, size).map(drop)
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        self.call_for(method, params, TIMEOUT)
    }

    fn call_for(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let connection = &self.browser.connection;
        connection.call(Some(&self.session), method, params, timeout)
    }

    pub fn tell(&self, method: &str, params: Value) {
        let connection = &self.browser.connection;
        connection.tell(Some(&self.session), method, params);
    }

    /// Has its events told to `listener`; see [`super::Connection::listen`].
    /// The last one given is the only one.
    pub fn listen(&self, listener: impl Fn(&str, &Value) + Send + Sync + 'static) {
        let browser = Arc::downgrade(&self.browser);
        let session = self.session.clone();
        let listener = move |event: &str, about: &Value| {
            // Nobody sees it, and the page would wait for an answer.
            if event == "Page.javascriptDialogOpening"
                && let Some(browser) = browser.upgrade()
            {
                let no = json!({ "accept": false });
                let answer = "Page.handleJavaScriptDialog";
                browser.connection.tell(Some(&session), answer, no);
            }
            listener(event, about);
        };
        self.browser.connection.listen(&self.session, listener);
    }

    /// Closes the window that the page just opened.
    pub fn close_other(&self) -> Result<()> {
        let connection = &self.browser.connection;
        let call = |method, params| connection.call(None, method, params, TIMEOUT);
        for _ in 0..10 {
            let targets = call("Target.getTargets", json!({}))?;
            let targets = targets["targetInfos"].as_array().into_iter().flatten();
            let is_other = |target: &&Value| {
                target["browserContextId"] == *self.context && target["targetId"] != *self.target
            };
            if let Some(other) = targets.into_iter().find(is_other) {
                let other = json!({ "targetId": other["targetId"] });
                return call("Target.closeTarget", other).map(drop);
            }
            std::thread::sleep(PAUSE);
        }
        Ok(())
    }

    /// Opens a page, and waits until it's there.
    pub fn navigate(&self, url: &str, timeout: Duration) -> Result<()> {
        let until = Instant::now() + timeout;
        let answer = self.call_for("Page.navigate", json!({ "url": url }), timeout)?;
        if let Some(e) = answer["errorText"].as_str().filter(|e| !e.is_empty()) {
            return Err(Error(format!("{url}: {e}")));
        }
        self.wait_for("document.readyState === 'complete'", until)
    }

    /// Waits until something is so.
    pub fn wait_for(&self, condition: &str, until: Instant) -> Result<()> {
        loop {
            // Between two pages there's nothing to ask.
            if self.evaluate(condition).is_ok_and(|is| is == true) {
                return Ok(());
            }
            if Instant::now() > until {
                return Err(Error::new("The page took too long."));
            }
            std::thread::sleep(PAUSE);
        }
    }

    /// Runs a script in the page, and gives what comes of it.
    pub fn evaluate(&self, script: &str) -> Result<Value> {
        self.evaluate_for(script, TIMEOUT)
    }

    pub fn evaluate_for(&self, script: &str, timeout: Duration) -> Result<Value> {
        let script = json!({
            "expression": script,
            "returnByValue": true,
            "awaitPromise": true,
            "userGesture": true,
        });
        let mut answer = self.call_for("Runtime.evaluate", script, timeout)?;
        let failure = &answer["exceptionDetails"];
        if !failure.is_null() {
            let said = &failure["exception"]["description"];
            let said = said.as_str().or(failure["text"].as_str());
            return Err(Error(said.unwrap_or("the script failed").to_owned()));
        }
        Ok(answer["result"]["value"].take())
    }

    /// A picture of a part of the page, or of all of it.
    pub fn picture(&self, part: Option<Value>) -> Result<Vec<u8>> {
        let mut ask = json!({ "format": "png", "captureBeyondViewport": true });
        ask["clip"] = match part {
            Some(part) => part,
            None => {
                let size = self.call("Page.getLayoutMetrics", json!({}))?;
                let size = &size["cssContentSize"];
                let (width, height) = (&size["width"], &size["height"]);
                json!({ "x": 0, "y": 0, "width": width, "height": height, "scale": 1 })
            }
        };
        let picture = self.call("Page.captureScreenshot", ask)?;
        let picture = STANDARD.decode(picture["data"].as_str().unwrap_or(""));
        picture.map_err(|_| Error::new("The browser made no picture."))
    }
}
