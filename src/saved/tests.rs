//! Saving from another computer, over this one's own network.

use std::slice::from_ref;
use std::time::{Instant, SystemTime};

use super::*;
use crate::player::{Play, prepare};
use crate::share::tests::{add_video, id, pair, share};

/// More than one part of it.
const LONG: usize = 40 << 20;

fn save_all(b: &Arc<Backend>) {
    let started = Instant::now();
    while let Some(run) = b.saved.next(|_| true) {
        assert!(save(b, &run), "{:?}", b.saved.all());
        assert!(started.elapsed() < Duration::from_secs(60));
    }
}

fn bytes(of: u8) -> Vec<u8> {
    (0..LONG)
        .map(|i| of.wrapping_add((i / 1000) as u8))
        .collect()
}

#[test]
fn plays_what_is_saved_without_the_other_computer() {
    let (host, guest, _dir) = pair();
    let video = add_video(&host, "Show - 01.mkv", 1, 1);
    fs::write(video.with_extension("en.srt"), "a line").unwrap();
    add_video(&host, "Show - 02.mkv", 1, 2);
    share(&host, &guest);
    let path = guest.files().episode(1, 1).unwrap().path.clone();
    add(&guest, &[path.clone(), path.clone()]).unwrap();
    assert_eq!(guest.saved.count_left(), 1);
    save_all(&guest);

    // It's once in the library, with the other one, and not given on.
    assert_eq!(guest.files().files(1).len(), 2);
    let here = guest.files().episode(1, 1).unwrap().saved.clone().unwrap();
    assert_eq!(fs::read(&here).unwrap(), fs::read(&video).unwrap());
    let subtitles = here.with_extension("en.srt");
    assert_eq!(fs::read_to_string(subtitles).unwrap(), "a line");
    assert!(guest.files().own(1).next().is_none());

    // The other one goes, and this one starts anew.
    host.server.stop();
    guest.sharing.forget(&guest, id(&host));
    guest.reload_files();
    assert_eq!(guest.files().files(1).len(), 1);
    for play in [Play::Episode(1, 1), Play::File(path.clone())] {
        let request = prepare(&guest, &play).unwrap();
        assert_eq!(Path::new(&request.stream.url), here);
        assert!(request.is_here());
    }
    let again = Saved::load(&guest.db, guest.saved.dir().to_owned());
    assert_eq!(again.all()[0].status, Status::Done);

    remove(&guest, &[path]).unwrap();
    assert!(guest.files().files(1).is_empty() && !here.parent().unwrap().exists());
    assert!(
        Saved::load(&guest.db, guest.saved.dir().to_owned())
            .all()
            .is_empty()
    );
}

#[test]
fn goes_on_where_it_was_unless_the_file_changed() {
    let (host, guest, _dir) = pair();
    let video = add_video(&host, "Show - 01.mkv", 1, 1);
    fs::write(&video, bytes(0)).unwrap();
    share(&host, &guest);
    let path = guest.files().episode(1, 1).unwrap().path.clone();
    add(&guest, from_ref(&path)).unwrap();

    // Interrupted after some of it, which is told apart by what's in it.
    let run = guest.saved.next(|_| true).unwrap();
    let part = guest.sharing.part(&guest, &path, 0, "").unwrap().unwrap();
    assert_eq!(part.size, LONG as u64);
    let to = guest.saved.place(&run.item);
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    // More than was counted: that may not be right.
    fs::write(part_of(&to), [1; 1500]).unwrap();
    guest.saved.update(&run, true, |item| {
        (item.so_far, item.version) = (1000, part.version.clone());
        item.file.size = LONG as i64;
    });
    let again = Saved::load(&guest.db, guest.saved.dir().to_owned());
    assert_eq!(
        (again.all()[0].status, again.all()[0].so_far),
        (Status::Waiting, 1000)
    );
    guest.saved.finish(&run, Status::Waiting, String::new());
    save_all(&guest);
    let came = fs::read(&to).unwrap();
    assert!(came[..1000] == [1; 1000] && came[1000..] == bytes(0)[1000..]);

    // The same with another file in its place.
    remove(&guest, from_ref(&path)).unwrap();
    add(&guest, from_ref(&path)).unwrap();
    let run = guest.saved.next(|_| true).unwrap();
    fs::create_dir_all(to.parent().unwrap()).unwrap();
    fs::write(part_of(&to), [1; 1000]).unwrap();
    guest.saved.update(&run, true, |item| {
        (item.so_far, item.version) = (1000, part.version.clone());
        item.file.size = LONG as i64;
    });
    guest.saved.finish(&run, Status::Waiting, String::new());
    fs::write(&video, bytes(7)).unwrap();
    let later = SystemTime::now() + Duration::from_secs(60);
    File::options()
        .write(true)
        .open(&video)
        .unwrap()
        .set_modified(later)
        .unwrap();
    save_all(&guest);
    assert!(fs::read(&to).unwrap() == bytes(7));
}

#[test]
fn stops_when_it_is_removed_meanwhile() {
    let (host, guest, _dir) = pair();
    add_video(&host, "Show - 01.mkv", 1, 1);
    share(&host, &guest);
    let path = guest.files().episode(1, 1).unwrap().path.clone();
    add(&guest, from_ref(&path)).unwrap();
    let run = guest.saved.next(|_| true).unwrap();
    remove(&guest, from_ref(&path)).unwrap();
    assert!(run.is_stopped() && guest.saved.all().is_empty());
    save(&guest, &run);
    let folder = guest.saved.place(&run.item);
    assert!(!folder.parent().unwrap().exists());

    // One that isn't shared any more says so.
    add(&guest, &[path]).unwrap();
    guest.sharing.forget(&guest, id(&host));
    save_all(&guest);
    let all = guest.saved.all();
    assert_eq!(all[0].status, Status::Failed);
    assert!(all[0].error.contains("isn't known"), "{}", all[0].error);
}

#[test]
fn what_was_watched_goes_when_asked_to() {
    let (host, guest, _dir) = pair();
    add_video(&host, "Show - 01.mkv", 1, 1);
    share(&host, &guest);
    let path = guest.files().episode(1, 1).unwrap().path.clone();
    add(&guest, &[path]).unwrap();
    save_all(&guest);
    guest.finished_episode(1, 1);
    remove_watched(&guest);
    assert_eq!(guest.saved.all().len(), 1, "not unless it's asked for");
    guest.change_settings(|s| s.sharing.remove_watched = true);
    guest.finished_episode(1, 1);
    remove_watched(&guest);
    assert!(guest.saved.all().is_empty());
    assert!(guest.files().episode(1, 1).unwrap().saved.is_none());
}
