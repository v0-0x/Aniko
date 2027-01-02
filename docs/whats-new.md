## What's new in Aniko 4.0

**Aniko was written again from the ground up.** It used to be a web page in a browser of its own (Electron) with a server behind it. Now it's one native program in Rust that draws its own window and plays videos right in it. It looks like the Aniko you know and is a much smaller download: the Windows setup went from 108 to 47 MB, the Mac app from 252 to 64 MB.

**Everything comes along.** When it first starts, it copies your folders, matches, history, lists, login, settings, extensions and paired devices. What the old one kept is only read and stays where it was.

### Watching and reading
- **More to watch from.** ani-cli stays what Aniko uses first. Next to it there are now six sources built in (Aniko's own, KickAssAnime, AniPM, Anikoto, MKissa and Reanime), and MangaBats and MangaFreak for manga. Your extensions work as before.
- **Subtitles for episodes without any.** "Find subtitles…" in the player lists what releases on AnimeTosho have, and which of them fit your video.
- **Episodes on your phone.** The Android app saves episodes from your computer's library and plays them without a connection (Android 7 or newer).

### Library and downloads
- **Easier on your drive.** Aniko only reads folders where something changed, not the whole library at each start.
- **Move and rename freely.** Files and folders keep their match, and the library catches up when a drive is back.
- **Downloads go on where they stopped**, also after a restart, and can be paused.
- **A smarter auto-downloader.** When a group fixes an episode, the new one takes its place. Finished shows can come as one torrent.

### And
- **Backups by themselves**, every week, with the last eight kept. Your logins aren't in them.
- **Arrow keys** go from poster to poster on every page, and Enter opens one.

### What's gone
- Aniko can't be opened in a browser any more, and `aniko-server` is gone. For a computer that's always on there's [mediaserver](https://github.com/v0-0x/mediaserver), which shares with this Aniko as before.

### Updating
Older copies find 4.0 by themselves. Something's off? Say so in the [issues](https://github.com/v0-0x/Aniko/issues).
