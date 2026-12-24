# iOS

`engine/` is the Stremflix-rs library (addons, database, torrents, progress) without the desktop app, as a static library with a C interface: [`stremflix.h`](engine/include/stremflix.h). A call is a method name and JSON parameters, listed in `Request` in [`src/lib.rs`](engine/src/lib.rs); the answer arrives in a callback.

```sh
cargo test -p stremflix-ios                                            # any OS, no libmpv needed
cargo build -p stremflix-ios --release --target aarch64-apple-ios      # needs a Mac with Xcode
```

The `iOS engine` workflow builds `StremflixEngine.xcframework` on GitHub, so no Mac is needed.

The app itself (SwiftUI, with mpv for playback) is not written yet. Known limits:

- iOS suspends an app in the background, which stops its torrents and downloads.
- YouTube streams are left out: they need yt-dlp, a separate program.
- Account sync, downloads and casting are in the library but have no methods here yet.
