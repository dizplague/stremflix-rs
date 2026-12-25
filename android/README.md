# Stremflix on Android TV and Google TV

The same Rust program as on the desktop, started by `android_main` in `src/main.rs` inside a small Java activity (`TvActivity`). `src/tv.rs` is the bridge between the two, and `src/app/tv.rs` moves the focus with a remote.

## Get the APK

`.github/workflows/android.yml` builds it on every push to `android-tv`: open the run under Actions and download `stremflix-tv`. It holds two files:

- `stremflix-tv-arm32.apk`: works on most TVs and boxes. Many run 32-bit Android even on a 64-bit chip.
- `stremflix-tv-arm64.apk`: for the ones that run 64-bit Android. A TV that can't use it says the app isn't compatible.

It needs Android 8 or later. The APKs are signed with `app/tv.keystore`, whose password is public, so that a new build installs over the old one. Make your own key before giving the app to others.

## Remote

| Key | Does |
|---|---|
| Arrows | Move. Right on a source or episode goes to its Download or Mark watched button |
| OK | Open or press. In a text field: opens the keyboard. While playing: Skip intro when offered, else pause |
| Back | Close the menu, go back, then leave the app from Home |
| Left / Right while playing | Skip 10 s (Settings) |
| Up / Down while playing | Go to the controls: audio, subtitles, speed |

`stremio://` and magnet links open the app. Trailers open in the YouTube app.

## Differences from the desktop

- No separate player window, mini player, tray, self-update, new-episode notifications, or external player.
- A Continue Watching card resumes at once; removing one isn't possible with a remote.
- Video is decoded by the TV's chip (MediaCodec) and goes straight to the screen: mpv's `mediacodec_embed` output
  writes each frame into an Android surface under the app's (translucent) window, and the display hardware shows it.
  Frames never pass through OpenGL, which a TV chip can't do fast enough for 1080p and up while the UI is drawn too.
  Subtitles are drawn by the app as plain text there (mpv can't draw on that surface), and picture tuning (shaders,
  zoom) doesn't apply. Turning hardware decoding off plays through OpenGL as on the desktop.
- Torrents are stored in the app's own folder while they play, so the TV needs free space for them.

## Build it yourself

With Rust, the Android SDK and NDK, `cargo-ndk` and Gradle 8.14 (Java 17):

```sh
rustup target add armv7-linux-androideabi aarch64-linux-android
cargo ndk -t armeabi-v7a -t arm64-v8a -P 26 build --release -p stremflix-rs --example stremflix_tv --features android
for a in armeabi-v7a:armv7-linux-androideabi arm64-v8a:aarch64-linux-android; do
  mkdir -p android/app/build/rust/${a%%:*} && cp target/${a##*:}/release/examples/libstremflix_tv.so android/app/build/rust/${a%%:*}/
done
cd android && gradle :app:assembleRelease
```

To try the remote's navigation on a computer: `STREMFLIX_RS_TV=1 cargo run`, then arrows, Enter and Escape.
