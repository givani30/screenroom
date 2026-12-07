# Rust Android preview

The Rust launcher is built from `crates/screenroom-ui` and hosted by the Kotlin NativeActivity bridge in this module. The default preview uses package `local.screenroom.v2` and installs alongside the Kotlin recovery app, `local.screenroom`. Android API 29 is the minimum. The tested device is a Xiaomi MiTV AFMU0 running Android 14 with ARMv7 and Vulkan.

## Build commands

Install JDK 17, Android SDK Platform 36, NDK 27.2.12479018, Rust target `armv7-linux-androideabi`, and cargo-ndk 4.1.2. The repository `justfile` provides the standard Linux and Android commands. Set `ANDROID_HOME` and `ANDROID_NDK_HOME` to the SDK and pinned NDK paths. If set, `ANDROID_SDK_ROOT` must point to the same SDK.

From the repository root:

- `just linux` runs the shared GPUI fixture.
- `just test` runs workspace tests.
- `just android-debug` builds the ARMv7 Rust library and debug preview APK.
- `just android-release` builds the optimized ARMv7 Rust library and unsigned release APK.

The debug APK is `screenroom/preview/build/outputs/apk/debug/preview-debug.apk`. Install and launch it with:

```sh
adb install -r screenroom/preview/build/outputs/apk/debug/preview-debug.apk
adb shell am start -n local.screenroom.v2/local.screenroom.HomeActivity
```

The optimized unsigned APK is `screenroom/preview/build/outputs/apk/release/preview-release-unsigned.apk`. Sign it with the key for the intended installation and verify it with Android SDK Build Tools. The ordinary optimized build is side-by-side. A same-package upgrade needs a higher version code and the installed app’s signing key. Follow the [upgrade and recovery runbook](legacy-data.md) before attempting it.

The preview accepts `screenroomGraphicsBackend=auto`, `vulkan`, or `gles`. Vulkan is verified on the test TV. Forcing GLES produced a black screen with pipeline errors on that device. The default `auto` build should be used elsewhere until verified.

## Credentials and assets

Place `TMDB_ACCESS_TOKEN` in the ignored repository-root `.env` file. Every debug, release, side-by-side, and same-package APK build reads that value and embeds it. If `.env` or the key is absent, the APK builds without TMDB shelves. The token can be changed only by rebuilding and installing the APK. Never commit `.env`.

The preview uses shared resources from `screenroom/app`, including launcher artwork, font assets, and license notices. The GPUI UI also embeds the app backdrop and Instrument Serif by source path. Keep these Kotlin resources and their attribution when maintaining the Rust build.

## Linux and core development

The Linux fixture shares the production Rust views and supplies local app, listings, and resume fixtures without Android services or network access. Run `just linux` for layout and navigation. Run `just test` for workspace tests. Use `cargo +stable fmt --all --check` for formatting because the pinned minimal toolchain does not include rustfmt.

GPUI and its renderer are pinned at 0.3.12. GPUI Mobile is pinned to Git revision `5f6afdb570ac2d14f239c8b1e81e483392e9afdd`. The renderer and GPUI Mobile snapshots include local Android patches for backend selection and accessibility. Vendored sources and licenses document the dependency baseline.

## Device evidence and remaining acceptance

On 2026-12-07, the optimized Rust build was installed in place over `local.screenroom` version 1 as version 2. The APK used ARMv7, API 29 minimum, and the `auto` backend, which selected Mali-G310 Vulkan on the Xiaomi MiTV AFMU0 running Android 14. The APK SHA-256 was `a26634cd388118af253e2ce135e4f74615c2e9a2c8ef594324b367c2125b92e1`. Its Android Debug signing certificate matched the installed package. The app launched and rendered Home after startup. The side-by-side `local.screenroom.v2` package was uninstalled, leaving only `local.screenroom`. User data in the updated main package was retained by Android's in-place install.

The device continued resolving Home to Google TV after `set-home-activity` selected Screenroom. The optional accessibility fallback did not redirect Home during this deployment check. Its accessibility service was returned to disabled. The preferred-Home command, reboot behavior, physical Home, and HDMI-CEC still need a later device check.

Sprint 5 release evidence recorded APK SHA-256 `98072ccee25825ee2a6838ba04693fecedfcd316227c8022dd55d35bb2c02718` on Xiaomi MiTV AFMU0, Android SDK 34, Mali-G310 Vulkan. The run recorded 38 passing workspace tests and ADB checks for hold/release behavior, shelf alignment, and panel navigation. This is historical evidence for that build, not a result of the current documentation cleanup.

