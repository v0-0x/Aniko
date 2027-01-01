# Aniko

<img src="packaging/icons/aniko-128.png" alt="" width="96" align="right">

An anime app for Linux, Windows, macOS and Android: your AniList, your own library, watching online,
torrents and manga. It's one native program in Rust: the interface is drawn with OpenGL
([egui](https://github.com/emilk/egui)), and mpv plays videos inside the same window.

<img src="docs/screenshots/home.jpg" width="49%" alt="The Home page"> <img src="docs/screenshots/anime.jpg" width="49%" alt="An anime's page">
<img src="docs/screenshots/player.jpg" width="49%" alt="The player"> <img src="docs/screenshots/manga.jpg" width="49%" alt="The manga reader with two pages side by side">

<sub>The shows and the manga in these pictures are made up.</sub>

[Install it](#install) on Linux, Windows, macOS, or Android phones, tablets and TVs.

## What it does

- **Library**: finds the files in your folders, works out the anime and episode from their names, and
  matches them on AniList. It only reads folders that changed, notices drives that come back, and
  files you move or rename keep their match. Its tools fix what's matched wrong, find missing
  episodes, and clean up: what you delete is kept for 30 days.
- **AniList**: your lists, progress, scores, profile and activity. Without an account they're kept on
  this computer.
- **Player**: mpv in the window, in the corner, or in a small window on top of the others. It resumes
  where you stopped, remembers audio and subtitles for each anime, skips openings and endings, has
  chapters and pictures on the seek bar, finds subtitles for episodes without any, and updates your
  progress. mpv can also have its own window.
- **Watching online** with [ani-cli](https://github.com/pystardust/ani-cli), the sources built in
  (Aniko's own, KickAssAnime, AniPM, Anikoto, MKissa, Reanime) or extensions, subtitled or
  dubbed. When a stream breaks, the next one goes on from there.
- **Torrents**: search Nyaa, AnimeTosho and extensions, stream one while it downloads, or hand it to
  qBittorrent or Transmission. The auto-downloader gets new episodes of what you follow, replaces
  those their group fixed, and gets finished shows as a whole season.
- **Downloads** of episodes and chapters. They go on where they were cut off, also after a restart,
  and can be paused.
- **Manga** from MangaBats, MangaFreak and extensions, with downloads, and a reader with single
  pages, spreads and a long strip.
- **Extensions and plugins** from the marketplace, with permissions you grant. Some need Chrome
  or Chromium.
- **Sharing** with the Anikos on your other computers and TVs: libraries, downloads,
  uploads and torrents, with history, lists and playlists in step. Each device gets only what you
  turn on, with parental controls if you want them.
- **On Android**, episodes from your computer's library can be saved on the phone, tablet or TV and
  watched without a connection (Android 7 or newer).
- **Playlists, watch order, statistics, a year in review**, notifications, Discord status, media
  keys, a tray icon, backups it makes by itself, offline mode, and updates from inside.
- **Home, search, discover and schedule**, with eight themes, any accent color, and a look for
  each of six holidays.

### From an Aniko before 3.0.70

Aniko ran in Electron until then. Older copies find this one as any update, and it copies what they
have when it first starts: folders, matches, history, lists, login, settings, extensions, and the
devices you share with. What they kept is only read, and stays where it was.

On Arch Linux the old one builds the update itself, which needs other programs than before:

```bash
sudo pacman -S --needed base-devel cargo clang cmake nasm
```

It can't be opened in a browser any more, and `aniko-server` is gone. For a computer that's always on
there's [mediaserver](https://github.com/v0-0x/mediaserver), which shares with this Aniko as before.

## Install

The [releases](https://github.com/v0-0x/Aniko/releases) have a file for each system. Aniko finds
newer ones by itself: the betas too, if that's on in **Settings › Updates & about**.

| | |
| --- | --- |
| **Windows** 10, 11 | `Aniko-Setup-…-windows-x64.exe`, or the portable zip. It isn't signed: click **More info**, then **Run anyway**. |
| **macOS** 13 or newer | `Aniko-…-macos-universal.dmg`. Apple hasn't checked it: see [how to open it](packaging/macos/README.md#install). |
| **Android**, Android TV, Fire TV | The `.apk`: see [the app's page](android/README.md). |
| **Arch Linux** | `aniko-…-x86_64.pkg.tar.zst`: `sudo pacman -U` and the file. Or build and install it from a checkout: `./packaging/arch/build.sh` |

On Linux it needs mpv with its library `libmpv.so.2` (tried with mpv 0.37); on the others that's
inside. ani-cli, ffmpeg, yt-dlp, qBittorrent and Transmission are used when they're there, and
Windows and macOS can get the first three from Aniko's settings.

To build it, you need [Rust](https://rustup.rs) 1.98 or newer, a C++ compiler, clang, CMake and NASM:

```bash
cargo build --release
```

The program is then `target/release/aniko`.

## Keys

| Anywhere | |
| --- | --- |
| `Ctrl+K` | Quick search |
| `Alt+←`, `Alt+→`, a mouse's side buttons | Back, forward |
| `Ctrl+,` | Settings |
| `Ctrl` and `+` `-` `0` or the wheel | Size of everything |
| `←` `→` `↑` `↓`, `Enter` | From poster to poster, open one |
| `F11` | Full screen |

On a Mac it's `Command` instead of `Ctrl`, and `Command+[` and `Command+]` go back and forward.

| In the player | |
| --- | --- |
| `Space`, `K` | Play or pause |
| `←` `→`, `J` `L` | 5 or 10 seconds back or forward |
| `↑` `↓`, wheel, `M` | Volume, mute |
| `N`, `B`, `E` | Next or previous episode, all of them |
| `0` to `9` | That far into the video |
| `S`, `Shift+S` | Skip the opening or ending, take a screenshot |
| `[` `]` | Speed |
| `C`, `Z` `X` | Subtitles on or off, earlier or later |
| `,` `.` | One frame back or forward |
| `F`, `P`, `I` | Full screen, a small window on top, facts about the video |
| `Q`, `Esc` | Close |

| In the manga reader | |
| --- | --- |
| `←` `→`, `Space`, `Page Up`, `Page Down` | Turn the page |
| `+` `-` `0` | Size |
| `F`, `Esc` | Full screen, back |

## Not here

- Being a home server: that's [mediaserver](https://github.com/v0-0x/mediaserver).
- Plugins that change Seanime's own pages have nothing to change here. Custom sources are only
  listed.
- On Linux, installing missing programs: the settings show the commands.
- On Android, torrents and ani-cli: the app plays what your computers share, and they do the rest.

## The code

| | |
| --- | --- |
| `src/ui` | The window: pages, cards, player controls, themes |
| `src/views.rs` | What pages show, put together from everything below |
| `src/backend.rs`, `src/jobs.rs` | What the interface asks for, done on worker threads |
| `src/anilist` | AniList's API, lists and progress, with a cache |
| `src/library` | Scanning folders, reading file names, matching |
| `src/anicli` | Running ani-cli and reading its menus |
| `src/extensions` | Extensions, run with QuickJS, and their marketplace |
| `src/sources` | The sites Aniko watches and reads from by itself |
| `src/torrents` | Searching, streaming, torrent clients, the auto-downloader |
| `src/downloads` | The queue of episodes, and fetching them |
| `src/manga` | Chapters, pages, downloads |
| `src/player` | libmpv, drawing its video, tracks, progress |
| `src/server` | What your other devices ask for, the page of the Android app, and converting videos |
| `src/share` | Finding other computers, proving who asks, and what they get |
| `src/desktop`, `src/programs`, `src/updates` | Tray, login, notifications, installing programs and updates, with a file for each system |
| `src/db.rs`, `src/import.rs`, `src/backup.rs` | SQLite, copying from the Electron Aniko, backups |
| the other files in `src` | One feature each, named after it |

```bash
cargo test
```

```bash
cargo clippy --all-targets -- -D warnings
```

`packaging` has what makes the app for each system. GitHub does it for commits with `[build]` in their
message (or `[build arch]`, `[build windows]`, `[build macos]`, `[build android]` for one of them), and publishes a
beta for those with `[release]`, or a version for everyone if `[stable]` is there too.

`SABIKO_DATA_DIR` keeps its data somewhere else than `~/.local/share/sabiko`, `%APPDATA%\Sabiko` or
`~/Library/Application Support/Sabiko`. Sabiko was this program's name until it took the Electron
one's place. `ANIKO_MPV_OPTIONS` passes
options to mpv (`scale=bilinear,hwdec=no`), to find out what's wrong with a picture.

## Licence

[GPL-3.0-or-later](LICENSE). The fonts in `assets/fonts` have their own licences next to
them.
