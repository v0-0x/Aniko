//! Where openings, endings and recaps are, from AniSkip.

use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::db::Db;
use crate::settings::PlaybackSettings;
use crate::util::http;

const DAY: Duration = Duration::from_secs(24 * 3600);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SkipKind {
    Opening,
    Ending,
    Recap,
    Preview,
}

impl SkipKind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Opening => "opening",
            Self::Ending => "ending",
            Self::Recap => "recap",
            Self::Preview => "preview",
        }
    }

    /// Whether the settings skip it without asking.
    pub fn is_automatic(self, settings: &PlaybackSettings) -> bool {
        match self {
            Self::Opening => settings.skip_intro_ani_skip,
            Self::Ending => settings.skip_outro_ani_skip,
            Self::Recap | Self::Preview => settings.skip_recap_ani_skip,
        }
    }
}

/// A part of an episode, in seconds.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Skip {
    pub kind: SkipKind,
    pub start: f64,
    pub end: f64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Response {
    results: Vec<Found>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Found {
    interval: Interval,
    skip_type: String,
    #[serde(default)]
    episode_length: f64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Interval {
    start_time: f64,
    end_time: f64,
}

/// The parts of an episode `length` seconds long. The times are recorded on
/// one version of it (TV, Blu-ray, a site's cut): AniSkip only gives those of
/// a version about as long, which still have to be moved by the difference.
pub fn fetch(db: &Db, mal_id: i64, episode: i32, length: f64) -> Vec<Skip> {
    let seconds = length.round();
    let key = format!("aniskip:{mal_id}:{episode}:{seconds}");
    if let Some(skips) = db.cached(&key) {
        return skips;
    }
    let types = "types[]=op&types[]=ed&types[]=recap&types[]=mixed-op&types[]=mixed-ed";
    let url = format!(
        "https://api.aniskip.com/v2/skip-times/{mal_id}/{episode}?{types}&episodeLength={seconds}"
    );
    let response: Response = match http::get_json(&url) {
        Ok(response) => response,
        // It answers "not found" as an error, which isn't one.
        Err(e) if e.0.contains("404") => Response::default(),
        Err(e) => {
            crate::log!("aniskip: {e}");
            return Vec::new();
        }
    };
    let skips = skips_in(&response.results, length);
    // Times for a new episode come within days of it airing.
    db.cache(
        &key,
        &skips,
        if skips.is_empty() { DAY / 4 } else { 7 * DAY },
    );
    skips
}

fn skips_in(found: &[Found], length: f64) -> Vec<Skip> {
    let has = |kind: &str| found.iter().any(|f| f.skip_type == kind);
    let mut skips: Vec<Skip> = found
        .iter()
        // With both, the mixed one (over scenes of the episode) is right.
        .filter(|f| !has(&format!("mixed-{}", f.skip_type)))
        .filter_map(|f| {
            let offset = if f.episode_length > 0.0 {
                length - f.episode_length
            } else {
                0.0
            };
            let start = (f.interval.start_time + offset).max(0.0);
            let end = (f.interval.end_time + offset).min(length);
            let kind = match f.skip_type.trim_start_matches("mixed-") {
                "op" => SkipKind::Opening,
                "ed" => SkipKind::Ending,
                // It calls the next episode's preview a recap too.
                "recap" if start > length / 2.0 => SkipKind::Preview,
                "recap" => SkipKind::Recap,
                _ => return None,
            };
            (end - start >= 1.0).then_some(Skip { kind, start, end })
        })
        .collect();
    skips.sort_by(|a, b| a.start.total_cmp(&b.start));
    skips
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moves_times_to_this_version() {
        let response: Response = serde_json::from_value(serde_json::json!({"found": true, "results": [
            {"interval": {"startTime": 1300, "endTime": 1390}, "skipType": "ed", "episodeLength": 1420},
            {"interval": {"startTime": 60, "endTime": 150}, "skipType": "op", "episodeLength": 1420},
            {"interval": {"startTime": 65, "endTime": 155}, "skipType": "mixed-op", "episodeLength": 1420},
            {"interval": {"startTime": 1395, "endTime": 1420}, "skipType": "recap", "episodeLength": 1420}
        ]}))
        .unwrap();
        let skips = skips_in(&response.results, 1430.0);
        let expected = [
            (SkipKind::Opening, 75.0, 165.0),
            (SkipKind::Ending, 1310.0, 1400.0),
            (SkipKind::Preview, 1405.0, 1430.0),
        ];
        assert_eq!(skips.len(), expected.len());
        for (skip, (kind, start, end)) in skips.iter().zip(expected) {
            assert_eq!((skip.kind, skip.start, skip.end), (kind, start, end));
        }
    }
}
