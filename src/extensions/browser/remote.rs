//! What extensions can have a browser do: Seanime's `ChromeDP`.

use std::sync::Arc;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use serde::Deserialize;
use serde_json::{Value, json};
use url::Url;

use super::tab::Tab;
use crate::extensions::lock;
use crate::extensions::reach::Reach;
use crate::util::{Error, Result};

/// The most pages one extension may have open at once.
const MOST: usize = 5;
/// The most it may do at once.
const MOST_ORDERS: usize = 20;

/// One thing to do, in the page of that number.
#[derive(Debug, Deserialize)]
#[serde(tag = "do", rename_all = "camelCase", rename_all_fields = "camelCase")]
pub enum Order {
    Open {
        #[serde(default)]
        user_agent: String,
        /// Seconds.
        #[serde(default)]
        timeout: u64,
        #[serde(default)]
        is_seen: bool,
    },
    Navigate {
        tab: u32,
        url: String,
    },
    /// Waits until an element is there, maybe also seen.
    Wait {
        tab: u32,
        selector: String,
        is_seen: bool,
    },
    Click {
        tab: u32,
        selector: String,
    },
    Type {
        tab: u32,
        selector: String,
        text: String,
    },
    Evaluate {
        tab: u32,
        script: String,
    },
    /// Something of an element, by a script that has it as `e`.
    Read {
        tab: u32,
        selector: String,
        what: String,
    },
    /// Of an element, or else the whole page.
    Picture {
        tab: u32,
        selector: Option<String>,
    },
    Call {
        tab: u32,
        method: String,
        params: Value,
    },
    /// Tells of the page's events from now on.
    Listen {
        tab: u32,
    },
    Close {
        tab: u32,
    },
}

#[derive(Debug)]
pub enum Answer {
    Json(Value),
    Bytes(Vec<u8>),
}

struct Opened {
    number: u32,
    tab: Tab,
    timeout: Duration,
}

/// The pages one extension has open. They close with it.
#[derive(Default)]
pub struct Remote {
    opened: Mutex<Vec<Arc<Opened>>>,
    last: Mutex<u32>,
}

