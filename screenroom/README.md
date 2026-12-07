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

- **2026-12-07 — Promoted Rust build (`local.screenroom` v5 / `0.2`)**: Promoted the Rust host into `screenroom/app`, removed the legacy Kotlin Compose UI (`archive/kotlin-ui` branch), and fixed the App Drawer search input propagation and 5-column tile width alignment. Built release ARMv7 APK (`screenroom/app/build/outputs/apk/release/app-release-signed.apk`, SHA-256 `24a7c59d04caf8b14cd0ecb92bd0e747a0201f386d6dbe129adae17205d1a9ae`, Android Debug keystore), installed in place over `local.screenroom` on Xiaomi MiTV AFMU0 (`<device-ip>:5555`), and uninstalled `local.screenroom.v2`. Verified Home, 5-column App Drawer alignment, and live search filtering (`"net"`) via `screencap` and `logcat` with no Rust panics or TMDB errors.
