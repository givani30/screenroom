# Screenroom

Screenroom is a remote-first Android TV launcher built with Rust and GPUI. It includes a favorites shelf, app drawer, Android TV publisher listings, TMDB discovery, and artwork previews. Jellyfin resume items can appear when Jellyfin publishes them to Android TV Watch Next.

![Screenroom Rust launcher showing Favorites and Trending Movies](docs/rust-home.png)

*Rust preview screenshot with Continue Watching rows hidden.*

The default development preview installs alongside an existing launcher as `local.screenroom.v2`. The Rust launcher has also been installed as `local.screenroom` on a Xiaomi MiTV AFMU0 running Android 14 with an ARMv7 Vulkan build. See the [TV setup guide](screenroom/README.md) before changing Home behavior.

## Build and try it

Install Rust, JDK 17, Android SDK Platform 36, NDK 27.2.12479018, and cargo-ndk 4.1.2. From the repository root, build the Rust library and preview APK:

```sh
rustup target add armv7-linux-androideabi
cargo ndk -t armeabi-v7a -P 29 -o screenroom/preview/build/rust/jniLibs build --locked -p screenroom-ui --lib
(cd screenroom && ./gradlew :preview:assembleDebug)
adb install -r screenroom/preview/build/outputs/apk/debug/preview-debug.apk
adb shell am start -n local.screenroom.v2/local.screenroom.HomeActivity
```

For TMDB shelves, put `TMDB_ACCESS_TOKEN` in the ignored repository-root `.env` before building. All APK variants embed that value.

For Linux development, run the shared GPUI fixture with `cargo run --locked -p screenroom-ui`. Build and validation details, optimized packaging, and device evidence are in the [Rust preview guide](screenroom/preview/README.md).

## License and credits

Screenroom source code is licensed under the [GNU General Public License, version 3 only](LICENSE) (GPL-3.0-only). Copyright © 2026 Givani Boekestijn. Third-party components retain their respective licenses and notices. Manrope and Instrument Serif use their bundled SIL Open Font Licenses. The Earth backdrop is distributed under the [Unsplash License](https://unsplash.com/license). App icons and media artwork belong to their respective owners.