impl Remote {
    /// Does it, which may take long. `listener` is told a page's number, and
    /// of the events in it, once that was asked for.
    pub fn carry_out(
        self: &Arc<Self>,
        order: Order,
        listener: impl Fn(u32, &str, &Value) + Send + Sync + 'static,
    ) -> Result<Answer> {
        // Each has one of these.
        if Arc::strong_count(self) > MOST_ORDERS {
            return Err(Error::new("Too much is asked of the browser at once."));
        }
        let nothing = Ok(Answer::Json(Value::Null));
        match order {
            Order::Open {
                user_agent,
                timeout,
                is_seen,
            } => {
                if lock(&self.opened).len() >= MOST {
                    return Err(Error::new("Too many pages are open at once."));
                }
                let tab = Tab::open(is_seen, None)?;
                if !user_agent.is_empty() {
                    tab.name(&user_agent)?;
                }
                let number = {
                    let mut last = lock(&self.last);
                    *last += 1;
                    *last
                };
                let timeout = if timeout == 0 { 30 } else { timeout.min(120) };
                lock(&self.opened).push(Arc::new(Opened {
                    number,
                    tab,
                    timeout: Duration::from_secs(timeout),
                }));
                Ok(Answer::Json(number.into()))
            }
            Order::Navigate { tab, url } => {
                let opened = self.get(tab)?;
                Reach::default().check(&to_url(&url)?, true)?;
                opened.tab.navigate(&url, opened.timeout)?;
                nothing
            }
            Order::Wait {
                tab,
                selector,
                is_seen,
            } => {
                let opened = self.get(tab)?;
                let test = if is_seen { "seen(e)" } else { "true" };
                let condition = in_page(&selector, &format!("!!e && {test}"));
                opened
                    .tab
                    .wait_for(&condition, Instant::now() + opened.timeout)?;
                nothing
            }
            Order::Click { tab, selector } => {
                let opened = self.get(tab)?;
                let place = opened.place(&selector)?;
                let middle = |start: &str, size: &str| {
                    let number = |name| place[name].as_f64().unwrap_or(0.0);
                    number(start) + number(size) / 2.0
                };
                let (x, y) = (middle("left", "width"), middle("top", "height"));
                for (kind, buttons) in
                    [("mouseMoved", 0), ("mousePressed", 1), ("mouseReleased", 0)]
                {
                    let button = if kind == "mouseMoved" { "none" } else { "left" };
                    let event = json!({
                        "type": kind, "x": x, "y": y, "button": button, "buttons": buttons, "clickCount": 1,
                    });
                    opened.tab.call("Input.dispatchMouseEvent", event)?;
                }
                nothing
            }
            Order::Type {
                tab,
                selector,
                text,
            } => {
                let opened = self.get(tab)?;
                opened.place(&selector)?;
                opened.tab.evaluate(&in_page(&selector, "e.focus()"))?;
                opened.write(&text)?;
                nothing
            }
            Order::Evaluate { tab, script } => {
                let opened = self.get(tab)?;
                let value = opened.tab.evaluate_for(&script, opened.timeout)?;
                Ok(Answer::Json(value))
            }
            Order::Read {
                tab,
                selector,
                what,
            } => {
                let opened = self.get(tab)?;
                opened.wait_until_there(&selector)?;
                let value = opened.tab.evaluate(&in_page(&selector, &what))?;
                Ok(Answer::Json(value))
            }
            Order::Picture { tab, selector } => {
                let opened = self.get(tab)?;
                let part = match selector {
                    Some(selector) => Some(opened.part(&selector)?),
                    None => None,
                };
                opened.tab.picture(part).map(Answer::Bytes)
            }
            Order::Call {
                tab,
                method,
                params,
            } => {
                let opened = self.get(tab)?;
                check_call(&method, &params)?;
                opened.tab.call(&method, params).map(Answer::Json)
            }
            Order::Listen { tab } => {
                let opened = self.get(tab)?;
                opened
                    .tab
                    .listen(move |event, about| listener(tab, event, about));
                for domain in ["Runtime", "Log"] {
                    opened.tab.call(&format!("{domain}.enable"), json!({}))?;
                }
                nothing
            }
            Order::Close { tab } => {
                let mut opened = lock(&self.opened);
                let at = opened.iter().position(|opened| opened.number == tab);
                let closed = at.map(|at| opened.swap_remove(at));
                drop(opened);
                drop(closed);
                nothing
            }
        }
    }

    fn get(&self, number: u32) -> Result<Arc<Opened>> {
        let opened = lock(&self.opened);
        let found = opened.iter().find(|opened| opened.number == number);
        found
            .cloned()
            .ok_or_else(|| Error::new("The browser was closed."))
    }
}

impl Opened {
    fn wait_until_there(&self, selector: &str) -> Result<()> {
        let condition = in_page(selector, "!!e");
        self.tab.wait_for(&condition, Instant::now() + self.timeout)
    }

    /// Where an element is in the window, once it's there and brought into it.
    fn place(&self, selector: &str) -> Result<Value> {
        self.wait_until_there(selector)?;
        let place = "e.scrollIntoView({ block: 'center', behavior: 'instant' }), e.getBoundingClientRect().toJSON()";
        self.tab.evaluate(&in_page(selector, place))
    }

    /// The same in the page.
    fn part(&self, selector: &str) -> Result<Value> {
        self.wait_until_there(selector)?;
        let part = "(r => ({ x: r.x + scrollX, y: r.y + scrollY, width: r.width, height: r.height, scale: 1 }))\
                    (e.getBoundingClientRect())";
        self.tab.evaluate(&in_page(selector, part))
    }

    fn write(&self, text: &str) -> Result<()> {
        let mut lines = text.split(['\r', '\n']).peekable();
        while let Some(line) = lines.next() {
            if !line.is_empty() {
                self.tab.call("Input.insertText", json!({ "text": line }))?;
            }
            if lines.peek().is_some() {
                for kind in ["keyDown", "keyUp"] {
                    let enter = json!({
                        "type": kind, "key": "Enter", "code": "Enter", "text": "\r", "windowsVirtualKeyCode": 13,
                    });
                    self.tab.call("Input.dispatchKeyEvent", enter)?;
                }
            }
        }
        Ok(())
    }
}

/// A script about the first element that fits, `e`.
fn in_page(selector: &str, script: &str) -> String {
    let selector = Value::from(selector);
    format!(
        "(() => {{
            const seen = e => e.getClientRects().length > 0 && getComputedStyle(e).visibility !== 'hidden'
            const e = document.querySelector({selector})
            return ({script})
        }})()"
    )
}

