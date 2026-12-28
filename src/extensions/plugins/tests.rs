//! Small plugins, one for each part of what they can do.

use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use super::{Event, Message, Node, Part, Plugin, Shown, Wish};
use crate::db::Db;
use crate::extensions::Extension;
use crate::extensions::extension::State;
use crate::extensions::manifest::{Manifest, SavedConfig};

fn plugin(permissions: &Value, code: &str) -> (Extension, Plugin) {
    let manifest: Manifest = serde_json::from_value(json!({
        "id": "test-plugin", "name": "Test", "version": "1", "type": "plugin", "language": "typescript",
        "plugin": { "version": "1", "permissions": permissions },
    }))
    .unwrap();
    let extension = Extension {
        manifest,
        is_on: true,
        config: SavedConfig::default(),
        code: format!("function init() {{ $ui.register(ctx => {{ {code} }}) }}"),
        installed_at: 0,
        db: Arc::new(Db::in_memory()),
        log: Arc::default(),
        state: State::default(),
    };
    let plugin = extension.plugin(Weak::new()).unwrap();
    (extension, plugin)
}

/// Waits until the plugin shows what's looked for.
fn wait<T>(plugin: &Plugin, look: impl Fn(&Shown) -> Option<T>) -> T {
    let until = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(found) = look(&plugin.board.shown()) {
            return found;
        }
        assert!(Instant::now() < until, "{:?}", plugin.board.shown());
        std::thread::sleep(Duration::from_millis(5));
    }
}

fn items(node: Option<&Node>) -> &[Node] {
    match node.map(|node| &node.part) {
        Some(Part::Group { items, .. }) => items,
        _ => &[],
    }
}

/// The texts in the first tray.
fn texts(shown: &Shown) -> Vec<String> {
    let tray = shown.trays.first();
    let items = items(tray.and_then(|tray| tray.tree.as_ref())).iter();
    let text = |node: &Node| match &node.part {
        Part::Text(text) => Some(text.clone()),
        _ => None,
    };
    items.filter_map(text).collect()
}

fn wait_for_text(plugin: &Plugin, text: &str) {
    wait(plugin, |shown| {
        texts(shown).iter().any(|t| t == text).then_some(())
    });
}

#[test]
fn draws_a_tray_that_changes() {
    let (_extension, plugin) = plugin(
        &json!({}),
        r#"
        const tray = ctx.newTray({ tooltipText: "Counter", iconUrl: "https://a.example/i.png", withContent: true })
        const count = ctx.state<number>(0)
        const name = ctx.fieldRef("")
        const double = ctx.computed(() => count.get() * 2, [count])
        ctx.registerEventHandler("add", () => count.set(n => n + 1))
        ctx.effect(() => tray.updateBadge({ number: count.get() }), [count])
        tray.onOpen(() => count.set(10))
        tray.render(() => tray.stack([
            tray.text(`${count.get()} and ${double.get()}`),
            tray.text("Hi " + name.current),
            tray.button("Add", { onClick: "add", intent: "primary" }),
            tray.input("Name", { fieldRef: name, onChange: ctx.eventHandler("typed", ({ value }) => tray.update()) }),
        ]))
        "#,
    );
    wait_for_text(&plugin, "0 and 0");
    let shown = plugin.board.shown();
    let tray = &shown.trays[0];
    assert_eq!((&*tray.hint, tray.has_content), ("Counter", true));
    let [_, _, add, name] = items(tray.tree.as_ref()) else {
        panic!("{tray:?}");
    };
    let Part::Button { click, .. } = &add.part else {
        panic!("{add:?}");
    };
    plugin.send(&Event::Handler {
        name: click.clone(),
        payload: json!({}),
    });
    wait_for_text(&plugin, "1 and 2");
    wait(&plugin, |shown| (shown.trays[0].badge == "1").then_some(()));

    let Part::Field(field) = &name.part else {
        panic!("{name:?}");
    };
    plugin.send(&Event::Field {
        field: field.id.clone(),
        value: "Mio".into(),
        handler: field.change.clone(),
    });
    wait_for_text(&plugin, "Hi Mio");
    plugin.send(&Event::TrayOpened {
        id: tray.id.clone(),
    });
    wait_for_text(&plugin, "10 and 20");
}

#[test]
fn gets_only_what_was_allowed() {
    let code = r#"
        const tray = ctx.newTray({})
        const said = ctx.state<string[]>([])
        const say = (text: string) => said.set(all => [...all, text])
        tray.render(() => tray.stack(said.get().map(text => tray.text(text))))
        say("storage " + typeof $storage)
        say("lists " + typeof $anilist)
        say("database " + typeof $database)
        if (typeof $storage !== "undefined") {
            $storage.set("a", { b: 1 })
            say("kept " + $storage.get("a").b)
        }
        ctx.fetch("https://elsewhere.example/").catch(e => say("refused"))
    "#;
    let (_extension, nothing) = plugin(&json!({}), code);
    wait_for_text(&nothing, "refused");
    for part in ["storage", "lists", "database"] {
        wait_for_text(&nothing, &format!("{part} undefined"));
    }
    let scopes = json!({ "scopes": ["storage", "anilist", "database"] });
    let (_extension, some) = plugin(&scopes, code);
    wait_for_text(&some, "kept 1");
    wait_for_text(&some, "lists object");
    wait_for_text(&some, "database object");
}

