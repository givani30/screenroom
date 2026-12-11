# Screenroom

Screenroom is a privacy-first, local-first launcher for Android TV. It replaces the stock Google TV or AOSP home screen with a fast, D-pad-first interface built in Rust on GPUI. There is no telemetry, no account, no tracking: the app runs entirely on the device, and the only network traffic is loading artwork and discovery data from TMDB and reading what your installed apps publish to Android TV.

## Features

- **Home rows** — a favorites shelf, a watchlist row, TMDB discovery rows (Trending Movies / TV and custom rows you define), and app channels published by your installed TV apps. Rows can be reordered, hidden, and configured from Settings.
- **Global search** — one search field that covers installed apps, your watchlist, app channels, and TMDB movies/TV at once, shown as a navigable visual card grid.
- **App drawer with pins** — every installed app in a responsive grid; pin the ones you care about to the favorites row.
- **Onboarding wizard** — a four-step first-run setup (favorites, home rows, display, permissions) so a sideloaded install is usable immediately.
- **Media details with provider actions** — pick a movie or show to get a full backdrop page with ratings, watch providers, trailer playback, watchlist toggling, and quick hide actions.
- **Backup & restore** — export all user state (preferences, home rows, watchlist, pins, hidden media) as a single JSON file and restore it on any device, including a fresh install.
- **Bounded disk caches** — every on-disk cache (artwork, TMDB rows, listings) has an enforced size limit you control in Settings (32–384 MB), so the app stays well-behaved on TV boxes that run for months.
- **Universal APK** — release builds bundle both `armeabi-v7a` and `arm64-v8a` in one signed APK that runs on 32-bit TV sticks and 64-bit boxes alike.
- **Wallpapers** — bundled wallpaper collections with timed rotation and live color accents sampled from the artwork on screen.

## Privacy posture

- No analytics, no crash reporting, no accounts, no remote configuration.
- All user state stays on the device in the app's private storage.
- The only outbound requests are TMDB artwork and discovery fetches plus standard Android system queries (installed apps, TV listings you explicitly grant access to).
- Jellyfin integration is read-only via Android's Watch Next publishing; credentials stay inside the Jellyfin app.

## Install on Android TV (sideload)

Screenroom is not on any app store. Install it over ADB or by copying the APK to the device. You need Android 10 or newer (minimum SDK 29) on an Android TV / Google TV device.

1. **Get the APK** — take the universal (ARMv7 + ARM64) signed `app-release.apk` from a release, or build it yourself (see below).
2. **Install it** — either:
   - ADB from a computer: `adb install -r app-release.apk` (enable network ADB / developer options on the TV first), or
   - On the device: copy the APK over USB or download it with a TV browser / downloader app, and allow installs from unknown sources for that installer app when prompted.
3. **Launch once** — open Screenroom from the app drawer and finish the onboarding wizard.
4. **Set it as Home** — pick **Settings → Home & System → Default Home App → Screenroom** (this choice also appears in step 4 of onboarding). On some Android TV 14 boxes that ignore the chooser, the fallback is:
   ```sh
   adb shell cmd package set-home-activity --user 0 local.screenroom/local.screenroom.HomeActivity
   ```
5. **Enable the Home-button fallback (optional but recommended)** — the stock home screen can still catch the Home key on some devices. Screenroom ships an accessibility service that brings Screenroom back when the stock launcher takes the foreground:
   - Enable **Display over other apps** for Screenroom first.
   - On Android 13/14, open **Android Settings → Apps → Screenroom → Allow restricted settings**, then enable **Screenroom Home button** under **Accessibility**.
   - **After every update** (and sometimes after a reboot), Android clears the accessibility toggle: re-enable it, or the Home key will drop you back into the stock launcher.

To go back to the stock launcher, use the same Default Home App chooser, or the `set-home-activity` command above with your stock launcher's component (for example `com.google.android.apps.tv.launcherx/.home.HomeActivity` on Google TV).

## Screenshots

| | |
|---|---|
| ![Home](docs/screenshots/home.png) | ![Media details](docs/screenshots/media-details.png) |
| ![Settings](docs/screenshots/settings.png) | ![Onboarding](docs/screenshots/onboarding.png) |

## Building from source

Requirements:

- Rust stable (via rustup) with the Android targets `armv7-linux-androideabi` and `aarch64-linux-android`
- cargo-ndk
- JDK 17, Android SDK (Platform 36), Android NDK **27.2.12479018**
- `just`

Point the build at your SDK:

```sh
export ANDROID_HOME=/path/to/android/sdk
```

Common commands:

```sh
just fmt             # formatting check
just test            # workspace test suite (headless GPUI fixture)
just linux           # run the shared GPUI fixture on the desktop for layout checks
just android-debug   # ARMv7 debug APK: screenroom/app/build/outputs/apk/debug/app-debug.apk
just release 0.4     # versioned, signed universal ARMv7+ARM64 release APK
```

`just release <version>` bumps the version in `screenroom/app/build.gradle.kts`, runs the formatting gate, builds the signed universal APK through `scripts/release.sh`, verifies the signature and both ABIs with apksigner, and records the build in the development log. Signing is configured through `SCREENROOM_KEYSTORE_PATH`, `SCREENROOM_KEYSTORE_PASSWORD`, `SCREENROOM_KEY_ALIAS`, and `SCREENROOM_KEY_PASSWORD` (in `.env` or the environment); without them the build falls back to the Android debug key.

TMDB-backed rows need a TMDB access token: put `TMDB_ACCESS_TOKEN=...` in a `.env` file at the repository root before building. The token is compiled into every APK variant, so treat any APK you share as containing it.

## Repository layout

- `crates/screenroom-core` — platform-independent launcher logic (rows, preferences, backup schema, cache policy)
- `crates/screenroom-media` — TMDB client and discovery pipeline
- `crates/screenroom-ui` — the shared GPUI interface (also runs as a Linux desktop fixture)
- `screenroom/app` — the Kotlin Android host (JNI bridge, services, Gradle packaging)
- [screenroom/README.md](screenroom/README.md) — the full development log: TV setup guide, permissions details, device verification history, and release notes

## License

Screenroom's own source code is licensed under the [GNU General Public License, version 3 only](LICENSE) (GPL-3.0-only). Copyright © 2026 Givani Boekestijn. Third-party components retain their respective licenses and notices. Manrope and Instrument Serif use their bundled SIL Open Font Licenses. The Earth backdrop is distributed under the [Unsplash License](https://unsplash.com/license). App icons and media artwork belong to their respective owners.
