# Sabiko

<img src="packaging/icons/sabiko-128.png" alt="" width="96" align="right">

[Aniko](https://github.com/v0-0x/Aniko) rebuilt as one native Rust program: no Electron, no web page
and no server behind it. The interface is drawn with OpenGL
([egui](https://github.com/emilk/egui)), and mpv plays videos inside the same window.

**This is a very early beta.** It does the everyday things and leaves out a lot of Aniko (see
[below](#not-here-yet)). The name is 錆 (*sabi*, rust) with Aniko's *-ko*; the orange cog is there so
you can tell the two apart.

## What it does

- **Library**: finds the files in your folders, works out the anime and episode from their names,
  and matches them on AniList. What it can't place, you match by hand.
- **AniList**: your lists, progress and scores. Without an account they're kept on this computer.
- **Player**: mpv in the window, full or small in the corner. It resumes where you stopped, remembers
  audio and subtitles for each anime, skips openings and endings, and updates your progress.
- **Watching online** with [ani-cli](https://github.com/pystardust/ani-cli), subtitled or dubbed.
- **Home, search, discover and schedule**, in the look of Aniko's current version, with nine themes.

On its first start it copies your folders, matches, history, lists and login from Aniko if that's on
the same computer. Aniko's own data is only read, so you can use both; they don't stay in sync
unless you're logged in to AniList.

## Install

It needs mpv with its library `libmpv.so.2` (tried with mpv 0.37), and ani-cli to watch online.

On Arch, from a checkout of this repository:

```bash
cd packaging/arch && makepkg -si
```

Anywhere else, with [Rust](https://rustup.rs) 1.95 or newer:

```bash
cargo build --release
```

The program is then `target/release/sabiko`. Only Linux has been tried.

## Keys

| Anywhere | |
| --- | --- |
| `Ctrl+K` | Search |
| `Alt+←`, mouse back | Back |

| In the player | |
| --- | --- |
| `Space`, `K` | Play or pause |
| `←` `→`, `J` `L` | 5 or 10 seconds back or forward |
| `↑` `↓`, wheel, `M` | Volume, mute |
| `N`, `B` | Next or previous episode |
| `S` | Skip the opening or ending |
| `[` `]` | Speed |
| `Z` `X` | Subtitles earlier or later |
| `,` `.` | One frame back or forward |
| `F`, `P` | Fullscreen, small player |
| `Q`, `Esc` | Close |

## Not here yet

Torrents and automatic downloads, extensions, manga, sharing a library (network, web and Android
apps), downloading episodes, playlists, statistics, notifications, offline mode, parental controls,
Discord status, holiday themes, updates from inside the app, and previews on the seek bar.

## The code

| | |
| --- | --- |
| `src/ui` | The window: pages, cards, player controls, themes |
| `src/views.rs` | What pages show, put together from everything below |
| `src/backend.rs`, `src/jobs.rs` | What the interface asks for, done on worker threads |
| `src/anilist` | AniList's API, lists and progress, with a cache |
| `src/library` | Scanning folders, reading file names, matching |
| `src/anicli` | Running ani-cli and reading its menus |
| `src/player` | libmpv, drawing its video, tracks, progress |
| `src/db.rs`, `src/import.rs` | SQLite, and copying from Aniko |

```bash
cargo test
```

```bash
cargo clippy --all-targets -- -D warnings
```

`SABIKO_DATA_DIR` keeps its data somewhere else than `~/.local/share/sabiko`. `SABIKO_MPV_OPTIONS`
passes options to mpv (`scale=bilinear,hwdec=no`), to find out what's wrong with a picture.

## Licence

[GPL-3.0-or-later](LICENSE), like Aniko. The fonts in `assets/fonts` have their own licences next to
them.