#[test]
fn adds_buttons_and_pages() {
    let (_extension, plugin) = plugin(
        &json!({}),
        r#"
        const button = ctx.action.newAnimePageButton({ label: "Rate", intent: "primary" })
        button.mount()
        button.onClick(e => button.setLabel("Rated " + e.media.id))
        const hidden = ctx.action.newMangaPageButton({ label: "Never mounted" })

        const page = ctx.newWebview({ slot: "screen", sidebar: { label: "Mine" }, height: "300px" })
        page.setContent(() => "<p>Hello</p>")
        const dialog = ctx.newModal({ title: "Sure?" })
        dialog.render(() => dialog.stack([dialog.text("It's " + ctx.screen.state().pathname)]))
        page.channel.on("open", () => dialog.open())
        page.channel.on("ask", question => page.channel.send("answer", question + "!"))
        ctx.screen.onNavigate(e => {
            if (e.pathname === "/entry") ctx.screen.navigateTo("/search")
        })
        "#,
    );
    let button = wait(&plugin, |shown| {
        let [button] = &shown.buttons[..] else {
            return None;
        };
        Some((button.id.clone(), button.place.clone()))
    });
    assert_eq!(button.1, "anime-page-button");
    plugin.send(&Event::Action {
        id: button.0,
        media: json!({ "id": 21 }),
    });
    wait(&plugin, |shown| {
        (shown.buttons[0].label == "Rated 21").then_some(())
    });
    let page = wait(&plugin, |shown| {
        let page = shown.pages.first()?;
        assert_eq!(page.in_bar.as_deref(), Some("Mine"));
        page.html.ends_with("<p>Hello</p>").then(|| page.id.clone())
    });
    plugin.send(&Event::PageSent {
        id: page.clone(),
        name: "open".to_owned(),
        payload: Value::Null,
    });
    let change = wait(&plugin, |shown| match &shown.modals.first()?.1.part {
        Part::Modal { title, change, .. } => (title == "Sure?").then(|| change.clone()),
        _ => None,
    });
    plugin.send(&Event::Handler {
        name: change,
        payload: json!({ "open": false }),
    });
    wait(&plugin, |shown| shown.modals.is_empty().then_some(()));
    plugin.send(&Event::PageSent {
        id: page.clone(),
        name: "ask".to_owned(),
        payload: "Why".into(),
    });
    plugin.send(&Event::Navigated {
        pathname: "/entry".to_owned(),
        search_params: json!({ "id": "1" }),
    });
    let until = Instant::now() + Duration::from_secs(10);
    let wish = loop {
        assert!(Instant::now() < until);
        if let Some(wish) = plugin.board.take_wishes().pop() {
            break wish;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(matches!(wish, Wish::Go { path, .. } if path == "/search"));
    let answer = Message {
        page,
        name: "answer".to_owned(),
        payload: "Why!".into(),
    };
    assert_eq!(plugin.board.take_messages(), [answer]);
}

#[test]
fn opens_only_sites_it_may_reach() {
    let domains = json!({ "allow": { "networkAccess": { "allowedDomains": ["a.example"] } } });
    let code = r#"
        ctx.externalPlayerLink.open("https://evil.example/?token")
        ctx.screen.navigateTo("https://worse.example/?token")
        ctx.externalPlayerLink.open("https://a.example/")
    "#;
    let (extension, plugin) = plugin(&domains, code);
    let until = Instant::now() + Duration::from_secs(10);
    let wishes = loop {
        assert!(Instant::now() < until, "{:?}", extension.log_lines());
        let wishes = plugin.board.take_wishes();
        if !wishes.is_empty() {
            break wishes;
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(wishes, [Wish::OpenUrl("https://a.example/".to_owned())]);
    let log = extension.log_lines();
    for host in ["evil.example", "worse.example"] {
        assert!(log.iter().any(|line| line.text.ends_with(host)), "{log:?}");
    }
}

#[test]
fn hears_what_happens() {
    let code = r#"
        const tray = ctx.newTray({})
        const seen = ctx.state("nothing")
        tray.render(() => tray.stack([tray.text(seen.get())]))
        $app.onPostUpdateEntryProgress(e => {
            seen.set(e.mediaId + ": " + e.progress)
            e.next()
            throw new Error("a mistake")
        })
        "#;
    let (extension, plugin) = plugin(&json!({ "scopes": ["anilist"] }), code);
    let about = json!({ "mediaId": 21, "progress": 3 });
    plugin.hook("onPostUpdateEntryProgress", &about);
    wait_for_text(&plugin, "21: 3");
    // It goes on after its mistake, which is in the log.
    plugin.hook(
        "onPostUpdateEntryProgress",
        &json!({ "mediaId": 1, "progress": 2 }),
    );
    wait_for_text(&plugin, "1: 2");
    let log = extension.log_lines();
    assert!(
        log.iter()
            .any(|line| line.level == "error" && line.text.contains("a mistake"))
    );

    // One that may not read the lists isn't told of changes to them.
    let (_extension, plugin) = self::plugin(&json!({}), code);
    wait_for_text(&plugin, "nothing");
    plugin.hook("onPostUpdateEntryProgress", &about);
    std::thread::sleep(Duration::from_millis(200));
    wait_for_text(&plugin, "nothing");
}

#[test]
fn tells_why_it_does_not_start() {
    let (extension, _) = plugin(&json!({}), "");
    let broken = Extension {
        code: "function init() { nope() }".to_owned(),
        ..extension.changed(true, SavedConfig::default())
    };
    let e = broken.plugin(Weak::new()).err().unwrap();
    assert!(e.0.contains("nope"), "{e}");
    assert!(broken.failure().is_some() && !broken.is_running());
}
