//! A finished anime's season in one torrent, for the auto downloader.

use std::path::Path;

use super::files::{File, episodes_of, is_video, listed, parsed};
use super::stream::Wanted;
use crate::anilist::Media;
use crate::library::Kind;

/// A torrent with all the episodes that are missing.
#[derive(Debug, Clone, PartialEq)]
pub struct Batch {
    pub torrent: Vec<u8>,
    /// All of its files, and whether each is wanted.
    pub files: Vec<(File, bool)>,
    /// Whether that's all there is in it, but for extras.
    pub is_whole: bool,
}

/// Looks for the missing episodes in a .torrent. An episode is to have between
/// so many bytes; 0 is for no limit. Says why it isn't one to take.
pub fn read(
    torrent: Vec<u8>,
    media: &Media,
    missing: &[i32],
    limits: [i64; 2],
) -> Result<Batch, &'static str> {
    let files = listed(&torrent).ok_or("Not a torrent file")?;
    let wanted = Wanted::of(media, 0);
    let episodes = episodes_of(&files, &wanted);
    let episode_videos: Vec<_> = files
        .iter()
        .filter(|file| is_video(&file.path))
        .map(parsed)
        .filter(|file| file.kind != Kind::Extra)
        .collect();
    let mut seasons: Vec<i32> = episode_videos.iter().map(|file| file.season).collect();
    seasons.sort_unstable();
    seasons.dedup();
    let is_beyond = episodes.iter().any(|(n, _)| *n > wanted.length);
    // Nothing tells which of them it is.
    let is_unclear = wanted.season.is_none() && seasons.len() > 1;
    if is_beyond || is_unclear {
        return Err("Other season");
    }
    let of_episode = |n: &i32| Some(episodes.iter().find(|(episode, _)| episode == n)?.1);
    let videos: Option<Vec<usize>> = missing.iter().map(of_episode).collect();
    let videos = videos.ok_or("Not all that's missing")?;

    let size: u64 = videos.iter().map(|index| files[*index].size).sum();
    let size = i64::try_from(size).unwrap_or(i64::MAX) / missing.len().max(1) as i64;
    let [least, most] = limits;
    if size < least {
        return Err("Too small");
    }
    if most > 0 && size > most {
        return Err("Too large");
    }

    let is_whole = videos.len() == episode_videos.len();
    let stem = |path: &Path| path.file_stem().unwrap_or_default().to_owned();
    let stems: Vec<_> = videos.iter().map(|at| stem(&files[*at].path)).collect();
    // Subtitles are named like their video.
    let belongs = |path: &Path| {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let mut stems = stems
            .iter()
            .map(|stem| format!("{}.", stem.to_string_lossy()));
        !is_video(path) && stems.any(|stem| name.starts_with(&stem))
    };
    let files = files.into_iter().enumerate().map(|(index, file)| {
        let is_wanted = is_whole || videos.contains(&index) || belongs(&file.path);
        (file, is_wanted)
    });
    Ok(Batch {
        files: files.collect(),
        torrent,
        is_whole,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::torrents::files::tests::torrent;
    use crate::torrents::season::tests::anime;

    /// Files called like this, `#` being their numbers.
    fn named(name: &str, numbers: std::ops::RangeInclusive<i32>) -> Vec<(String, u64)> {
        numbers
            .map(|n| (name.replace('#', &format!("{n:02}")), 700))
            .collect()
    }

    fn wanted(batch: &Batch) -> Vec<String> {
        let wanted = batch.files.iter().filter(|(_, is_wanted)| *is_wanted);
        wanted
            .map(|(file, _)| {
                file.path
                    .file_name()
                    .unwrap()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect()
    }

    #[test]
    fn takes_a_season_or_what_is_missing_of_it() {
        let show = anime(&["Show"], 12, None);
        let mut files = named("[A] Show - #.mkv", 1..=12);
        files.push(("NC/[A] Show - NCOP.mkv".into(), 50));
        files.extend(named("Subs/[A] Show - #.en.ass", 1..=12));
        let bytes = torrent("[A] Show (01-12)", &files);
        let all: Vec<i32> = (1..=12).collect();
        let batch = read(bytes.clone(), &show, &all, [500, 900]).unwrap();
        assert!(batch.is_whole && wanted(&batch).len() == files.len());

        let batch = read(bytes.clone(), &show, &[3, 12], [0, 0]).unwrap();
        assert!(!batch.is_whole);
        assert_eq!(
            wanted(&batch),
            [
                "[A] Show - 03.mkv",
                "[A] Show - 12.mkv",
                "[A] Show - 03.en.ass",
                "[A] Show - 12.en.ass"
            ]
        );

        let why_not = |limits| read(bytes.clone(), &show, &all, limits).unwrap_err();
        assert_eq!(why_not([800, 0]), "Too small");
        assert_eq!(why_not([0, 600]), "Too large");
        let half = torrent("[A] Show (01-06)", &files[..6]);
        let why = read(half, &show, &all, [0, 0]).unwrap_err();
        assert_eq!(why, "Not all that's missing");
        assert!(read(b"<html>".to_vec(), &show, &all, [0, 0]).is_err());
    }

    #[test]
    fn never_takes_another_season() {
        let first = anime(&["Show"], 12, None);
        let second = anime(&["Show 2nd Season"], 12, Some(12));
        let all: Vec<i32> = (1..=12).collect();
        let both = [
            named("Show S01/Show S01E#.mkv", 1..=12),
            named("Show S02/Show S02E#.mkv", 1..=12),
        ]
        .concat();
        let both = torrent("Show S01-S02", &both);
        for (media, season) in [(&first, "S01"), (&second, "S02")] {
            let batch = read(both.clone(), media, &all, [0, 0]).unwrap();
            assert!(!batch.is_whole && wanted(&batch).len() == 12);
            assert!(wanted(&batch).iter().all(|name| name.contains(season)));
        }
        let only_first = torrent("Show", &named("Show S01E#.mkv", 1..=12));
        assert!(read(only_first, &second, &all, [0, 0]).is_err());
        let longer = torrent("Show", &named("Show - #.mkv", 1..=24));
        assert!(read(longer.clone(), &first, &all, [0, 0]).is_err());
        // Numbered across both.
        let batch = read(longer, &second, &all, [0, 0]).unwrap();
        assert_eq!(wanted(&batch)[0], "Show - 13.mkv");
        // A sequel with a name of its own: nobody knows which one it is.
        let unknown = anime(&["Show: The Return"], 12, Some(12));
        assert!(read(both, &unknown, &all, [0, 0]).is_err());
        let films = torrent("Show Movies", &named("Show Movie #.mkv", 1..=3));
        assert!(read(films, &first, &all, [0, 0]).is_err());
    }
}