fn to_url(url: &str) -> Result<Url> {
    url.parse()
        .map_err(|_| Error(format!("“{url}” isn't an address")))
}

/// What of DevTools extensions may use, by its domains: all that's about their
/// page. By name, for a browser gets new ones: some give a page files of this
/// computer, as dropping them on it does.
const ALLOWED: [(&str, &[&str]); 15] = [
    (
        "Accessibility",
        &[
            "disable",
            "enable",
            "getAXNodeAndAncestors",
            "getChildAXNodes",
            "getFullAXTree",
            "getPartialAXTree",
            "getRootAXNode",
            "queryAXTree",
        ],
    ),
    (
        "CSS",
        &[
            "addRule",
            "createStyleSheet",
            "disable",
            "enable",
            "forcePseudoState",
            "getBackgroundColors",
            "getComputedStyleForNode",
            "getInlineStylesForNode",
            "getMatchedStylesForNode",
            "getMediaQueries",
            "getPlatformFontsForNode",
            "getStyleSheetText",
            "setEffectivePropertyValueForNode",
            "setRuleSelector",
            "setStyleSheetText",
            "setStyleTexts",
        ],
    ),
    (
        "DOM",
        &[
            "collectClassNamesFromSubtree",
            "copyTo",
            "describeNode",
            "disable",
            "discardSearchResults",
            "enable",
            "focus",
            "getAttributes",
            "getBoxModel",
            "getContentQuads",
            "getDocument",
            "getFlattenedDocument",
            "getFrameOwner",
            "getNodeForLocation",
            "getNodesForSubtreeByStyle",
            "getOuterHTML",
            "getRelayoutBoundary",
            "getSearchResults",
            "moveTo",
            "performSearch",
            "pushNodeByPathToFrontend",
            "pushNodesByBackendIdsToFrontend",
            "querySelector",
            "querySelectorAll",
            "removeAttribute",
            "removeNode",
            "requestChildNodes",
            "requestNode",
            "resolveNode",
            "scrollIntoViewIfNeeded",
            "setAttributeValue",
            "setAttributesAsText",
            "setInspectedNode",
            "setNodeName",
            "setNodeValue",
            "setOuterHTML",
        ],
    ),
    (
        "DOMDebugger",
        &[
            "getEventListeners",
            "removeDOMBreakpoint",
            "removeEventListenerBreakpoint",
            "removeXHRBreakpoint",
            "setDOMBreakpoint",
            "setEventListenerBreakpoint",
            "setXHRBreakpoint",
        ],
    ),
    (
        "DOMSnapshot",
        &["captureSnapshot", "disable", "enable", "getSnapshot"],
    ),
    (
        "DOMStorage",
        &[
            "clear",
            "disable",
            "enable",
            "getDOMStorageItems",
            "removeDOMStorageItem",
            "setDOMStorageItem",
        ],
    ),
    (
        "Debugger",
        &[
            "continueToLocation",
            "disable",
            "enable",
            "evaluateOnCallFrame",
            "getPossibleBreakpoints",
            "getScriptSource",
            "pause",
            "removeBreakpoint",
            "restartFrame",
            "resume",
            "searchInContent",
            "setAsyncCallStackDepth",
            "setBlackboxPatterns",
            "setBlackboxedRanges",
            "setBreakpoint",
            "setBreakpointByUrl",
            "setBreakpointsActive",
            "setInstrumentationBreakpoint",
            "setPauseOnExceptions",
            "setScriptSource",
            "setSkipAllPauses",
            "setVariableValue",
            "stepInto",
            "stepOut",
            "stepOver",
        ],
    ),
    (
        "Emulation",
        &[
            "canEmulate",
            "clearDeviceMetricsOverride",
            "clearGeolocationOverride",
            "clearIdleOverride",
            "resetPageScaleFactor",
            "setAutoDarkModeOverride",
            "setAutomationOverride",
            "setCPUThrottlingRate",
            "setDefaultBackgroundColorOverride",
            "setDeviceMetricsOverride",
            "setDocumentCookieDisabled",
            "setEmitTouchEventsForMouse",
            "setEmulatedMedia",
            "setEmulatedVisionDeficiency",
            "setFocusEmulationEnabled",
            "setGeolocationOverride",
            "setHardwareConcurrencyOverride",
            "setIdleOverride",
            "setLocaleOverride",
            "setPageScaleFactor",
            "setScriptExecutionDisabled",
            "setScrollbarsHidden",
            "setTimezoneOverride",
            "setTouchEmulationEnabled",
            "setUserAgentOverride",
            "setVirtualTimePolicy",
        ],
    ),
    (
        "Fetch",
        &[
            "continueRequest",
            "continueResponse",
            "continueWithAuth",
            "disable",
            "enable",
            "failRequest",
            "fulfillRequest",
            "getResponseBody",
        ],
    ),
    (
        "Input",
        &[
            "cancelDragging",
            "dispatchKeyEvent",
            "dispatchMouseEvent",
            "dispatchTouchEvent",
            "emulateTouchFromMouseEvent",
            "imeSetComposition",
            "insertText",
            "setIgnoreInputEvents",
            "synthesizePinchGesture",
            "synthesizeScrollGesture",
            "synthesizeTapGesture",
        ],
    ),
    (
        "Log",
        &[
            "clear",
            "disable",
            "enable",
            "startViolationsReport",
            "stopViolationsReport",
        ],
    ),
    (
        "Network",
        &[
            "clearAcceptedEncodingsOverride",
            "clearBrowserCache",
            "clearBrowserCookies",
            "continueInterceptedRequest",
            "deleteCookies",
            "disable",
            "emulateNetworkConditions",
            "enable",
            "getAllCookies",
            "getCertificate",
            "getCookies",
            "getRequestPostData",
            "getResponseBody",
            "getResponseBodyForInterception",
            "replayXHR",
            "searchInResponseBody",
            "setAcceptedEncodings",
            "setBlockedURLs",
            "setBypassServiceWorker",
            "setCacheDisabled",
            "setCookie",
            "setCookies",
            "setExtraHTTPHeaders",
            "setRequestInterception",
            "setUserAgentOverride",
        ],
    ),
    (
        "Page",
        &[
            "addScriptToEvaluateOnLoad",
            "addScriptToEvaluateOnNewDocument",
            "bringToFront",
            "captureScreenshot",
            "captureSnapshot",
            "createIsolatedWorld",
            "disable",
            "enable",
            "getFrameTree",
            "getLayoutMetrics",
            "getNavigationHistory",
            "getResourceContent",
            "getResourceTree",
            "handleJavaScriptDialog",
            "navigate",
            "navigateToHistoryEntry",
            "printToPDF",
            "reload",
            "removeScriptToEvaluateOnLoad",
            "removeScriptToEvaluateOnNewDocument",
            "resetNavigationHistory",
            "screencastFrameAck",
            "searchInResource",
            "setAdBlockingEnabled",
            "setBypassCSP",
            "setDeviceMetricsOverride",
            "setDocumentContent",
            "setFontFamilies",
            "setFontSizes",
            "setLifecycleEventsEnabled",
            "setTouchEmulationEnabled",
            "setWebLifecycleState",
            "startScreencast",
            "stopLoading",
            "stopScreencast",
        ],
    ),
    (
        "Performance",
        &["disable", "enable", "getMetrics", "setTimeDomain"],
    ),
    (
        "Runtime",
        &[
            "addBinding",
            "awaitPromise",
            "callFunctionOn",
            "compileScript",
            "disable",
            "discardConsoleEntries",
            "enable",
            "evaluate",
            "getExceptionDetails",
            "getHeapUsage",
            "getIsolateId",
            "getProperties",
            "globalLexicalScopeNames",
            "queryObjects",
            "releaseObject",
            "releaseObjectGroup",
            "removeBinding",
            "runIfWaitingForDebugger",
            "runScript",
            "setAsyncCallStackDepth",
            "setCustomObjectFormatterEnabled",
            "terminateExecution",
        ],
    ),
];

