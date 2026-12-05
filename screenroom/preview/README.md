# Screenroom Rust Preview

The preview uses package `local.screenroom.v2` and Android API 29 or later. Its fallback service launches the preview's own Home activity. The Kotlin reference uses package `local.screenroom`.

## Build and launch

Install JDK 17 or later, Android SDK Platform 36, and NDK `27.2.12479018`. Set `ANDROID_HOME` to the SDK installation and `ANDROID_NDK_HOME` to its pinned NDK directory. If `ANDROID_SDK_ROOT` is set, point it to the same SDK installation. From the repository root:

```sh
rustup target add armv7-linux-androideabi
cargo install cargo-ndk --version 4.1.2 --locked
adb shell getprop ro.product.cpu.abilist
cargo ndk -t armeabi-v7a -P 29 -o screenroom/preview/build/rust/jniLibs \
    build --locked -p screenroom-ui --lib
(cd screenroom && ./gradlew :preview:assembleDebug)
adb install -r screenroom/preview/build/outputs/apk/debug/preview-debug.apk
adb shell am start -n local.screenroom.v2/local.screenroom.HomeActivity
adb logcat -s ScreenroomRust AndroidRuntime
```

Xiaomi MiTV AFMU0 firmware `V816.0.11.0.UZFAABX` reports `armeabi-v7a,armeabi`, Vulkan 1.3, and OpenGL ES 3.2. Its recorded Home component is `com.google.android.apps.tv.launcherx/.home.HomeActivity`. See the [TV setup guide](../README.md) for recording and restoring Home before testing routing.

## Optimized Android builds

Build the release native library separately from the debug one. Gradle release only reads `releaseJniLibs`, so a leftover debug library cannot be packaged as release.

```sh
cargo ndk -t armeabi-v7a -P 29 -o screenroom/preview/build/rust/releaseJniLibs \
    build --release --locked -p screenroom-ui --lib
(cd screenroom && ./gradlew :preview:assembleRelease)
```

The unsigned APK is `screenroom/preview/build/outputs/apk/release/preview-release-unsigned.apk`. Sign it with the key appropriate for the intended installation, then verify the signed APK with the Android SDK build tools. Both commands use the same APK build regardless of how its TMDB access token is configured on the TV.

```sh
apksigner sign --ks /path/to/screenroom.keystore --out screenroom-release.apk \
    screenroom/preview/build/outputs/apk/release/preview-release-unsigned.apk
apksigner verify --print-certs screenroom-release.apk
```

The default release installs alongside the Kotlin launcher. A release meant to upgrade `local.screenroom` in place needs `-PscreenroomUpgradeVersionCode=<higher-version-code>` and the installed app’s signing key. See the [upgrade and recovery rehearsal](legacy-data.md) before attempting that installation. For performance comparisons, build the optimized Kotlin reference with `(cd screenroom && ./gradlew :app:assembleTvPreview)` and record both APK hashes, the TV firmware, and the renderer used in the run.

## Device evidence

The API 29 ARMv7 debug preview installed alongside the reference and opened on the Xiaomi. GPUI selected Mali-G310 Vulkan and rendered the toolbar, focus border, Manrope text, and local artwork at 1920 × 1080. The physical remote test covered Up and Down, a held direction, Select on Settings, and Back from Android Settings. Logcat recorded Settings starting, followed by GPUI pause, stop, resume, and window initialization on return. This was a smoke test with an unoptimized build.

Xiaomi continued resolving Google TV Home immediately after `set-home-activity` reported success for the preview. With the opt-in fallback temporarily enabled, an ADB Home key event brought the preview activity to the foreground. ActivityTaskManager logged the launch under the preview UID with the overlay permission. Google TV Home, disabled preview fallback, and default preview overlay permissions were verified after restoration.

The physical long-Select test opened the Settings context menu on release. The drawer search accepted ADB text through the TV's Android keyboard and filtered the live app inventory. Selecting CloudStream from the application list opened its activity.

The local-app checkpoint APK has SHA-256 `d211457b7a6f2fe9100e1c6f9580da46a71fb3be8ccc3edc928b772fdb949d61`. On this build, the favorites editor pinned CloudStream, moved it left in the saved order, and removed it after a cold process restart. The preview preference file showed the resulting order after each edit. The combined search-to-launch attempt at that checkpoint opened Prime Video instead of the filtered Screenroom result. Submitting a drawer search could activate the previously focused app because the launch path read the stored selection instead of the query result. Search submission now focuses the first matching result. A separate Select activates that result only if it still matches the current query. In Edit Favorites, Select opens the app’s options. The on-device sequence still needs a repeat run.

