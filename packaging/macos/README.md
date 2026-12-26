# Sabiko for macOS

For macOS 13 Ventura or newer, on Apple silicon and Intel Macs: one app for
both, with its player inside.

## Install

1. Download the newest `Sabiko-…-macos-universal.dmg` from the
   [releases](https://github.com/v0-0x/anikorust/releases) (their tags start
   with `macos-v`).
2. Open it and drag **Sabiko** onto **Applications**.
3. Open Sabiko from there.

Apple hasn't checked Sabiko, which takes a paid developer account, so macOS
stops it the first time:

- **macOS 15 Sequoia and newer:** click **Done**, then go to **System Settings
  › Privacy & Security**, scroll down to the message about Sabiko and click
  **Open Anyway**.
- **macOS 13 and 14:** Control-click Sabiko in Applications, choose **Open**,
  then **Open** again.

Or, once, in Terminal: `xattr -dr com.apple.quarantine /Applications/Sabiko.app`

## What's different on a Mac

- Closing the window leaves Sabiko running, if it's to keep running in the
  settings. Click it in the Dock to bring the window back; Command-Q quits it.
- Shortcuts have Command where other systems have Ctrl. Command-[ and
  Command-] go back and forward, and Command-, opens the settings.
- Videos can be opened with Sabiko from the Finder.
- Programs installed with Homebrew are found, also when Sabiko is opened from
  the Dock. ffmpeg, yt-dlp, ani-cli and the GitHub CLI can be installed from
  the settings instead: ready-made ones, without Homebrew or a password.

## Where it keeps its files

| What | Where |
|---|---|
| Settings, lists, artwork and extensions | `~/Library/Application Support/Sabiko` |
| Programs it installed | `~/Library/Application Support/Sabiko/bin` |
| What it can make again | `~/Library/Caches/Sabiko` |
| Start at login | `~/Library/LaunchAgents/app.sabiko.desktop.login.plist` |

Aniko's data is found in `~/Library/Application Support/Aniko`.

## Updates

Sabiko finds newer versions by itself, and puts them in its own place: it has
to be in a folder you can write to, like Applications, not on the disk image.
If macOS says that Sabiko was prevented from modifying apps, allow it in
**System Settings › Privacy & Security › App Management**.

## Build it

With Rust, `nasm` and Xcode's command line tools:

```sh
packaging/macos/libmpv.sh libmpv
cargo build --release
packaging/macos/app.sh 0.1.0 libmpv/libmpv.2.dylib . target/release/sabiko
```

`libmpv.sh` makes one libmpv for both kinds of Mac of
[MPVKit](https://github.com/mpvkit/MPVKit)'s static libraries, which
`libmpv.txt` lists with their versions, licenses and checksums. It uses none of
those that only GPL programs may have.

`.github/workflows/macos.yml` does all of this on GitHub, and tries the app.