/// Extensions may do anything with their page, but nothing with the browser
/// itself or files on this computer.
fn check_call(method: &str, params: &Value) -> Result<()> {
    let is_allowed = method.split_once('.').is_some_and(|(domain, name)| {
        let mut all = ALLOWED.iter();
        all.any(|(known, names)| *known == domain && names.contains(&name))
    });
    if !is_allowed {
        return Err(Error(format!("extensions can't use {method}")));
    }
    // Also a request that's let through may be sent elsewhere.
    let leads_on = [
        "Page.navigate",
        "Fetch.continueRequest",
        "Network.continueInterceptedRequest",
    ];
    if leads_on.contains(&method) && (method == "Page.navigate" || !params["url"].is_null()) {
        let url = to_url(params["url"].as_str().unwrap_or(""))?;
        return Reach::default().check(&url, true);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_to_the_page() {
        let check = |method: &str, params: Value| check_call(method, &params).is_ok();
        assert!(check("Network.getAllCookies", json!({})));
        assert!(check(
            "Page.navigate",
            json!({ "url": "https://a.example/" })
        ));
        assert!(!check(
            "Page.navigate",
            json!({ "url": "file:///etc/passwd" })
        ));
        assert!(!check(
            "Page.navigate",
            json!({ "url": "http://127.0.0.1/" })
        ));
        assert!(!check("Browser.setDownloadBehavior", json!({})));
        assert!(!check("Target.createTarget", json!({})));
        let elsewhere = |url: &str| check("Fetch.continueRequest", json!({ "url": url }));
        assert!(check("Fetch.continueRequest", json!({ "requestId": "1" })));
        assert!(elsewhere("https://a.example/") && !elsewhere("file:///etc/passwd"));
    }

    #[test]
    fn gives_pages_no_files() {
        for method in [
            "DOM.setFileInputFiles",
            "DOM.getFileInfo",
            "Input.dispatchDragEvent",
            "Input.setInterceptDrags",
            "Network.loadNetworkResource",
            "Page.setDownloadBehavior",
            "Page.setInterceptFileChooserDialog",
            "Page.newOneWithFiles",
            "Input",
        ] {
            let e = check_call(method, &json!({})).unwrap_err();
            assert_eq!(e.0, format!("extensions can't use {method}"));
        }
    }

    /// Needs Chrome, and nothing of the internet.
    #[test]
    #[ignore = "it starts a browser"]
    fn does_what_extensions_ask() {
        let _alone = lock(&crate::extensions::browser::IN_USE);
        let remote = Arc::<Remote>::default();
        let order = |order: Value| {
            let order = serde_json::from_value(order).unwrap();
            remote.carry_out(order, |_, _, _| {})
        };
        let json = |answer: Result<Answer>| match answer.unwrap() {
            Answer::Json(value) => value,
            Answer::Bytes(_) => panic!("bytes"),
        };
        let tab = json(order(json!({ "do": "open", "timeout": 5 })));
        let page = "document.body.innerHTML = `<input id=a><button onclick=\"b.textContent = a.value\">Go</button><p id=b>`; navigator.userAgent";
        let agent = json(order(
            json!({ "do": "evaluate", "tab": tab, "script": page }),
        ));
        assert!(!agent.as_str().unwrap().contains("Headless"));
        order(json!({ "do": "type", "tab": tab, "selector": "#a", "text": "hello" })).unwrap();
        order(json!({ "do": "click", "tab": tab, "selector": "button" })).unwrap();
        order(json!({ "do": "wait", "tab": tab, "selector": "#b", "isSeen": true })).unwrap();
        let read = json!({ "do": "read", "tab": tab, "selector": "#b", "what": "e.textContent" });
        assert_eq!(json(order(read)), "hello");
        let picture = order(json!({ "do": "picture", "tab": tab, "selector": "button" }));
        let Answer::Bytes(picture) = picture.unwrap() else {
            panic!("no picture");
        };
        assert!(picture.starts_with(b"\x89PNG"));
        let drop = json!({ "type": "drop", "x": 1, "y": 1,
            "data": { "items": [], "files": ["/etc/passwd"], "dragOperationsMask": 1 } });
        let drop = json!({ "do": "call", "tab": tab, "method": "Input.dispatchDragEvent", "params": drop });
        assert!(order(drop).is_err());
        let there = json!({ "do": "navigate", "tab": tab, "url": "http://localhost/" });
        assert!(order(there).is_err());
        order(json!({ "do": "close", "tab": tab })).unwrap();
        let gone = json!({ "do": "evaluate", "tab": tab, "script": "1" });
        assert!(order(gone).is_err());
        super::super::close();
    }
}
