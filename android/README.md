# Aniko for Android

For TVs (Fire TV, Android TV and Google TV), phones and tablets with Android
5.1 or newer. It mainly plays what your computers at home share.

## Install

1. Download the newest `Aniko-…-android.apk` from the
   [releases](https://github.com/v0-0x/Aniko/releases) (their tags start
   with `android-v`) on the device, and open it.
2. Android asks whether the browser may install apps: allow it.
3. On your computers, turn on **Settings › Devices › Library sharing**. Aniko
   on the device finds them by itself; say there what it gets.

On a Fire TV, the *Downloader* app from its store opens the file's address.
Allow it to install apps in **Settings › My Fire TV › Developer options ›
Install unknown apps**.

Aniko says when there's a newer version and installs it: Android asks first.

## With a remote

| Button | What it does |
|---|---|
| Arrows, OK | Go to something, and choose it |
| Back | Closes what's open, goes back, or leaves Aniko |
| Menu | What can be done with something |
| Play, pause, stop | The same for the video |
| Rewind, fast forward | 10 seconds; hold them for more |
| Next, previous | The other episodes |

**Settings › Appearance** has how large everything is on the TV.

## How it works

The app starts the same program as on a computer, without its window (`aniko
serve`), and shows the page that serves. Android only lets apps run programs
that come as libraries, so it's in there as `libaniko.so`.

- `java/app/kumo/MainActivity.java`: the screen, and the remote's buttons.
- `Program.java` starts the program, which ends with the app. Only the app
  knows the key that the program answers to: every app on a device can reach
  it. `Trouble.java` finds out why it ended.
- `PageView.java`: the page, and what it may ask of the app (`AnikoApp`, used
  by `src/server/page/shell.js` and `native.js`).
- `Video.java`: mpv, which plays videos behind the page: every format, sound
  track and styled subtitle, without another computer converting them. It
  needs Android 7; before that the page plays what the browser can.
- `Saving.java` keeps the app going while episodes are saved on the device
  (`src/saved`), also with the screen off, and shows how far that is.
- `Installer.java`: hands an update to Android.

Torrents aren't downloaded on the device: the computer chosen under **Settings
› Devices › Downloads go to** plays them for it.

## Build it

With Rust, a JDK, the Android SDK and its NDK 28:

```sh
rustup target add aarch64-linux-android
export ANDROID_NDK_HOME=$ANDROID_HOME/ndk/28.2.13676358
packaging/android/cargo.sh arm64-v8a build --release
mkdir -p programs/arm64-v8a
cp target/aarch64-linux-android/release/aniko-android programs/arm64-v8a/libaniko.so
KEYSTORE=key.p12 KEYSTORE_PASSWORD=… KEY_ALIAS=… KEY_PASSWORD=… \
  packaging/android/build-apk.sh programs 3.0.1 1 Aniko.apk
```

The app has as many kinds of devices as `programs` has folders:
`armeabi-v7a` (`armv7-linux-androideabi`) is what most Fire TV sticks need.
`.github/workflows/android.yml` does all of this on GitHub, and tries the app
in an emulator.

## The key it's signed with

Android only takes an update that's signed with the same key, or one that took
its place. Aniko's first key, `packaging/android/kumo.jks`, is public. It only
says that Aniko's own key took its place, and signs for Android 8 and older,
which can't be told. That key is made once, on your own computer:

```sh
packaging/android/new-signing-key.sh
```

It's kept in `~/.local/share/kumo-android-key`: keep a copy of that folder,
as without it everyone has to uninstall Aniko to get a new version. The
script also puts the key into the repository's secrets, or says what to paste
where: `ANDROID_KEYSTORE_BASE64`, `ANDROID_KEYSTORE_PASSWORD`,
`ANDROID_KEY_ALIAS` and `ANDROID_KEY_PASSWORD`. Nothing is published without
them. The key itself never belongs in the repository.
