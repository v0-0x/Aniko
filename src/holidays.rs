//! What the holidays are called, and what they change.

use ecolor::Color32;

use crate::anilist::SearchParams;
use crate::settings::Holiday;
use crate::theme::{Theme, rgb};

impl Holiday {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Auto => "By the date",
            Self::NewYear => "New Year",
            Self::Valentine => "Valentine's Day",
            Self::Sakura => "Cherry blossoms",
            Self::Summer => "Summer festival",
            Self::Halloween => "Halloween",
            Self::Christmas => "Christmas",
        }
    }

    /// When it's on by itself.
    pub fn when(self) -> &'static str {
        match self {
            Self::Off | Self::Auto => "",
            Self::NewYear => "January 1–7",
            Self::Valentine => "in February",
            Self::Sakura => "in April",
            Self::Summer => "in August",
            Self::Halloween => "in October",
            Self::Christmas => "in December",
        }
    }

    /// What's in the air.
    pub fn effect_name(self) -> &'static str {
        match self {
            Self::Off | Self::Auto => "Snow, bats, hearts",
            Self::NewYear => "Fireworks",
            Self::Valentine => "Floating hearts",
            Self::Sakura => "Falling petals",
            Self::Summer => "Fireflies",
            Self::Halloween => "Bats",
            Self::Christmas => "Falling snow",
        }
    }

    /// The accent, and what everything else leans to a little.
    pub fn colors(self) -> Option<(Color32, Color32)> {
        let (accent, tint) = match self {
            Self::Off | Self::Auto => return None,
            Self::NewYear => (0xf5c542, 0x1e3a8a),
            Self::Valentine => (0xf2557a, 0x9f1239),
            Self::Sakura => (0xf9a8d4, 0xbe185d),
            Self::Summer => (0x2dd4bf, 0x155e75),
            Self::Halloween => (0xf97316, 0x6b21a8),
            Self::Christmas => (0xef4444, 0x166534),
        };
        Some((rgb(accent), rgb(tint)))
    }

    /// A theme with this holiday's colors.
    pub fn dress(self, theme: Theme) -> Theme {
        let Some((accent, tint)) = self.colors() else {
            return theme;
        };
        Theme {
            background: theme.background.lerp_to_gamma(tint, 0.08),
            panel: theme.panel.lerp_to_gamma(tint, 0.07),
            surface: theme.surface.lerp_to_gamma(tint, 0.07),
            raised: theme.raised.lerp_to_gamma(tint, 0.06),
            bright: theme.bright.lerp_to_gamma(tint, 0.06),
            accent,
            on_accent: Theme::on(accent),
            ..theme
        }
    }

    /// Anime that go with it, as a search finds them, and what they're called.
    pub fn picks(self) -> Option<(&'static str, SearchParams)> {
        let (title, genre, tag) = match self {
            Self::Valentine => ("For Valentine's Day", Some("Romance"), None),
            Self::Halloween => ("Halloween picks", Some("Horror"), None),
            Self::Christmas => ("Christmas anime", None, Some("Christmas")),
            _ => return None,
        };
        let params = SearchParams {
            genres: genre.into_iter().map(str::to_owned).collect(),
            tags: tag.into_iter().map(str::to_owned).collect(),
            sort: vec!["POPULARITY_DESC".to_owned()],
            ..SearchParams::default()
        };
        Some((title, params))
    }
}
