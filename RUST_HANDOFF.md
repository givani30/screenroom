# Screenroom Rust handoff for DeepSeek 4.1 Flash

Continue the Rust and GPUI Mobile rewrite on `experiment/rust-gpui` in `~/Code/android-tv-rust-gpui`. The Kotlin reference is in `~/Code/android-tv`. Read [AGENTS.md](AGENTS.md) for the verification workflow and [rust_execution.md](rust_execution.md) for the full parity and cutover criteria.

The TV last ran the optimized Rust preview under the separate package `local.screenroom.v2`, with Vulkan on the Xiaomi MiTV AFMU0 at 1920 × 1080. The visual pass at `4c6e1c9` was installed and Home, All Apps, and Settings were checked with ADB D-pad input. Its Home layout, weighted Manrope, and rounded app artwork are the baseline to preserve. The Kotlin package is `local.screenroom`. Both were installed during comparison. The launcher defaults were left alone. Recent screenshots, if still available on this machine, are `/tmp/screenroom-home-comparison.png` and `/tmp/screenroom-polish-panels.png`.

## Work to land

1. **Restore TMDB rows on the personal optimized build.** The owner approved embedding their non-commercial TMDB token in their APK. The reference checkout reads `TMDB_ACCESS_TOKEN` from `~/Code/android-tv/.env`, with `TVDB_LOCAL_ACCESS_TOKEN` as a legacy alias. An entry exists there. Read it locally without printing it or copying its value into tracked files. The Rust Gradle module currently accepts `SCREENROOM_PREVIEW_TMDB_TOKEN` for the separate debug preview only. Wire the explicit opt-in into the separate optimized personal build and keep an unconfigured build token-free. The Android host already uses the embedded token when the saved token field is blank. Check the weekly Trending Movies and Trending TV shelves, with the movie availability filter and the owner's selected row visibility/order respected. SmartTube Recommended comes from Android TV listings and is independent of TMDB. A valid token enables investigation of any remaining shelf mismatch.
2. **Remove the horizontal black bar below the hero.** It is visible under titles such as Overgeared above Continue Watching. The first suspect is the absolute shelf-top gradient in `crates/screenroom-ui/src/lib.rs`, added to hide a sliver of the preceding scrolled row. Its opaque stop can make a horizontal stripe across live hero artwork. Check the shelf clipping and fade together so that removing the bar also avoids exposing the previous row. Check the boundary with both a media hero and the Earth fallback.
3. **Bring motion and framing closer to Kotlin.** Use `ui/Theme.kt`, `ui/HeroBackdrop.kt` and the Home layout in the reference `MainActivity.kt` for the intended feel. Rust currently fades newly loaded hero imagery. Add focus scale and illumination, a hero title and artwork crossfade, and smooth scrolling to the focused shelf or card. Keep focus and Select responsive during rapid repeats, and prevent an older artwork result from appearing after focus moves. Match the default Earth backdrop crop and fade more closely to the reference. Keep Reduced/Ambient glow behavior and both UI scales usable. Iterate on the shared Linux view before spending TV time.
4. **Diagnose and fix Jellyfin Quick Connect on the user's actual setup.** The Rust path already requests and shows a code, polls for approval, saves credentials via the Android host, and refreshes resume items. The live path is unverified. Find the first failing step by tracing server address entry, initiation, code display, approval, authentication, and credential save. Rust currently requires HTTPS before making a request. Check the actual server scheme and error before treating that as the cause. Preserve useful feedback for invalid addresses, disabled Quick Connect, unreachable servers, cancellation and timeout. Verify resume after restart and select a real item to confirm the playback target. Android Watch Next can supply Jellyfin entries when the app publishes them and listings permission is granted. Quick Connect serves the separate direct-server resume flow.
5. **Confirm playback return.** The latest preview launched SmartTube, but Back stayed within SmartTube's own activity stack in the smoke test. Use a known real playback path and the app's normal exit flow to establish where Android returns. Verify the Rust surface redraws, the originating tile regains focus, and one Select triggers one launch. Distinguish the external app's Back behavior from a launcher regression.

## Linux fixture and verification

Preserve the existing desktop fixture as the primary iteration path. From the Rust worktree, launch it with:

```sh
cargo run --locked --offline -p screenroom-ui
```

The 960 × 540 GPUI window shares the Rust views with Android. `crates/screenroom-ui/src/demo.rs` supplies deterministic app and media fixtures, including Continue Watching and Jellyfin progress. Use it for Home, focus motion, the hero-to-shelf boundary, drawer, and Settings. Keep the fixture independent of Android services, network access, and real provider credentials. Keep working through the fixture when the TV is busy.

Batch related changes before verification. Use targeted checks while developing, and run `cargo test --workspace --locked --offline` at a meaningful integration boundary. Use `cargo +stable fmt --all --check` since the pinned minimal toolchain lacks rustfmt. Reuse earlier checks and screenshots when their inputs are unchanged. Capture a screen or inspect logs only when the result answers an open question. Commit after substantial checkpoints. Keep the working tree clean at handoff.

For the batched TV pass, build the optimized ARMv7 preview. Set `ANDROID_NDK_HOME` to `$HOME/Android/Sdk/ndk/27.2.12479018` and `ANDROID_HOME` and `ANDROID_SDK_ROOT` to `$HOME/Android/Sdk`. The shell's other SDK path previously failed. Use the existing packaging flow:

```sh
cargo ndk -t armeabi-v7a -P 29 -o screenroom/preview/build/rust/releaseJniLibs \
    build --release --locked --offline -p screenroom-ui --lib
(cd screenroom && ./gradlew --offline -PscreenroomGraphicsBackend=auto :preview:assembleRelease)
```

Sign the separate preview with the existing local debug signing key for the device session. See the [preview build and device notes](screenroom/preview/README.md). ADB was previously authorized and reached the TV at `192.168.0.4:5555`. Use the separate preview and open `local.screenroom.v2/local.screenroom.HomeActivity` when the TV is available. Use ADB for ordinary D-pad input and navigation. Use physical input or the owner's assistance only where necessary, such as a real Home or HDMI-CEC test or approval in the Jellyfin account. In one session, check the TMDB rows, the boundary under both hero types, motion under D-pad navigation, Jellyfin when server access is available, and one app launch and return. Record the APK hash and what was actually observed. Compare matching TV captures by screen and focus state where useful, since live provider contents can differ.

## Cutover and deferred work

The immediate checkpoint is a signed personal preview with the TMDB shelves populated, the horizontal bar gone, smooth navigation, and the Jellyfin failure fixed or isolated to a concrete external blocker. Record unresolved acceptance items in the preview notes without marking the full rewrite complete.

The later cutover still needs physical Home routing on the Xiaomi, the fallback service, reboot and HDMI-CEC, migration of real preferences and Jellyfin credentials, same-package upgrade and rollback rehearsal, and a focused performance and offline pass on optimized builds. Keep using the separate preview for the current tasks. Kotlin Home remains available for comparison and recovery. Forced GLES selected the adapter but rendered black with pipeline errors. Vulkan works on the personal TV, so GLES work and TalkBack acceptance are deferred for this pass.
