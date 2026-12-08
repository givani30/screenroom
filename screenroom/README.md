# Screenroom TV setup & build guide

Screenroom is built from `crates/screenroom-ui` and hosted by the Kotlin `NativeActivity` bridge in `screenroom/app`. The main package is `local.screenroom` (its Home activity is `local.screenroom.HomeActivity`). Android API 29 is the minimum. The tested device is a Xiaomi MiTV AFMU0 running Android 14 with ARMv7 and Vulkan.

## Build commands

Install JDK 17, Android SDK Platform 36, NDK 27.2.12479018, Rust target `armv7-linux-androideabi`, and cargo-ndk 4.1.2. The repository `justfile` provides the standard Linux and Android commands:

- `just linux` runs the shared GPUI fixture.
- `just test` runs workspace tests.
- `just android-debug` builds the ARMv7 Rust library and debug APK (`screenroom/app/build/outputs/apk/debug/app-debug.apk`).
- `just android-release` builds the optimized ARMv7 Rust library and unsigned release APK (`screenroom/app/build/outputs/apk/release/app-release-unsigned.apk`).

Optional Gradle properties:
- `-PscreenroomSideBySide=true` builds as `local.screenroom.v2` ("Screenroom Dev") for side-by-side testing.
- `-PscreenroomVersionCode=N` overrides the default `versionCode`.
- `-PscreenroomGraphicsBackend=auto|vulkan|gles` selects the graphics backend (default `auto`; Vulkan is verified on the test TV, whereas forced GLES produced a black screen).

## Permissions and media

Open Settings → Sources to allow TV listings or refresh media. TV listings provide recommendations and Watch Next entries published by installed Android TV apps. Jellyfin account setup remains in the Jellyfin app. Eligible Jellyfin resume items can appear through Watch Next. Direct server pairing and playback are not provided by the Rust launcher. TMDB shelves use the build-time `TMDB_ACCESS_TOKEN` from the repository-root `.env` file.

The optional Home button fallback needs Display over other apps and the Screenroom Home button accessibility service. The fallback can open Screenroom when Google TV Home comes to the foreground. It does not retrieve window contents or intercept remote keys. Internet access loads artwork and TMDB discovery.

## Home setup and recovery

Record the current Home component before changing it:

```sh
adb shell cmd package resolve-activity --brief -a android.intent.action.MAIN -c android.intent.category.HOME
```

To set Screenroom as Home:

```sh
adb shell cmd package set-home-activity --user 0 local.screenroom/local.screenroom.HomeActivity
```

Restore the component you recorded with the same command. On the tested Xiaomi firmware it was `com.google.android.apps.tv.launcherx/.home.HomeActivity`.

The Xiaomi MiTV-AFMU0 on Android 14 continued opening Google TV Home after a preferred Home change. On this model, the optional fallback also needs overlay access and the accessibility service enabled. Turn off competing Home overrides. Verify Home behavior again after reboot. HDMI-CEC One Touch Play is handled by Android before Screenroom opens. Keep `com.google.android.tv.remote.service` enabled if you use the remote microphone for voice typing.

## Artwork credentials

The build reads `TMDB_ACCESS_TOKEN` from the repository-root `.env` file for every variant. The value is embedded in the APK. Rebuild and reinstall after changing it.

## Build & device history

