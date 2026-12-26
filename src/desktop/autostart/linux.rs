//! A file in the desktop's autostart folder.

use std::path::{Path, PathBuf};
use std::{env, fs, io};

use crate::desktop::IN_BACKGROUND;
use crate::paths;

fn file() -> PathBuf {
    let config = env::var_os("XDG_CONFIG_HOME").filter(|dir| !dir.is_empty());
    config
        .map_or_else(|| paths::home().join(".config"), PathBuf::from)
        .join("autostart/sabiko.desktop")
}

pub fn is_on() -> bool {
    file().is_file()
}

pub fn set(on: bool) -> io::Result<()> {
    let file = file();
    if !on {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(dir) = file.parent() {
        fs::create_dir_all(dir)?;
    }
    let program = env::current_exe()?;
    fs::write(file, entry(&program))
}

fn entry(program: &Path) -> String {
    let program = program.to_string_lossy();
    // What a desktop file's quoted words need, for its strings and the command.
    let mut quoted = String::new();
    for c in program.chars() {
        match c {
            '"' | '`' | '$' => quoted.extend(["\\\\", c.encode_utf8(&mut [0; 4])]),
            '\\' => quoted.push_str(r"\\\\"),
            '%' => quoted.push_str("%%"),
            c => quoted.push(c),
        }
    }
    [
        "[Desktop Entry]",
        "Type=Application",
        "Name=Sabiko",
        "Comment=Sabiko in the background",
        &format!("Exec=\"{quoted}\" {IN_BACKGROUND}"),
        "Icon=sabiko",
        "Terminal=false",
        "X-GNOME-Autostart-enabled=true",
        "",
    ]
    .join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quotes_the_program() {
        let entry = entry(Path::new("/opt/100% me/$a/sabiko"));
        let line = r#"Exec="/opt/100%% me/\\$a/sabiko" --background"#;
        assert!(entry.lines().any(|l| l == line), "{entry}");
    }
}
