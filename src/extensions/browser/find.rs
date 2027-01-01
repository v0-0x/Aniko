//! Finding a browser of Chrome's kind that's installed.

use std::path::PathBuf;

use crate::util::process::find_program;

/// The first there is, those that are most like Chrome first.
pub fn installed() -> Option<PathBuf> {
    if cfg!(windows) {
        on_windows()
    } else if cfg!(target_os = "macos") {
        on_macos()
    } else {
        const NAMES: [&str; 9] = [
            "google-chrome-stable",
            "google-chrome",
            "chromium",
            "chromium-browser",
            "brave-browser",
            "brave",
            "microsoft-edge-stable",
            "microsoft-edge",
            "vivaldi-stable",
        ];
        NAMES.into_iter().find_map(find_program)
    }
}

fn on_windows() -> Option<PathBuf> {
    const PROGRAMS: [&str; 4] = [
        r"Google\Chrome\Application\chrome.exe",
        r"Chromium\Application\chrome.exe",
        r"BraveSoftware\Brave-Browser\Application\brave.exe",
        r"Microsoft\Edge\Application\msedge.exe",
    ];
    let folders = ["ProgramFiles", "ProgramFiles(x86)", "LocalAppData"];
    let folders = folders.into_iter().filter_map(std::env::var_os);
    first(folders.map(PathBuf::from).collect(), &PROGRAMS)
}

fn on_macos() -> Option<PathBuf> {
    const PROGRAMS: [&str; 5] = [
        "Google Chrome.app/Contents/MacOS/Google Chrome",
        "Chromium.app/Contents/MacOS/Chromium",
        "Brave Browser.app/Contents/MacOS/Brave Browser",
        "Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        "Vivaldi.app/Contents/MacOS/Vivaldi",
    ];
    let folders = vec![
        PathBuf::from("/Applications"),
        crate::paths::home().join("Applications"),
    ];
    first(folders, &PROGRAMS)
}

fn first(folders: Vec<PathBuf>, programs: &[&str]) -> Option<PathBuf> {
    let paths = programs
        .iter()
        .flat_map(|program| folders.iter().map(move |folder| folder.join(program)));
    paths.into_iter().find(|path| path.is_file())
}