- **2026-12-08 — Wallpaper collections release (`local.screenroom` v5 / `0.2`)**: `cargo test --workspace --locked` passed (53 tests) and the optimized ARMv7 release APK was built and signed with the Android Debug keystore. Installed in place on Xiaomi MiTV AFMU0. Home, favorites, and media shelves rendered after launch. Signed APK SHA-256 `6317e43bad694b32e3a917707c27d5de2b3092c97b088c56c5608c41da37f00d`. Wallpaper settings and preference restoration were verified in the side-by-side debug build below; a full five-minute rotation remains unobserved on device.
- **2026-12-08 — Wallpaper collections**: Settings now selects wallpaper collections, previews the focused collection, and scrolls the focused row into view. Multi-image collections rotate on five-minute clock intervals; older image preferences map to their collection. `cargo test --locked -p screenroom-ui --lib` and `cargo fmt --all --check` passed. Built and installed side-by-side debug APK `local.screenroom.v2` (SHA-256 `66ce2aa5cc386266cf61845f92fedab75e6d08f307b01564a27c14f660fbe52d`) on Xiaomi MiTV AFMU0. Verified list scrolling, focus preview, selection, and restoration after restart. First preview decode can take a moment. A complete five-minute rotation was not observed on device.
- **2026-12-08 — Sprint 1 release verification (`local.screenroom` v5 / `0.2`)**: Cleaned up `Preferences` serialization into `android::StoredPreferences`, removed `browsable` filtering from preview channel ingestion, fixed `HomeActivity.tmdbCacheDir()` JNI bridge, removed duplicate `recommended-beta` default row, and added clear source/publisher subtitles in Home Rows settings. `cargo +stable fmt --all --check` and `cargo test --workspace --locked` (52 tests) passed. Built release ARMv7 APK (`screenroom/app/build/outputs/apk/release/app-release-signed.apk`, SHA-256 `a29030d79a902d3fdbba05f611dc28dc426c601512c94ea1b1057803f47680f2`, Android Debug keystore) with `TMDB_ACCESS_TOKEN` embedded and installed in place on Xiaomi MiTV AFMU0 (`<device-ip>:5555`). Verified via `screencap` and `logcat` that existing preferences (`alpine-mist`, `compactUi`, `pins`, `rows`) migrated cleanly, and **Favorites**, **Trending Movies**, **Recommended · SmartTube**, and **Trending TV** all rendered with hero backdrops, card art, and ambient glow with zero fatal exceptions or Rust panics.
- **2026-12-08 — Sprint 1 Android bridge smoke test (`local.screenroom` v5 / `0.2`)**: `just test` passed (52 tests), `cargo +stable fmt --all --check` passed, and `just android-debug` built successfully with Android SDK `/home/givanib/Android/Sdk` (the `/opt/android-sdk` copy lacked accepted licenses). Debug APK SHA-256: `b35486bc895f7bb3f417d2c4087608cb4169b7488b8167da353d73d158fc967d`. Installed on Xiaomi MiTV AFMU0 (`<device-ip>:5555`); `HomeActivity` launched and rendered the Home screen with Favorites. TV Provider `channel` queries returned no rows, so real channel snapshot contents could not be verified. `logcat` showed `ClassNotFoundException` for optional `dev.gpui.mobile.GpuiPlatformView` lookup, but the activity remained foreground and rendered normally; no fatal exception was observed. TMDB and Watch Next rows were not verified in this smoke test.
- **2026-12-07 — Promoted Rust build (`local.screenroom` v5 / `0.2`)**: Promoted the Rust host into `screenroom/app`, removed the legacy Kotlin Compose UI (`archive/kotlin-ui` branch), and fixed the App Drawer search input propagation and 5-column tile width alignment. Built release ARMv7 APK (`screenroom/app/build/outputs/apk/release/app-release-signed.apk`, SHA-256 `24a7c59d04caf8b14cd0ecb92bd0e747a0201f386d6dbe129adae17205d1a9ae`, Android Debug keystore), installed in place over `local.screenroom` on Xiaomi MiTV AFMU0 (`<device-ip>:5555`), and uninstalled `local.screenroom.v2`. Verified Home, 5-column App Drawer alignment, and live search filtering (`"net"`) via `screencap` and `logcat` with no Rust panics or TMDB errors.
- **2026-12-07 — Rendering Performance Pass Checkpoint A (`local.screenroom` v5 / `0.2`)**: Completed Slices 1–2 (`rendering_performance_plan.md`): `fs_shadow` fast paths, pre-baked Android `AppBanner` tiles, device-pixel spring snapping, pre-composited `settings::panel_surface`, fused Details backdrop (`details_mode`), `HeroStage`-decoupled `ambient_accent` tail, `simple_quads`/`rounded_quads` specialization, vertex-stage `content_mask` clipping, hoisted `vs_mono_sprite` contrast/gamma, explicit atlas `0.0` LOD, `SHADER_F16` shaders (`backdrop_f16.wgsl`, `f16` color math), and persistent dynamic-offset instance bind group. Built release ARMv7 `libscreenroom_ui.so` (SHA-256 `1485abdd1906d3c14a8697b987c8a109c4880d9facaf4d082be979a32f36272f`) and signed APK (`screenroom/app/build/outputs/apk/release/app-release-signed.apk`, SHA-256 `e7c8d6748e79bed6a249a6068745767b67538edddf418fd30ebe59b127c11484`, Android Debug keystore). Traced benchmarks on Xiaomi MiTV AFMU0 (`<device-ip>:5555`, Mali-G310 Vulkan, 59.94 Hz): `favorites` 16.7 ms active p95 / 1 miss / GPU 3.4 ms median (10.5 ms p95) / 0 idle frames; `hero` 33.4 ms active p95 / 15 misses / GPU 6.4 ms median (16.8 ms p95) / `GPUI frame prep` 13.3 ms median (16.0 ms p90) / 0 idle frames; `rapid-hero` 16.7 ms active p95 / 0 misses / GPU 4.7 ms median (13.4 ms p95) / 0 idle frames; `TOTAL PSS` 167,996 KB. Verified Home, Media Details, App Drawer, and Settings visual parity via `screencap` and zero panics/GPU errors in `logcat`. Remaining gaps: `hero` paced refreshes still hit 15 misses due to `GPUI frame preparation` (CPU layout/paint 13.3 ms median) + GPU p95 16.8 ms tail; Checkpoint B (Slices 3–4: transient `Depth16Unorm` early-Z + planar YCbCr 4:2:0 hero backdrops) remains pending.
