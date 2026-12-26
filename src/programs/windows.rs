//! What installs programs on Windows for all that use them: winget, which
//! comes with it.

pub fn install_command(program: &str) -> Option<String> {
    let package = match program {
        "ffmpeg" => "Gyan.FFmpeg",
        "yt-dlp" => "yt-dlp.yt-dlp",
        "GitHub CLI" => "GitHub.cli",
        _ => return None,
    };
    Some(format!("winget install {package}"))
}
