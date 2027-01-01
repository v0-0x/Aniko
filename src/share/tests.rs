//! Two computers that share with each other, over this one's own network.

use std::collections::BTreeMap;
use std::fs;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::*;
use crate::db::Db;
use crate::history::Source;
use crate::library::Kind;
use crate::player::Source as _;
use crate::settings::Settings;

/// A computer with its library in `dir`.
fn computer(name: &str, dir: &Path) -> Arc<Backend> {
    let library = dir.join("anime");
    fs::create_dir_all(&library).unwrap();
    // One that's free now.
    let free = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = free.local_addr().unwrap().port();
    drop(free);
    let mut settings = Settings::default();
    settings.sharing.enabled = true;
    settings.sharing.name = name.to_owned();
    settings.server.port = port;
    settings.library.folders = vec![library];
    let db = Db::open(&dir.join("sabiko.db")).unwrap();
    settings.save(&db).unwrap();
    // Both on the same AniList account, which none of this asks.
    db.set_kv("anilist_token", "none").unwrap();
    let viewer = serde_json::json!({ "id": 5 });
    db.set_kv("anilist_viewer", &viewer).unwrap();
    drop(db);
    let b = Backend::open_in(dir).unwrap();
    b.server.follow(&b);
    let notices = b.take_notices();
    let texts: Vec<_> = notices.into_iter().map(|n| n.text).collect();
    assert!(texts.is_empty(), "{texts:?}");
    b
}

fn address(b: &Backend) -> String {
    format!("127.0.0.1:{}", b.settings().server.port)
}

pub fn add_video(b: &Backend, name: &str, id: i64, episode: i32) -> PathBuf {
    let path = b.settings().library.folders[0].join(name);
    fs::write(&path, format!("the video {name}")).unwrap();
    let file = LocalFile {
        path: path.clone(),
        media_id: id,
        episode,
        kind: Kind::Main,
        ..LocalFile::default()
    };
    b.save_files(&[file]).unwrap();
    path
}