Favorites now follow the reference flow. Select in **Edit favorites**, or long Select on Home or in **All apps**, opens app actions. A pinned app offers **Move favorite** and **Unpin from Home**; an unpinned app offers **Pin to Home**. **Move favorite** keeps a draft order that Left and Right edit, skipping favorites whose packages are not installed. **Save order** writes the draft and returns to the panel the actions came from; Back discards it. This replaces the earlier immediate Left and Right reordering inside the drawer. `screenroom-core` covers the option order, the draft swap and discard, and the boundary cases; the on-device pass needs a physical long Select, which an ADB key event cannot produce.

The Rust renderer opens one graphics API at a time. Automatic mode tries Vulkan first, then GLES if initialization fails. Build with `-PscreenroomGraphicsBackend=gles` or `-PscreenroomGraphicsBackend=vulkan` to exercise either backend independently. On the Xiaomi, automatic mode rendered with Vulkan. Forced GLES selected the Mali-G310 OpenGL adapter, logged invalid render pipelines, and stayed black. GLES is deferred for broader device support. Physical Home via the fallback service, reboot, HDMI-CEC, and TalkBack still need device acceptance. [GPUI Mobile renderer issue](https://github.com/itsbalamurali/gpui-mobile/issues/66)

The visual polish APK has SHA-256 `83a42996126d989770092ac7d571b72e1edd56c0f4c673c58dfe0c9774f3ac7e`. The same-TV comparison used the installed Kotlin launcher as the reference at 1920 × 1080. The pass matched the Home font weights, card shapes, and spacing, moved the duplicated Apps shelf controls into the toolbar and Settings, and updated the All Apps grid and Settings rows. The Kotlin and Rust captures contained different discovery rows.

The Android host attaches AccessKit's Android adapter 0.7.5 to the NativeActivity content view. The Home toolbar and shelves, app drawer, Settings, app options, catalog details, and media setup expose labelled controls. Activation uses the same launcher actions as the remote. TalkBack traversal, launch and return, and focus across modal dismissal still need device acceptance. [AccessKit Android adapter](https://docs.rs/accesskit_android/0.7.5/accesskit_android/)

## Media preview

Grant TV listings access from the preview's Apps row to load Watch Next, Stremio previews, and SmartTube recommendations from installed publishers. Open Jellyfin from the same row, enter an HTTPS server address, and authorize the displayed Quick Connect code from a signed-in Jellyfin client. The preview stores its own credentials in Android Keystore-backed preferences.

To enable TMDB in a local debug build, supply `SCREENROOM_PREVIEW_TMDB_TOKEN` to Gradle. The token is embedded in that debug APK. Keep token-bearing APKs local. Release builds omit the token. The preview saves trending results for cached startup and displays TMDB attribution in details.

Settings controls the clock format, UI scale, ambient glow, shelf order and visibility, and Android Home setup. The preview uses the Kotlin launcher's preference keys and value formats for those controls.

TV listings keep the last successful snapshot across a provider error and clear it when permission is denied. Jellyfin shows cached resume items for the connected account while refreshing. Disconnecting clears the saved resume data. Media artwork uses a bounded on-disk cache and two background workers, with the local backdrop available when an image is unavailable.

Provider fixtures cover listing classification and order, Jellyfin resume parsing, TMDB title disambiguation, and digital offer detection. Live listings, pairing, playback, and Stremio handoff still need acceptance on the TV.

Optional provider setup lives under Settings → Sources. Future polish can clarify when to grant TV listings permission and label the TMDB token as optional. Jellyfin titles published to Android Watch Next can appear with TV listings permission and no Screenroom pairing. Quick Connect is only needed for direct server resume. Verify what the installed Jellyfin Android TV version publishes before changing the setup flow.

## Linux and core development

```sh
cargo run --locked -p screenroom-ui
cargo test --locked -p screenroom-core -p screenroom-media
```

`cargo run -p screenroom-ui` renders the shared Home from local fixtures (favorites, app drawer, settings, media rows with TV listings and Jellyfin progress) without Android services or network access, so navigation and layout changes can be checked on the desktop. `cargo test --locked --workspace` covers randomized navigation invariants, drawer search resolution, listing classification and ordering, Jellyfin resume parsing, and TMDB title disambiguation. Instrument Serif is loaded from the Kotlin app's resources. The four Manrope faces in `crates/screenroom-ui/assets` are static instances of its original Manrope variable font, generated with FontTools `varLib.instancer --static --update-name-table --no-recalc-timestamp` at weights 400, 500, 600, and 700. GPUI selects the correct weight using the metadata of each face. The existing Manrope license is included in the preview.

The preview pins GPUI and its renderer at 0.3.12 and GPUI Mobile at Git revision `5f6afdb570ac2d14f239c8b1e81e483392e9afdd`. The renderer and GPUI Mobile snapshot carry local Android patches for backend selection and accessibility. The Java IME host comes from the same GPUI Mobile revision and is included under Apache 2.0.
