//! Through a LaunchAgent of the user's, which macOS lists among the login
//! items in its settings.

use std::env;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use crate::desktop::IN_BACKGROUND;
use crate::paths;
use crate::util::macos;

const NAME: &str = "app.sabiko.desktop.login";

fn file() -> PathBuf {
    let agents = paths::home().join("Library/LaunchAgents");
    agents.join(format!("{NAME}.plist"))
}

/// Only for this copy of Sabiko: another one's doesn't start it.
pub fn is_on() -> bool {
    let program = env::current_exe().map(|program| describe(&program));
    program.is_ok_and(|program| fs::read_to_string(file()).is_ok_and(|known| known == program))
}

pub fn set(on: bool) -> io::Result<()> {
    let file = file();
    if !on {
        return match fs::remove_file(file) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let program = env::current_exe()?;
    macos::check_place(&program).map_err(io::Error::other)?;
    if let Some(agents) = file.parent() {
        fs::create_dir_all(agents)?;
    }
    // It's read at the next login.
    fs::write(file, describe(&program))
}

fn describe(program: &Path) -> String {
    let program = program.to_string_lossy();
    let program = program.replace('&', "&amp;").replace('<', "&lt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
	<key>Label</key>
	<string>{NAME}</string>
	<key>AssociatedBundleIdentifiers</key>
	<string>{}</string>
	<key>ProgramArguments</key>
	<array>
		<string>{program}</string>
		<string>{IN_BACKGROUND}</string>
	</array>
	<key>ProcessType</key>
	<string>Interactive</string>
	<key>RunAtLoad</key>
	<true/>
</dict>
</plist>
"#,
        macos::BUNDLE_ID
    )
}

#[cfg(test)]
mod tests {
    use std::process::Command;

    use super::*;

    #[test]
    fn macos_can_read_it() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.plist");
        fs::write(&file, describe(Path::new("/A & <B>/sabiko"))).unwrap();
        let read = Command::new("/usr/libexec/PlistBuddy")
            .args(["-c", "Print :ProgramArguments:0"])
            .arg(&file)
            .output()
            .unwrap();
        assert_eq!(read.stdout, b"/A & <B>/sabiko\n");
    }
}