/// Has one ask the others, until something is so.
fn ask_until(b: &Arc<Backend>, is_so: impl Fn() -> bool) {
    let started = Instant::now();
    while !is_so() {
        assert!(started.elapsed() < Duration::from_secs(20), "nothing came");
        for peer in lock(&b.sharing.peers).iter_mut() {
            peer.asked = None;
        }
        b.sharing.ask_due(b, Instant::now());
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn id(b: &Backend) -> &str {
    &b.sharing.identity.id
}

/// The one that shares and the one that watches, with their folders.
pub fn pair() -> (Arc<Backend>, Arc<Backend>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let host = computer("Desk", &dir.path().join("host"));
    let guest = computer("Couch", &dir.path().join("guest"));
    let found = guest.sharing.connect(&guest, &address(&host)).unwrap();
    assert_eq!(found, "Desk");
    host.sharing.connect(&host, &address(&guest)).unwrap();
    (host, guest, dir)
}

pub fn share(host: &Arc<Backend>, guest: &Arc<Backend>) {
    let grant = |what| host.sharing.grant(host, id(guest), what, true).unwrap();
    grant(Grant::Library);
    grant(Grant::Downloads);
    let has_files = || !guest.files().files(1).is_empty();
    ask_until(guest, has_files);
}

#[test]
fn shares_with_who_may_have_it() {
    let (host, guest, dir) = pair();
    let video = add_video(&host, "Show - 01.mkv", 1, 1);
    fs::write(video.with_extension("en.srt"), "a line").unwrap();
    add_video(&host, "unknown.mkv", 0, 0);

    // Nothing until the user allows it.
    let target = guest.sharing.target_if(id(&host), |_| true).unwrap();
    let files = call::Call::get("/api/peer/files");
    assert!(files.ask(&guest, &target).is_err());
    assert!(guest.sharing.files().is_empty());

    share(&host, &guest);
    let files = guest.sharing.files();
    assert_eq!(files.len(), 1, "only what's of an anime");
    let (whose, _) = Host::parse(&files[0].path).unwrap();
    assert_eq!(whose, id(&host));

    // A player gets it by its address alone, and any part of it.
    let playable = guest.sharing.playable(&guest, &files[0].path).unwrap();
    assert_eq!(playable.subtitles.len(), 1);
    assert_eq!(
        fs::read_to_string(&playable.subtitles[0]).unwrap(),
        "a line"
    );
    let get = |url: &str, headers: &BTreeMap<String, String>| {
        let mut request = ureq::get(url).header("range", "bytes=4-8");
        for (name, value) in headers {
            request = request.header(name, value);
        }
        let mut text = String::new();
        let mut body = request.call()?.into_body();
        body.as_reader().read_to_string(&mut text)?;
        Ok::<_, ureq::Error>(text)
    };
    let stream = &playable.stream;
    assert_eq!(get(&stream.url, &stream.headers).unwrap(), "video");
    // As does what a browser is given.
    let file = RemoteFile::open(stream).unwrap();
    assert_eq!(file.size(), 23);
    file.seek(4).unwrap();
    let mut part = [0; 5];
    file.read(&mut part).unwrap();
    assert_eq!(&part, b"video");
    // But no other file with the same.
    let other = stream.url.replace("Show", "Shew");
    assert!(get(&other, &stream.headers).is_err());

    // Nor one that isn't in the library.
    fs::write(dir.path().join("host/secret.txt"), "secret").unwrap();
    for odd in ["../secret.txt", "secret.txt", "../../host/sabiko.db"] {
        let path = host.settings().library.folders[0].join(odd);
        let path = Host::path(id(&host), &path.to_string_lossy());
        assert!(guest.sharing.playable(&guest, &path).is_err(), "{odd}");
    }

    host.sharing
        .grant(&host, id(&guest), Grant::Library, false)
        .unwrap();
    ask_until(&guest, || guest.files().files(1).is_empty());
    assert!(guest.sharing.playable(&guest, &files[0].path).is_err());
}

/// Something between the two that changes the answers of `to`. Gives its port.
fn meddler(to: String, change: fn(String) -> String) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn(move || {
        for from in listener.incoming() {
            let mut from = from.unwrap();
            let mut asked = [0; 4096];
            let length = from.read(&mut asked).unwrap();
            let mut there = TcpStream::connect(&to).unwrap();
            there.write_all(&asked[..length]).unwrap();
            let patience = Some(Duration::from_millis(300));
            there.set_read_timeout(patience).unwrap();
            let mut answer = Vec::new();
            let _ = there.read_to_end(&mut answer);
            let answer = change(String::from_utf8(answer).unwrap());
            from.write_all(answer.as_bytes()).unwrap();
        }
    });
    port
}

#[test]
fn takes_no_answer_that_was_changed() {
    let (host, guest, _dir) = pair();
    let through = |port| {
        let mut target = lock(&guest.sharing.peers);
        let peer = target.get_mut(id(&host)).unwrap();
        peer.known.port = port;
        call::Target::of(peer).unwrap()
    };
    let hello = |target: &call::Target| {
        let hello = call::Call::get("/api/peer/hello").json::<serde_json::Value>(&guest, target);
        hello.map(|hello| hello["name"].as_str().unwrap().to_owned())
    };
    let knows = |b: &Backend| {
        let peers = lock(&b.sharing.peers);
        peers.get(id(&host)).unwrap().known.proves_bodies
    };
    // One that never proved what it says is an older one, or Aniko.
    lock(&guest.sharing.peers)
        .get_mut(id(&host))
        .unwrap()
        .known
        .proves_bodies = false;
    let without = |answer: String| answer.replace("x-kumo-peer-reply-body", "x-other");
    let older = meddler(address(&host), without);
    assert_eq!(hello(&through(older)).unwrap(), "Desk");
    assert!(!knows(&guest));

    let changed = meddler(address(&host), |answer| answer.replace("Desk", "Disk"));
    let refused = hello(&through(changed)).unwrap_err();
    assert!(refused.0.contains("changed"), "{refused}");

    // One that did always has to.
    let own = host.settings().server.port;
    assert_eq!(hello(&through(own)).unwrap(), "Desk");
    assert!(knows(&guest));
    let refused = hello(&through(older)).unwrap_err();
    assert!(refused.0.contains("as it could before"), "{refused}");
    // Also when it says no.
    let files = call::Call::get("/api/peer/files");
    let no = files.ask(&guest, &through(own)).map(drop).unwrap_err();
    assert!(no.0.contains("isn't shared"), "{no}");
}

#[test]
fn makes_something_only_of_what_it_shares() {
    let (host, guest, _dir) = pair();
    let video = add_video(&host, "Show - 01.mkv", 1, 1);
    let subtitles = video.with_extension("en.srt");
    let line = "1\n00:00:01,000 --> 00:00:02,000\nA line\n";
    fs::write(&subtitles, line).unwrap();
    share(&host, &guest);
    let target = guest.sharing.target_if(id(&host), |_| true).unwrap();
    let get = |what: &str, values: &[(&str, &str)]| {
        let path = playing::with_query(&format!("/api/peer/{what}"), values);
        let bytes = call::Call::get(&path).ask(&guest, &target)?.body;
        Ok::<_, Error>(String::from_utf8_lossy(&bytes).into_owned())
    };
    let refused = |what: &str, values: &[(&str, &str)]| get(what, values).unwrap_err().0;

    let (video, subtitles) = (video.to_string_lossy(), subtitles.to_string_lossy());
    let of_it = [("path", &*video), ("external", &*subtitles)];
    let vtt = get("local/subtitle", &of_it).unwrap();
    assert!(vtt.starts_with("WEBVTT"), "{vtt}");
    assert!(vtt.contains("00:00:01.000 --> 00:00:02.000\nA line"));
    let odd = [("path", &*video), ("external", "/etc/hostname")];
    assert!(refused("local/subtitle", &odd).contains("aren't there"));

    for what in [
        "file",
        "probe",
        "transcode",
        "seekpoint",
        "subtitle",
        "thumb",
    ] {
        let why = refused(&format!("local/{what}"), &[("path", &*subtitles)]);
        assert!(why.contains("isn't shared"), "{what}: {why}");
        let why = refused(&format!("local/{what}"), &[("path", "torrent:1")]);
        assert!(why.contains("play it again"), "{what}: {why}");
    }
    let parts = |path: &str| {
        let wish = serde_json::json!({ "path": path, "caps": null });
        let call = call::Call::post("/api/peer/local/hls", &wish);
        call.ask(&guest, &target).map(|_| ()).unwrap_err().0
    };
    assert!(parts("/etc/hostname").contains("isn't shared"));
    // What's made for another isn't given to this one.
    let why = refused("local/hls/1-another/index.m3u8", &[]);
    assert!(why.contains("ended"), "{why}");

    let torrent = |wish: serde_json::Value| {
        let call = call::Call::post("/api/peer/torrents/stream", &wish);
        call.ask(&guest, &target).map(|_| ()).unwrap_err().0
    };
    let address = serde_json::json!({ "magnet": "http://127.0.0.1/a.torrent" });
    assert!(torrent(address.clone()).contains("magnet link"));
    let rules = Rules {
        genres: vec!["Horror".into()],
        ..Rules::default()
    };
    let pin = Pin::New("1234".to_owned());
    let set = host.sharing.set_rules(&host, id(&guest), rules, &pin);
    set.unwrap();
    assert!(torrent(address).contains("parental controls"));
}

#[test]
fn keeps_away_what_the_rules_say() {
    let (host, guest, _dir) = pair();
    let kept = add_video(&host, "Show - 01.mkv", 1, 1);
    let blocked = add_video(&host, "Other - 01.mkv", 2, 1);
    share(&host, &guest);
    assert_eq!(guest.sharing.files().len(), 2);

    let rules = Rules {
        blocked: vec![2],
        ..Rules::default()
    };
    let pin = Pin::New("1234".to_owned());
    host.sharing
        .set_rules(&host, id(&guest), rules, &pin)
        .unwrap();
    ask_until(&guest, || guest.sharing.controls().is_some());
    ask_until(&guest, || guest.sharing.files().len() == 1);
    assert_eq!(guest.sharing.controls().unwrap().from, ["Desk"]);
    let play = |path: &Path| {
        let path = Host::path(id(&host), &path.to_string_lossy());
        guest.sharing.playable(&guest, &path)
    };
    assert!(play(&kept).is_ok());
    assert!(play(&blocked).is_err());
    // Its own copy neither.
    assert!(guest.sharing.refusal(&guest, 2).is_some());

    // What's watched while who set them is away is told once it's back, also
    // when the program ended meanwhile.
    let port = host.settings().server.port;
    let set_port = |b: &Arc<Backend>, port| {
        if let Some(peer) = lock(&b.sharing.peers).get_mut(id(&host)) {
            peer.known.port = port;
        }
    };
    set_port(&guest, 1);
    guest.save_position((1, 1), 50.0, 100.0, Source::Local);
    guest.sharing.stop(&guest);
    guest.sharing.follow(&guest);
    let told = || host.sharing.look_up(&host, id(&guest)).unwrap().watched;
    assert!(told().is_empty());
    set_port(&guest, port);
    ask_until(&guest, || !told().is_empty());
    assert_eq!((told()[0].media_id, told()[0].position), (1, 50.0));

    // Nor is there a way out of them by forgetting who set them.
    guest.sharing.forget(&guest, id(&host));
    guest.sharing.connect(&guest, &address(&host)).unwrap();
    if let Some(peer) = lock(&guest.sharing.peers).get_mut(id(&host)) {
        peer.known.accepted = Some(false);
    }
    let is_offered = |b: &Backend| b.sharing.devices(b).iter().any(|device| device.offers);
    ask_until(&guest, || is_offered(&guest));
    let mut settings = (*guest.settings()).clone();
    settings.sharing.enabled = false;
    guest.save_settings(settings);
    assert!(guest.settings().sharing.enabled);
    assert!(guest.sharing.refusal(&guest, 2).is_some());

    assert!(guest.sharing.lift_rules(&guest, "4321").is_err());
    guest.sharing.lift_rules(&guest, "1234").unwrap();
    assert!(guest.sharing.refusal(&guest, 2).is_none());
}

#[test]
fn takes_files_from_who_may_send_them() {
    let (host, guest, dir) = pair();
    add_video(&host, "Show - 01.mkv", 1, 1);
    share(&host, &guest);
    let folders = guest.sharing.folders_on(&guest, id(&host)).unwrap();
    assert_eq!(folders.folders.len(), 1);

    let season = dir.path().join("Season 1");
    fs::create_dir_all(&season).unwrap();
    let whole = vec![7_u8; 9 << 20];
    fs::write(season.join("Show - 02.mkv"), &whole).unwrap();
    fs::write(season.join("notes.txt"), "not for a library").unwrap();
    let items = find_items(&[season]);
    assert_eq!(items.len(), 1);
    let send = |items| {
        guest.sharing.upload(&guest, id(&host), "0", items);
        let started = Instant::now();
        while guest.sharing.uploads.is_running() {
            assert!(started.elapsed() < Duration::from_secs(20), "it goes on");
            std::thread::sleep(Duration::from_millis(20));
        }
        let all = guest.sharing.uploads.all();
        assert!(all.iter().all(|one| one.progress == Progress::Done));
    };
    send(items.clone());
    let there = host.settings().library.folders[0].join("Season 1/Show - 02.mkv");
    assert!(fs::read(&there).unwrap() == whole);

    // One that all came of, but that wasn't finished, is then.
    let begun = there.with_file_name("Show - 02.mkv.part");
    fs::rename(&there, &begun).unwrap();
    send(items);
    assert!(there.is_file() && !begun.exists());

    host.sharing
        .grant(&host, id(&guest), Grant::Downloads, false)
        .unwrap();
    assert!(
        call::Call::get("/api/peer/upload")
            .ask(
                &guest,
                &guest.sharing.target_if(id(&host), |_| true).unwrap()
            )
            .is_err()
    );
}

#[test]
fn asks_whose_a_device_is() {
    let (host, guest, _dir) = pair();
    add_video(&host, "Show - 01.mkv", 1, 1);
    host.save_position((1, 1), 40.0, 100.0, Source::Local);
    share(&host, &guest);
    let target = guest.sharing.target_if(id(&host), |_| true).unwrap();
    let ask = |path: &str| {
        let answer = call::Call::get(path).ask(&guest, &target);
        answer.map(|answer| String::from_utf8(answer.body).unwrap())
    };
    let question = |b: &Backend| b.sharing.devices(b)[0].question();

    // It says it's on the same account, which anyone can: it gets the library,
    // but nothing of the account, not even which one that is.
    assert!(ask("/api/peer/files").unwrap().contains("Show"));
    let refused = ask("/api/peer/history?latest=1").unwrap_err();
    assert!(refused.0.contains("device of its user"), "{refused}");
    assert!(!ask("/api/peer/hello").unwrap().contains("\"user\""));
    let synced = guest.sharing.sync_now(&guest).unwrap();
    assert_eq!((synced.with.len(), synced.not_with.len()), (0, 1));
    assert_eq!(question(&host), Some(Question::Own));

    let answer = |b: &Arc<Backend>, of, is_yes| {
        let done = b.sharing.answer(b, of, Question::Own, is_yes);
        assert_eq!(done.unwrap().is_some(), is_yes);
    };
    answer(&host, id(&guest), false);
    assert_eq!(question(&host), None);
    assert!(ask("/api/peer/history").is_err() && ask("/api/peer/files").is_ok());

    answer(&host, id(&guest), true);
    assert!(ask("/api/peer/history").unwrap().contains("40"));
    // The other one asks its user too before it takes any.
    ask_until(&guest, || question(&guest) == Some(Question::Own));
    assert!(guest.history.all().is_empty());
    answer(&guest, id(&host), true);
    ask_until(&guest, || !guest.history.all().is_empty());
}

#[test]
fn knows_the_devices_of_before() {
    let (host, guest, _dir) = pair();
    add_video(&host, "Show - 01.mkv", 1, 1);
    share(&host, &guest);
    let stranger = "aaaaaaaaaaaaaaaa";
    assert!(!host.sharing.is_own(id(&guest)) && !host.sharing.is_own(stranger));
    // As an older version kept them, which didn't ask.
    host.db.delete_kv("share:own-adopted").unwrap();
    host.sharing.adopt_known(&host);
    assert!(host.sharing.is_own(id(&guest)));
    // Only once: what the user says later stays.
    host.sharing
        .grant(&host, id(&guest), Grant::Own, false)
        .unwrap();
    host.sharing.adopt_known(&host);
    assert!(!host.sharing.is_own(id(&guest)));
}

#[test]
fn keeps_history_in_step() {
    let (host, guest, _dir) = pair();
    for (one, other) in [(&host, &guest), (&guest, &host)] {
        one.sharing.grant(one, id(other), Grant::Own, true).unwrap();
    }
    let watch = |b: &Backend, episode, position| {
        b.save_position((1, episode), position, 100.0, Source::Local);
    };
    let position = |b: &Backend, episode| b.history.of(1).get(&episode).map(|w| w.position);
    add_video(&host, "Show - 01.mkv", 1, 1);
    watch(&host, 1, 40.0);
    watch(&guest, 2, 20.0);
    assert_eq!(position(&guest, 1), None);

    share(&host, &guest);
    ask_until(&guest, || position(&guest, 1) == Some(40.0));
    ask_until(&guest, || position(&host, 2) == Some(20.0));

    // Only what's later counts, by the second.
    std::thread::sleep(Duration::from_millis(1100));
    watch(&guest, 1, 60.0);
    let synced = guest.sharing.sync_now(&guest).unwrap();
    assert_eq!(
        (&*synced.with, synced.not_with.len()),
        (&["Desk".to_owned()][..], 0)
    );
    assert_eq!(position(&host, 1), Some(60.0));

    // What's cleared stays so, and what's watched after that still comes.
    guest.history.clear().unwrap();
    guest.sharing.sync_now(&guest).unwrap();
    assert!(guest.history.all().is_empty());
    std::thread::sleep(Duration::from_millis(1100));
    watch(&host, 3, 30.0);
    ask_until(&guest, || position(&guest, 3) == Some(30.0));
    watch(&guest, 4, 45.0);
    ask_until(&guest, || position(&host, 4) == Some(45.0));
    assert_eq!(guest.history.all().len(), 2);
}
