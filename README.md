# Sabiko

<img src="packaging/icons/sabiko-128.png" alt="" width="96" align="right">

[Aniko](https://github.com/v0-0x/Aniko) rebuilt as one native Rust program: no Electron, no web page
and no server behind it. The interface is drawn with OpenGL
([egui](https://github.com/emilk/egui)), and mpv plays videos inside the same window.

**This is an early beta.** It has nearly everything Aniko 3.0.69 does on a desktop (see
[what it hasn't](#not-here)). The name is 錆 (*sabi*, rust) with Aniko's *-ko*; the orange cog is
there so you can tell the two apart.

## What it does

- **Library**: finds the files in your folders, works out the anime and episode from their names,
  and matches them on AniList. What it can't place, you match by hand. **Clean up** finds watched
  episodes and second copies, and keeps what you delete for 30 days.
- **AniList**: your lists, progress and scores. Without an account they're kept on this computer.
- **Player**: mpv in the window, full or small in the corner. It resumes where you stopped, remembers
  audio and subtitles for each anime, skips openings and endings, shows previews on the seek bar, and
  updates your progress.
- **Watching online** with [ani-cli](https://github.com/pystardust/ani-cli) or Aniko's extensions,
  subtitled or dubbed.
- **Torrents**: search Nyaa, AnimeTosho and extensions, stream one while it downloads, or hand it to
  qBittorrent or Transmission. The auto-downloader gets new episodes of what you follow.
- **Downloads** of episodes and chapters, kept in a queue that goes on after a restart.
- **Manga**: extensions, downloads, and a reader with single pages, spreads and a long strip.
- **Playlists, watch order, statistics, a year in review**, notifications, Discord status, backups,
  offline mode.
- **Home, search, discover and schedule**, in the look of Aniko's current version, with nine themes
  and one for each holiday.

On its first start it copies your folders, matches, history, lists and login from Aniko if that's on
the same computer. Aniko's own data is only read, so you can use both; they don't stay in sync
unless you're logged in to AniList.

## Install

It needs mpv with its library `libmpv.so.2` (tried with mpv 0.37). ani-cli, qBittorrent, Transmission
and ffmpeg are used when they're there.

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
| `Ctrl+K` | Quick search |
| `Alt+←`, mouse back | Back |

| In the player | |
| --- | --- |
| `Space`, `K` | Play or pause |
| `←` `→`, `J` `L` | 5 or 10 seconds back or forward |
| `↑` `↓`, wheel, `M` | Volume, mute |
| `N`, `B` | Next or previous episode |
| `S`, `Shift+S` | Skip the opening or ending, take a screenshot |
| `[` `]` | Speed |
| `Z` `X` | Subtitles earlier or later |
| `,` `.` | One frame back or forward |
| `F`, `P`, `I` | Fullscreen, small player, facts about the video |
| `Q`, `Esc` | Close |

| In the manga reader | |
| --- | --- |
| `←` `→`, `Space`, `Page Up`, `Page Down` | Turn the page |
| `+` `-` `0` | Size |
| `F`, `Esc` | Fullscreen, back |

## Not here

- Sharing: Aniko's server, its web and Android apps, the hub, other devices, and the parental
  controls set through them.
- Extensions of the kinds *plugin* and *custom source*, and those that need a browser. Some sites
  only answer Chrome, whose connections Aniko imitates and Sabiko doesn't.
- Manga pages in AVIF.
- The AniList profile page, changing the source inside the player, updates from inside the app, a
  tray icon, and starting with the computer.

## The code

| | |
| --- | --- |
| `src/ui` | The window: pages, cards, player controls, themes |
| `src/views.rs` | What pages show, put together from everything below |
| `src/backend.rs`, `src/jobs.rs` | What the interface asks for, done on worker threads |
| `src/anilist` | AniList's API, lists and progress, with a cache |
| `src/library` | Scanning folders, reading file names, matching |
| `src/anicli` | Running ani-cli and reading its menus |
| `src/extensions` | Aniko's extensions, run with QuickJS, and their marketplace |
| `src/torrents` | Searching, streaming, torrent clients, the auto-downloader |
| `src/downloads` | The queue of episodes, and fetching them |
| `src/manga` | Chapters, pages, downloads |
| `src/player` | libmpv, drawing its video, tracks, progress |
| `src/db.rs`, `src/import.rs`, `src/backup.rs` | SQLite, copying from Aniko, backups |
| the other files in `src` | One feature each, named after it |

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
