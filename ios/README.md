# iOS app

An iPhone app (iOS 16+) on the Stremflix-rs library: install addons, browse, search, and play their HTTP and torrent streams, with Continue Watching.

- `engine/`: the library without the desktop app (addons, database, torrents, progress), as a static library with a C interface: [`stremflix.h`](engine/include/stremflix.h). A call is a method name and JSON parameters, listed in `Request` in [`src/lib.rs`](engine/src/lib.rs).
- `App/`: the SwiftUI app. mpv ([MPVKit](https://github.com/mpvkit/MPVKit)) plays the video.
- `UITests/`: installs the test addon in the simulator and plays its streams.
- `vendor/`: a dependency patched to compile on iOS.

## Build

The `iOS` workflow builds `Stremflix.ipa` on GitHub, so no Mac is needed. It is unsigned: install it with a sideloading tool such as TrollStore or AltStore.

On a Mac with Xcode 16, Rust and `brew install xcodegen`:

```sh
rustup target add aarch64-apple-ios aarch64-apple-ios-sim
ios/build-engine.sh
cd ios && xcodegen && open Stremflix.xcodeproj
```

`cargo test -p stremflix-ios` tests the engine on any OS.

## Limits

- iOS suspends an app in the background, which stops its torrents.
- YouTube streams are left out: they need yt-dlp, a separate program.
- Account sync, downloads, casting and addon subtitles are in the library but not in the app yet.
