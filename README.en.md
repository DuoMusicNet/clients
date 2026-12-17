# DuoMusic Clients

[Español](README.md) · [Server](https://github.com/DuoMusicNet/server) · [Web player](https://web.duomusic.net/) · [API](https://duomusic.net/desarrolladores)

Native clients for personal music servers. Pair a DuoMusic account in the browser or connect directly to your server's HTTPS origin using a local account. Connect and Jam share playback state. Community playlists resolve against each listener's authorized libraries.

| Source | Getting started |
| --- | --- |
| [Android](android) | JDK 17 and Android SDK 35. Run `./gradlew testDebugUnitTest assembleDebug` from `android`. |
| [iOS and CarPlay](ios) | Xcode 26 and XcodeGen. Run `xcodegen generate` from `ios`. |
| [Desktop](desktop) | Rust 1.98. Run `cargo run --release --locked` from `desktop`. |
| [Public site](site) | From the root, run `python3 scripts/preview.py` and open `http://127.0.0.1:4180`. |

This repository contains source code. Distribution keys and private beta binaries stay outside Git. See the [MIT license](LICENSE) and [third-party notices](NOTICE.md).
