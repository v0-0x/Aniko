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
    ("alert", Icon::TriangleAlert),
    ("arrange", Icon::ArrowDownUp),
    ("arrowRight", Icon::ArrowRight),
    ("audio", Icon::AudioLines),
    ("back", Icon::ArrowLeft),
    ("backup", Icon::DatabaseBackup),
    ("backward", Icon::RotateCcw),
    ("bell", Icon::Bell),
    ("bellOff", Icon::BellOff),
    ("book", Icon::BookOpen),
    ("bookmark", Icon::Bookmark),
    ("bookmarkCheck", Icon::BookmarkCheck),
    ("bookmarkPlus", Icon::BookmarkPlus),
    ("bookmarkX", Icon::BookmarkX),
    ("books", Icon::LibraryBig),
    ("calendar", Icon::CalendarDays),
    ("calendarClock", Icon::CalendarClock),
    ("camera", Icon::Camera),
    ("chart", Icon::ChartColumn),
    ("check", Icon::Check),
    ("checks", Icon::CheckCheck),
    ("chevronDown", Icon::ChevronDown),
    ("chevronLeft", Icon::ChevronLeft),
    ("chevronRight", Icon::ChevronRight),
    ("chevronUp", Icon::ChevronUp),
    ("clapperboard", Icon::Clapperboard),
    ("clock", Icon::Clock),
    ("close", Icon::X),
    ("cloudOff", Icon::CloudOff),
    ("compass", Icon::Compass),
    ("copy", Icon::Copy),
    ("cpu", Icon::Cpu),
    ("devices", Icon::MonitorSmartphone),
    ("dice", Icon::Dices),
    ("directory", Icon::Folder),
    ("done", Icon::CircleCheck),
    ("down", Icon::ArrowDown),
    ("download", Icon::Download),
    ("drive", Icon::HardDrive),
    ("edit", Icon::Pencil),
    ("eye", Icon::Eye),
    ("eyeOff", Icon::EyeOff),
    ("fast", Icon::Gauge),
    ("file", Icon::FileText),
    ("filePlus", Icon::FilePlus2),
    ("fileVideo", Icon::FileVideo),
    ("film", Icon::Film),
    ("filter", Icon::SlidersHorizontal),
    ("first", Icon::ChevronsLeft),
    ("flag", Icon::Flag),
    ("folder", Icon::HardDrive),
    ("folderInput", Icon::FolderInput),
    ("folderOpen", Icon::FolderOpen),
    ("folderPlain", Icon::Folder),
    ("folderSearch", Icon::FolderSearch),
    ("folderSync", Icon::FolderSync),
    ("forward", Icon::RotateCw),
    ("fullscreen", Icon::Maximize),
    ("gamepad", Icon::Gamepad2),
    ("globe", Icon::Globe),
    ("grid", Icon::LayoutGrid),
    ("heart", Icon::Heart),
    ("home", Icon::House),
    ("info", Icon::Info),
    ("intoTray", Icon::ArrowDownToLine),
    ("key", Icon::KeyRound),
    ("last", Icon::ChevronsRight),
    ("link", Icon::Link2),
    ("list", Icon::List),
    ("listChecks", Icon::ListChecks),
    ("listEnd", Icon::ListEnd),
    ("listFilter", Icon::ListFilter),
    ("listOrdered", Icon::ListOrdered),
    ("listPlus", Icon::ListPlus),
    ("lock", Icon::Lock),
    ("log", Icon::FileClock),
    ("login", Icon::LogIn),
    ("logout", Icon::LogOut),
    ("magnet", Icon::Magnet),
    ("memory", Icon::MemoryStick),
    ("menu", Icon::Menu),
    ("message", Icon::MessageCircle),
    ("minus", Icon::Minus),
    ("moon", Icon::Moon),
    ("more", Icon::Ellipsis),
    ("moreVertical", Icon::EllipsisVertical),
    ("mute", Icon::VolumeX),
    ("network", Icon::Network),
    ("next", Icon::SkipForward),
    ("numbers", Icon::ChartNoAxesColumn),
    ("off", Icon::CircleDashed),
    ("open", Icon::ExternalLink),
    ("page", Icon::RectangleVertical),
    ("pages", Icon::Columns2),
    ("palette", Icon::Palette),
    ("pause", Icon::Pause),
    ("picture", Icon::PictureInPicture2),
    ("play", Icon::Play),
    ("playlist", Icon::ListVideo),
    ("plus", Icon::Plus),
    ("power", Icon::Power),
    ("previous", Icon::SkipBack),
    ("puzzle", Icon::Puzzle),
    ("raise", Icon::CircleArrowUp),
    ("refresh", Icon::RefreshCw),
    ("retry", Icon::RotateCcw),
    ("rss", Icon::Rss),
    ("save", Icon::Save),
    ("screen", Icon::MonitorPlay),
    ("search", Icon::Search),
    ("server", Icon::Server),
    ("settings", Icon::Settings),
    ("settings2", Icon::Settings2),
    ("shield", Icon::ShieldCheck),
    ("sparkles", Icon::Sparkles),
    ("star", Icon::Star),
    ("stop", Icon::Square),
    ("strip", Icon::Rows3),
    ("subtitles", Icon::Captions),
    ("sync", Icon::ArrowLeftRight),
    ("table", Icon::Table),
    ("terminal", Icon::Terminal),
    ("test", Icon::FlaskConical),
    ("thread", Icon::MessageSquareText),
    ("tools", Icon::Hammer),
    ("trash", Icon::Trash2),
    ("tv", Icon::Tv),
    ("undo", Icon::Undo2),
    ("unlink", Icon::Link2Off),
    ("unmatched", Icon::CircleQuestionMark),
    ("up", Icon::ArrowUp),
    ("upload", Icon::Upload),
    ("user", Icon::UserRound),
    ("userCheck", Icon::UserCheck),
    ("userPlus", Icon::UserPlus),
    ("users", Icon::Users),
    ("volume", Icon::Volume2),
    ("volumeLow", Icon::Volume1),
    ("wand", Icon::WandSparkles),
    ("warmth", Icon::Thermometer),
    ("wifi", Icon::Wifi),
    ("wifiOff", Icon::WifiOff),
    ("window", Icon::AppWindow),
    ("windowed", Icon::Minimize),
    ("wrench", Icon::Wrench),
    ("wrong", Icon::CircleAlert),
    ("zoomIn", Icon::ZoomIn),
    ("zoomOut", Icon::ZoomOut),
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
        ("cards.css", CSS, include_bytes!("page/cards.css")),
        ("media.css", CSS, include_bytes!("page/media.css")),
        ("rows.css", CSS, include_bytes!("page/rows.css")),
        ("settings.css", CSS, include_bytes!("page/settings.css")),
        ("dialogs.css", CSS, include_bytes!("page/dialogs.css")),
        ("tools.css", CSS, include_bytes!("page/tools.css")),
        ("pages.css", CSS, include_bytes!("page/pages.css")),
        ("holiday.css", CSS, include_bytes!("page/holiday.css")),
        ("plugins.css", CSS, include_bytes!("page/plugins.css")),
        ("player.css", CSS, include_bytes!("page/player.css")),
        ("app.js", SCRIPT, include_bytes!("page/app.js")),
        ("old.js", SCRIPT, include_bytes!("page/old.js")),
        ("alerts.js", SCRIPT, include_bytes!("page/alerts.js")),
        ("outside.js", SCRIPT, include_bytes!("page/outside.js")),
        (
            "quicksearch.js",
            SCRIPT,
            include_bytes!("page/quicksearch.js"),
        ),
        ("unsent.js", SCRIPT, include_bytes!("page/unsent.js")),
        ("ui.js", SCRIPT, include_bytes!("page/ui.js")),
        ("logo.js", SCRIPT, include_bytes!("page/logo.js")),
        ("bell.js", SCRIPT, include_bytes!("page/bell.js")),
        ("cards.js", SCRIPT, include_bytes!("page/cards.js")),
        ("browse.js", SCRIPT, include_bytes!("page/browse.js")),
        ("library.js", SCRIPT, include_bytes!("page/library.js")),
        ("filters.js", SCRIPT, include_bytes!("page/filters.js")),
        ("search.js", SCRIPT, include_bytes!("page/search.js")),
        ("anime.js", SCRIPT, include_bytes!("page/anime.js")),
        ("media.js", SCRIPT, include_bytes!("page/media.js")),
        ("details.js", SCRIPT, include_bytes!("page/details.js")),
        ("order.js", SCRIPT, include_bytes!("page/order.js")),
        ("online.js", SCRIPT, include_bytes!("page/online.js")),
        ("torrents.js", SCRIPT, include_bytes!("page/torrents.js")),
        ("manga.js", SCRIPT, include_bytes!("page/manga.js")),
        ("reader.js", SCRIPT, include_bytes!("page/reader.js")),
        ("auto.js", SCRIPT, include_bytes!("page/auto.js")),
        ("seekbar.js", SCRIPT, include_bytes!("page/seekbar.js")),
        (
            "playerepisodes.js",
            SCRIPT,
            include_bytes!("page/playerepisodes.js"),
        ),
        ("charts.js", SCRIPT, include_bytes!("page/charts.js")),
        ("year.js", SCRIPT, include_bytes!("page/year.js")),
        ("numbers.css", CSS, include_bytes!("page/numbers.css")),
        ("profile.css", CSS, include_bytes!("page/profile.css")),
        ("reader.css", CSS, include_bytes!("page/reader.css")),
        ("stats.js", SCRIPT, include_bytes!("page/stats.js")),
        ("live.js", SCRIPT, include_bytes!("page/live.js")),
        ("client.js", SCRIPT, include_bytes!("page/client.js")),
        ("downloads.js", SCRIPT, include_bytes!("page/downloads.js")),
        ("saved.js", SCRIPT, include_bytes!("page/saved.js")),
        ("playlists.js", SCRIPT, include_bytes!("page/playlists.js")),
        ("settings.js", SCRIPT, include_bytes!("page/settings.js")),
        ("home.js", SCRIPT, include_bytes!("page/home.js")),
        ("banner.js", SCRIPT, include_bytes!("page/banner.js")),
        ("picker.js", SCRIPT, include_bytes!("page/picker.js")),
        ("discover.js", SCRIPT, include_bytes!("page/discover.js")),
        ("profile.js", SCRIPT, include_bytes!("page/profile.js")),
        ("tools.js", SCRIPT, include_bytes!("page/tools.js")),
        (
            "foldertools.js",
            SCRIPT,
            include_bytes!("page/foldertools.js"),
        ),
        ("missing.js", SCRIPT, include_bytes!("page/missing.js")),
        ("cleanup.js", SCRIPT, include_bytes!("page/cleanup.js")),
        ("match.js", SCRIPT, include_bytes!("page/match.js")),
        ("folders.js", SCRIPT, include_bytes!("page/folders.js")),
        ("holiday.js", SCRIPT, include_bytes!("page/holiday.js")),
        ("air.js", SCRIPT, include_bytes!("page/air.js")),
        ("themes.js", SCRIPT, include_bytes!("page/themes.js")),
        ("sections.js", SCRIPT, include_bytes!("page/sections.js")),
        ("parental.js", SCRIPT, include_bytes!("page/parental.js")),
        ("upload.js", SCRIPT, include_bytes!("page/upload.js")),
        ("server.js", SCRIPT, include_bytes!("page/server.js")),
        ("network.js", SCRIPT, include_bytes!("page/network.js")),
        ("devices.js", SCRIPT, include_bytes!("page/devices.js")),
        ("system.js", SCRIPT, include_bytes!("page/system.js")),
        ("updates.js", SCRIPT, include_bytes!("page/updates.js")),
        (
            "extensions.js",
            SCRIPT,
            include_bytes!("page/extensions.js"),
        ),
        (
            "settingparts.js",
            SCRIPT,
            include_bytes!("page/settingparts.js"),
        ),
        (
            "appearance.js",
            SCRIPT,
            include_bytes!("page/appearance.js"),
        ),
        ("watching.js", SCRIPT, include_bytes!("page/watching.js")),
        ("finding.js", SCRIPT, include_bytes!("page/finding.js")),
        ("data.js", SCRIPT, include_bytes!("page/data.js")),
        (
            "extensiondialogs.js",
            SCRIPT,
            include_bytes!("page/extensiondialogs.js"),
        ),
        (
            "marketplace.js",
            SCRIPT,
            include_bytes!("page/marketplace.js"),
        ),
        ("plugins.js", SCRIPT, include_bytes!("page/plugins.js")),
        ("tree.js", SCRIPT, include_bytes!("page/tree.js")),
        ("player.js", SCRIPT, include_bytes!("page/player.js")),
        ("source.js", SCRIPT, include_bytes!("page/source.js")),
        ("native.js", SCRIPT, include_bytes!("page/native.js")),
        ("shell.js", SCRIPT, include_bytes!("page/shell.js")),
        ("ass.js", SCRIPT, include_bytes!("page/ass.js")),
        ("remote.js", SCRIPT, include_bytes!("page/remote.js")),
        ("icons.js", SCRIPT, icons.as_bytes()),
        (
            "page.webmanifest",
            "application/manifest+json",
            include_bytes!("page/page.webmanifest"),
        ),
        ("logo.png", "image/png", crate::desktop::LOGO),
        ("inter.ttf", "font/ttf", crate::theme::INTER),
        ("mono.ttf", "font/ttf", crate::theme::JETBRAINS_MONO),
        ("icons.ttf", "font/ttf", lucide_icons::LUCIDE_FONT_BYTES),
        ("fine.ttf", "font/ttf", crate::theme::LUCIDE_FINE),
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