Favorites and paced hero active-frame p95 were 33.4 ms, and rapid hero was 16.7 ms. The GPU p95 target of 12 ms remains open. Forced GLES rendered black on the test device. TalkBack traversal and focus restoration still need device acceptance.

Current-build drawer search and launch, live Watch Next and Jellyfin publication, real media launch and return focus, Stremio handoff, physical Home behavior, reboot, and HDMI-CEC still need confirmation on an available device. The earlier Kotlin recovery rehearsal in [legacy-data.md](legacy-data.md) remains historical guidance. The current personal installation has no Kotlin recovery app installed.


### TMDB rows diagnosis (2026-12-07)

The installed version 3 showed no TMDB rows, and Settings reported "Could not refresh TMDB trending titles" (both movie and TV fetches failed). The `.env` token was already compiled into that APK and into the release build, and it returned HTTP 200 from TMDB. The Rust host has no manual token page; the token comes only from `TMDB_ACCESS_TOKEN` in `.env` at build time. The fetch error had been swallowed, so `catalog.rs` now logs movie and TV trending failures with `log::error!`.

The release build was rebuilt and installed in place over `local.screenroom` as version 4 (`-PscreenroomUpgradeVersionCode=4`, release, ARMv7, API 29). It was signed with the Android Debug keystore (certificate SHA-256 `a82ce86f186d07f233d7baf75bd244c3b46fc7519d78e52afa403a91afec5ad9`). The APK SHA-256 was `da51c694051f693cde4abac0363ac33651f0b34f298a12d12e43e410719e316a`. After launch, the TMDB rows displayed again, and logcat showed no TMDB errors. The root cause of the earlier failure was not identified. A transient network or DNS fault, or the 2.5 s request timeout, remain possible. If it recurs, the new logging will show the error.

Remaining gap: a build with an empty or missing `TMDB_ACCESS_TOKEN` still succeeds silently without TMDB rows. Making that build fail loudly is not done yet.

Build notes: the 85 MB debug APK installed very slowly over ADB, so use the release APK for device installs. Gradle needs `ANDROID_SDK_ROOT=/home/givanib/Android/Sdk` here to resolve the conflicting SDK variables, and `apksigner` lives under `Android/Sdk/build-tools/36.0.0`.

### Source verification (2026-12-07)

The layout, artwork, and provider registry changes passed `cargo test --workspace --locked`, `cargo clippy --workspace --all-targets`, and `cargo ndk -t armeabi-v7a -P 29 check --locked -p screenroom-ui --lib`. Clippy reported existing warnings in `screenroom-core/src/color.rs`, `screenroom-ui/src/demo.rs`, and `screenroom-ui/src/lib.rs`. The Android check also reported the existing `ANDROID_HOME`/`ANDROID_SDK_ROOT` mismatch and ARMv7 `neon` target-feature warning. No APK was built for these changes, so there is no build identifier or device observation; visual behavior and runtime performance remain unverified on the TV.

### UI refactor & visual refinements device check (2026-12-07)

Built and signed side-by-side release APK `local.screenroom.v2` (`versionCode = 1`, ARMv7, API 29, `auto` graphics backend, Android Debug keystore; APK SHA-256 `ca4641f1b488880e7e9f26dd9aa60b7fd86711f42b7afe68cbb9bb0715549b67`) and installed it over ADB on Xiaomi MiTV AFMU0 (`1920×1080`, `scale=2.0`, Mali-G310 Vulkan).

Observed on device via `screencap` and `logcat`:
- **Home (Favorites)**: Unified top-right dark-glass capsule (`All apps | Settings | 04:51`), crisp 2 px focus ring on the focused Favorites banner tile with subtle dimming on unfocused neighbor banners, no duplicate app title in the hero above `Favorites`, and `Trending TV` card tops peeking cleanly above the bottom fade without an orphaned heading.
- **Home (Media)** & **Details**: Spatial vertical navigation to `Trending Movies` (`Whalefall`) updated the hero backdrop/palette cleanly; pressing Select opened the Details view (`2026 · 1h 46m · Thriller · ★ 7.2`, tagline, overview, poster, `Open in Stremio`, `Back`) and Back returned to Home with no panics or TMDB errors in `logcat`.
- **Remaining gaps**: App Drawer / Edit Favorites / Settings modal traversal, Watch Next live listing launch, and frame-time p95 were not re-measured in this check.
