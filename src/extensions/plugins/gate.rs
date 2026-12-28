//! Where a plugin may lead what shows its things: pictures, links and web
//! pages follow the domains it was allowed, as its requests do.

use std::collections::BTreeSet;
use std::sync::{Arc, Mutex};

use url::Url;

use super::tree::{Node, Part};
use crate::extensions::lock;
use crate::extensions::reach::Reach;
use crate::extensions::runtime::Log;
use crate::util::{Error, Result};

/// So that a plugin can't fill its log with where it may not go.
const MOST_TOLD: usize = 50;

#[derive(Default)]
pub struct Gate {
    reach: Reach,
    log: Arc<Log>,
    /// What its log says already.
    told: Mutex<BTreeSet<String>>,
}

impl Gate {
    pub fn new(reach: Reach, log: Arc<Log>) -> Self {
        Self {
            reach,
            log,
            told: Mutex::default(),
        }
    }

    pub fn reach(&self) -> &Reach {
        &self.reach
    }

    /// Refuses to open a site that it may not reach: the address could tell
    /// that site anything.
    pub fn check_site(&self, address: &str) -> Result<()> {
        self.reach.check(&parse(address)?, true)
    }

    fn check_picture(&self, address: &str) -> Result<()> {
        if address.starts_with("data:") {
            return Ok(());
        }
        self.reach.check_picture(&parse(address)?)
    }

    /// Takes out what leads where it may not go, and has web pages keep to
    /// that too.
    pub fn clean(&self, node: &mut Node) {
        node.each(&mut |node| {
            if let Some(picture) = &mut node.style.picture {
                self.clean_picture(picture);
            }
            match &mut node.part {
                Part::Picture { url, .. } => self.clean_picture(url),
                Part::Link { url, .. } => {
                    let is_allowed = self.check_site(url);
                    self.clean_address(url, "a link", is_allowed);
                }
                Part::Html(html) => *html = self.guarded(html),
                _ => {}
            }
        });
    }

    pub fn clean_picture(&self, address: &mut String) {
        let is_allowed = self.check_picture(address);
        self.clean_address(address, "a picture", is_allowed);
    }

    fn clean_address(&self, address: &mut String, what: &str, is_allowed: Result<()>) {
        if !address.is_empty()
            && let Err(e) = is_allowed
        {
            self.tell(what, &e);
            address.clear();
        }
    }

    /// A web page that only loads what the plugin may.
    pub fn guarded(&self, html: &str) -> String {
        if html.is_empty() {
            return String::new();
        }
        // Before all else, or what's before it could load anything. Only in
        // front of what says which HTML it is, that would count for nothing.
        let start = html.len() - html.trim_start().len();
        let kind = html.get(start..start + 9);
        let has_kind = kind.is_some_and(|kind| kind.eq_ignore_ascii_case("<!doctype"));
        let end = html.find('>').filter(|_| has_kind).map_or(0, |end| end + 1);
        let (kind, rest) = html.split_at(end);
        let policy = self.reach.policy();
        format!(r#"{kind}<meta http-equiv="Content-Security-Policy" content="{policy}">{rest}"#)
    }

    /// Notes what one of its pages couldn't load, as the browser says.
    pub fn blocked(&self, address: &str) {
        let host = parse(address).and_then(|url| crate::extensions::reach::host(&url));
        // Others are of parts of the page itself.
        if let Ok(host) = host {
            self.tell(
                "a page",
                &Error(format!("it wasn't allowed to reach {host}")),
            );
        }
    }

    fn tell(&self, what: &str, why: &Error) {
        let text = format!("{what}: {why}. Only domains in its manifest are.");
        let mut told = lock(&self.told);
        if told.len() < MOST_TOLD && told.insert(text.clone()) {
            self.log.add("warn", text);
        }
    }
}

fn parse(address: &str) -> Result<Url> {
    let is_not = |_| Error(format!("“{address}” isn't an address"));
    address.trim().parse().map_err(is_not)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn gate() -> Gate {
        let reach = Reach::only(&["a.example".to_owned()]);
        Gate::new(reach, Arc::default())
    }

    #[test]
    fn takes_out_what_leads_elsewhere() {
        let gate = gate();
        let link = |to: &str| json!({ "type": "a", "props": { "href": to, "items": [] } });
        let picture = |of: &str| json!({ "type": "img", "props": { "src": of } });
        let tree = json!({ "type": "div", "props": { "items": [
            { "type": "tooltip", "props": { "item": picture("https://evil.example/?token"), "text": "" } },
            picture("https://a.example/a.png"),
            picture("https://s4.anilist.co/cover.jpg"),
            picture("data:image/png;base64,aGk="),
            link("https://evil.example/?token"),
            link("https://a.example/"),
            { "type": "html", "props": { "html": "<p>Hi" } },
        ], "style": { "backgroundImage": "url(https://worse.example/b.png)" } } });
        let mut tree = Node::read(&tree).unwrap();
        gate.clean(&mut tree);
        let shown = serde_json::to_string(&tree).unwrap();
        for gone in ["evil.example", "worse.example"] {
            assert!(!shown.contains(gone), "{shown}");
        }
        for kept in [
            "https://a.example/a.png",
            "s4.anilist",
            "data:image",
            "https://a.example/\"",
            "<meta http",
        ] {
            assert!(shown.contains(kept), "{kept}: {shown}");
        }
        gate.blocked("https://evil.example/again");
        gate.blocked("https://evil.example/and-again");
        gate.blocked("inline");
        let told: Vec<_> = gate.log.lines().into_iter().map(|line| line.text).collect();
        assert_eq!(told.len(), 4, "{told:?}");
        assert!(
            told.iter().all(|text| text.contains(".example")),
            "{told:?}"
        );
    }

    #[test]
    fn puts_the_policy_before_everything() {
        let guarded = |html: &str| gate().guarded(html);
        assert_eq!(guarded(""), "");
        for html in [
            "<script>a()</script><head>",
            "<!-- <!doctype html> --><script>",
            "é<head>",
        ] {
            assert!(guarded(html).starts_with("<meta http-equiv"), "{html}");
        }
        let page = guarded("\n<!DOCTYPE html><img src=x><head>");
        assert!(page.starts_with("\n<!DOCTYPE html><meta http-equiv"));
    }
}
