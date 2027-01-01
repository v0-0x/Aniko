# Aniko for macOS

For macOS 13 Ventura or newer, on Apple silicon and Intel Macs: one app for
both, with its player inside.

## Install

1. Download the newest `Aniko-…-macos-universal.dmg` from the
   [releases](https://github.com/v0-0x/Aniko/releases) (their tags start
   with `macos-v`).
2. Open it and drag **Aniko** onto **Applications**.
3. Open Aniko from there.

Apple hasn't checked Aniko, which takes a paid developer account, so macOS
stops it the first time:

- **macOS 15 Sequoia and newer:** click **Done**, then go to **System Settings
  › Privacy & Security**, scroll down to the message about Aniko and click
  **Open Anyway**.
- **macOS 13 and 14:** Control-click Aniko in Applications, choose **Open**,
  then **Open** again.

Or, once, in Terminal: `xattr -dr com.apple.quarantine /Applications/Aniko.app`

## What's different on a Mac

- Closing the window leaves Aniko running, if it's to keep running in the
  settings. Click it in the Dock to bring the window back; Command-Q quits it.
- Shortcuts have Command where other systems have Ctrl. Command-[ and
  Command-] go back and forward, and Command-, opens the settings.
- Videos can be opened with Aniko from the Finder.
- Programs installed with Homebrew are found, also when Aniko is opened from
  the Dock. ffmpeg, yt-dlp, ani-cli and the GitHub CLI can be installed from
  the settings instead: ready-made ones, without Homebrew or a password.

## Where it keeps its files

| What | Where |
|---|---|
| Settings, lists, artwork and extensions | `~/Library/Application Support/Sabiko` |
| Programs it installed | `~/Library/Application Support/Sabiko/bin` |
| Start at login | `~/Library/LaunchAgents/app.kumo.desktop.login.plist` |

Aniko's data is found in `~/Library/Application Support/Sabiko`.

## Updates

Aniko finds newer versions by itself, and puts them in its own place: it has
to be in a folder you can write to, like Applications, not on the disk image.
If macOS says that Aniko was prevented from modifying apps, allow it in
**System Settings › Privacy & Security › App Management**.

## Build it

With Rust, `nasm` and Xcode's command line tools:

```sh
packaging/macos/libmpv.sh libmpv
cargo build --release
packaging/macos/app.sh 3.0.0 libmpv/libmpv.2.dylib . target/release/aniko
```

`libmpv.sh` makes one libmpv for both kinds of Mac of
[MPVKit](https://github.com/mpvkit/MPVKit)'s static libraries, which
`libmpv.txt` lists with their versions, licenses and checksums. It uses none of
those that only GPL programs may have.

`.github/workflows/macos.yml` does all of this on GitHub, and tries the app.
