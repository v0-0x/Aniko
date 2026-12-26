//! The page for browsers: its files are a part of the program.

use std::collections::BTreeMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, LazyLock};

use axum::Router;
use axum::extract::Path;
use axum::http::header::{CACHE_CONTROL, CONTENT_TYPE, ETAG, IF_NONE_MATCH};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use lucide_icons::Icon;

use crate::backend::Backend;

const HTML: &str = "text/html; charset=utf-8";
const CSS: &str = "text/css; charset=utf-8";
const SCRIPT: &str = "text/javascript; charset=utf-8";

struct File {
    kind: &'static str,
    content: Vec<u8>,
    /// Changes with what's in it.
    tag: String,
}

/// The symbols the page uses, by its names for them.
const ICONS: &[(&str, Icon)] = &[
    ("audio", Icon::AudioLines),
    ("back", Icon::ArrowLeft),
    ("backward", Icon::RotateCcw),
    ("bell", Icon::Bell),
    ("book", Icon::BookOpen),
    ("calendar", Icon::Calendar),
    ("chart", Icon::ChartColumn),
    ("check", Icon::Check),
    ("chevronDown", Icon::ChevronDown),
    ("chevronLeft", Icon::ChevronLeft),
    ("chevronRight", Icon::ChevronRight),
    ("close", Icon::X),
    ("compass", Icon::Compass),
    ("copy", Icon::Copy),
    ("dice", Icon::Dices),
    ("down", Icon::ArrowDown),
    ("download", Icon::Download),
    ("edit", Icon::Pencil),
    ("eye", Icon::Eye),
    ("eyeOff", Icon::EyeOff),
    ("fast", Icon::Gauge),
    ("filter", Icon::SlidersHorizontal),
    ("folder", Icon::HardDrive),
    ("forward", Icon::RotateCw),
    ("fullscreen", Icon::Maximize),
    ("globe", Icon::Globe),
    ("home", Icon::House),
    ("info", Icon::Info),
    ("link", Icon::Link2),
    ("list", Icon::List),
    ("login", Icon::LogIn),
    ("logout", Icon::LogOut),
    ("magnet", Icon::Magnet),
    ("menu", Icon::Menu),
    ("minus", Icon::Minus),
    ("more", Icon::Ellipsis),
    ("mute", Icon::VolumeX),
    ("next", Icon::SkipForward),
    ("open", Icon::ExternalLink),
    ("pages", Icon::Columns2),
    ("pause", Icon::Pause),
    ("picture", Icon::PictureInPicture2),
    ("play", Icon::Play),
    ("playlist", Icon::ListVideo),
    ("plus", Icon::Plus),
    ("previous", Icon::SkipBack),
    ("refresh", Icon::RefreshCw),
    ("rss", Icon::Rss),
    ("search", Icon::Search),
    ("settings", Icon::Settings),
    ("star", Icon::Star),
    ("strip", Icon::Rows3),
    ("subtitles", Icon::Captions),
    ("test", Icon::FlaskConical),
    ("trash", Icon::Trash2),
    ("unmatched", Icon::CircleQuestionMark),
    ("up", Icon::ArrowUp),
    ("volume", Icon::Volume2),
    ("windowed", Icon::Minimize),
];

/// The symbols as a script for the page: where each is in the font.
fn icons() -> String {
    let icons: BTreeMap<_, _> = ICONS
        .iter()
        .map(|(name, icon)| (*name, icon.unicode()))
        .collect();
    let icons = serde_json::to_string(&icons).unwrap_or_default();
    format!("export default {icons};\n")
}

static FILES: LazyLock<BTreeMap<&str, File>> = LazyLock::new(|| {
    let icons = icons();
    let files: &[(&str, &str, &[u8])] = &[
        ("", HTML, include_bytes!("page/index.html")),
        ("style.css", CSS, include_bytes!("page/style.css")),
        ("player.css", CSS, include_bytes!("page/player.css")),
        ("app.js", SCRIPT, include_bytes!("page/app.js")),
        ("ui.js", SCRIPT, include_bytes!("page/ui.js")),
        ("cards.js", SCRIPT, include_bytes!("page/cards.js")),
        ("browse.js", SCRIPT, include_bytes!("page/browse.js")),
        ("search.js", SCRIPT, include_bytes!("page/search.js")),
        ("anime.js", SCRIPT, include_bytes!("page/anime.js")),
        ("online.js", SCRIPT, include_bytes!("page/online.js")),
        ("torrents.js", SCRIPT, include_bytes!("page/torrents.js")),
        ("manga.js", SCRIPT, include_bytes!("page/manga.js")),
        ("reader.js", SCRIPT, include_bytes!("page/reader.js")),
        ("auto.js", SCRIPT, include_bytes!("page/auto.js")),
        ("stats.js", SCRIPT, include_bytes!("page/stats.js")),
        ("mine.js", SCRIPT, include_bytes!("page/mine.js")),
        ("settings.js", SCRIPT, include_bytes!("page/settings.js")),
        ("player.js", SCRIPT, include_bytes!("page/player.js")),
        ("source.js", SCRIPT, include_bytes!("page/source.js")),
        ("ass.js", SCRIPT, include_bytes!("page/ass.js")),
        ("remote.js", SCRIPT, include_bytes!("page/remote.js")),
        ("icons.js", SCRIPT, icons.as_bytes()),
        (
            "page.webmanifest",
            "application/manifest+json",
            include_bytes!("page/page.webmanifest"),
        ),
        ("logo.png", "image/png", crate::desktop::LOGO),
        ("inter.ttf", "font/ttf", crate::ui::theme::INTER),
        ("icons.ttf", "font/ttf", lucide_icons::LUCIDE_FONT_BYTES),
    ];
    let file = |(name, kind, content): &(&'static str, &'static str, &[u8])| {
        let mut hasher = DefaultHasher::new();
        content.hash(&mut hasher);
        let file = File {
            kind,
            content: content.to_vec(),
            tag: format!("\"{:x}\"", hasher.finish()),
        };
        (*name, file)
    };
    files.iter().map(file).collect()
});

pub fn routes() -> Router<Arc<Backend>> {
    Router::new()
        .route(
            "/",
            get(|headers: HeaderMap| async move { give("", &headers) }),
        )
        .route(
            "/{name}",
            get(
                |Path(name): Path<String>, headers: HeaderMap| async move { give(&name, &headers) },
            ),
        )
}

/// A file, unless the browser has it as it is. A new version is noticed at
/// once.
fn give(name: &str, headers: &HeaderMap) -> Response {
    let Some(file) = FILES.get(name) else {
        return (StatusCode::NOT_FOUND, "There's nothing here.").into_response();
    };
    let known = [(ETAG, file.tag.as_str()), (CACHE_CONTROL, "no-cache")];
    let has = headers.get(IF_NONE_MATCH).and_then(|v| v.to_str().ok());
    if has == Some(&file.tag) {
        return (StatusCode::NOT_MODIFIED, known).into_response();
    }
    (known, [(CONTENT_TYPE, file.kind)], file.content.as_slice()).into_response()
}
