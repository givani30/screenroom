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

A local token can be provided to the debug preview with `SCREENROOM_PREVIEW_TMDB_TOKEN`. An optimized personal preview can read a token file through `-PscreenroomPersonalTmdbTokenFile=/path/to/env`. Files may define `TMDB_ACCESS_TOKEN` or the legacy `TVDB_LOCAL_ACCESS_TOKEN` name. Token-bearing APKs contain the credential. The normal optimized preview omits a build-time token.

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
