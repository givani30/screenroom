# Screenroom Rust handoff for DeepSeek 4.1 Flash

Continue the Rust and GPUI Mobile rewrite on `experiment/rust-gpui` in `~/Code/android-tv-rust-gpui`. The Kotlin reference is in `~/Code/android-tv`. Read [AGENTS.md](AGENTS.md) for the verification workflow and [rust_execution.md](rust_execution.md) for the full parity and cutover criteria.

The TV last ran the optimized Rust preview under the separate package `local.screenroom.v2`, with Vulkan on the Xiaomi MiTV AFMU0 at 1920 × 1080. The visual pass at `4c6e1c9` was installed and Home, All Apps, and Settings were checked with ADB D-pad input. Its Home layout, weighted Manrope, and rounded app artwork are the baseline to preserve. The Kotlin package is `local.screenroom`. Both were installed during comparison. The launcher defaults were left alone. Recent screenshots, if still available on this machine, are `/tmp/screenroom-home-comparison.png` and `/tmp/screenroom-polish-panels.png`.

## Work to land

1. **Verify automatic TMDB loading on the personal preview.** Startup and foreground refresh are wired again, and Trending TV can publish before movie availability checks finish. **Settings → Sources → Refresh media** retries and shows failures. Use `-PscreenroomPersonalTmdbTokenFile=$HOME/Code/android-tv/.env` for the local build. A saved token overrides the APK token. SmartTube Recommended uses TV listings. The preview README records which shelves were observed on the TV.
2. **Verify the hero-to-shelf boundary.** The motion pass limited the shelf-top fade to scrolled Home in Reduced mode. Confirm that the black bar reported below titles such as Overgeared is gone and that the previous row does not peek through. Check both backdrop modes with a media hero and the Earth fallback.
3. **Finish and verify motion and framing.** Focus scale and illumination, eased scrolling, and hero and title fades are implemented. Use the existing Linux fixture to iterate and the Kotlin `ui/Theme.kt`, `ui/HeroBackdrop.kt`, and `MainActivity.kt` as references. Keep input responsive during rapid repeats. The previous hero may remain temporarily while new artwork loads, then must fall back if loading fails. Verify Earth framing, both backdrop modes, and both UI scales on the TV.
4. **Verify Jellyfin through Android Watch Next.** The owner intentionally removed direct server pairing and Quick Connect from the launcher. Keep Jellyfin account setup in the Jellyfin app. With TV listings permission granted, play and leave a title in progress, see whether the installed app publishes an eligible Watch Next entry, and verify its deep link and app return. If none appears, record what Jellyfin publishes and what Rust's Watch Next filter accepts.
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

Sign the separate preview with the existing local debug signing key for the device session. See the [preview build and device notes](screenroom/preview/README.md). ADB was previously authorized and reached the TV at `192.168.0.4:5555`. Use the separate preview and open `local.screenroom.v2/local.screenroom.HomeActivity` when the TV is available. Use ADB for ordinary D-pad input and navigation. Use physical input or the owner's assistance only where necessary, such as a real Home or HDMI-CEC test or signing into the Jellyfin app if necessary. In one session, check the TMDB rows, the boundary under both hero types, motion under D-pad navigation, Jellyfin when server access is available, and one app launch and return. Record the APK hash and what was actually observed. Compare matching TV captures by screen and focus state where useful, since live provider contents can differ.

## Where to start and what to recheck

| Area | Entry points and evidence |
|---|---|
| TMDB | Start with `screenroom/preview/build.gradle.kts`, `HomeActivity.kt` in the preview module, `crates/screenroom-ui/src/catalog.rs`, and `crates/screenroom-media/src/tmdb.rs`. Existing tests cover cache lifetimes, title matching, and movie availability. When shelves appear, open one catalog tile and check artwork, attribution, and the conditional **Open in Stremio** action. If a shelf stays empty with a working token, check the row preference, cache, upstream result, and availability filtering before changing discovery rules. |
| Jellyfin | Use the TV listings snapshot and parser in `screenroom/preview/src/main/java/local/screenroom/TvListings.kt` and `crates/screenroom-core/src/tv_listings.rs`. The Linux fixture supplies a synthetic Jellyfin Watch Next item with progress. Live publication and playback still need device evidence. |
| Artwork and motion | Start with `crates/screenroom-ui/src/lib.rs` and `artwork.rs`. Use the existing bounded decoding and caches. Compare focus on the same Favorite and a Continue Watching tile. Test rapid reversals, a long title, missing artwork, and a cached image transition. Keep labels and progress bars legible. Capture stills for framing and observe actual motion for timing and focus behavior. |
| D-pad and surface | The TV can insert Watch Next and Stremio rows above Favorites. One Up from Favorites can land on a media card. Use paced Up presses to the toolbar, then Left for All Apps or Right for Settings, before pressing Select. Verify which screen opened before pressing another Select. Back should restore the origin from either panel. During the earlier combined search-to-launch attempt the wrong app opened. The code was fixed, and the next relevant drawer test should submit a query, confirm focus on the first result, then use a separate Select to launch it. |
| Favorites | Pin, move, persist across restart, and remove were exercised on an earlier TV build. The current editor uses a draft reorder with **Save order** and Back to discard. Preserve the app-actions flow, the empty Favorites entry point, and the existing search and focus tests. Use **Edit favorites** to reach app actions in an ADB-driven pass. Physical long Select on the latest build remains a separate check. |

Use **Settings → Sources** for TV listings permission, the optional TMDB token, and manual media refresh. The toolbar opens **All Apps** and **Settings**. The owner shelved further setup-menu simplification. Preserve the plan's timestamp-first Watch Next ordering for now. Kotlin primarily sorts by publisher weight, so any visible mismatch merits a deliberate decision.

The previous external-app smoke test confirmed that Select launched SmartTube, but Back stayed within SmartTube. For a useful return test, later record the external activity, the exit action, the foreground activity after exit, and the focused Rust tile. Confirm that a surface which had paused can render again. Treat cache-only startup, offline launch of an installed app, denied listings permission, and a provider failure as separate cases when the related path changes.

## Cutover and deferred work

The immediate checkpoint is a signed personal preview with the TMDB shelves populated, the horizontal bar gone, smooth navigation, and Jellyfin Watch Next publication and playback verified or any missing entry explained. Record unresolved acceptance items in the preview notes without marking the full rewrite complete.

The later cutover still needs physical Home routing on the Xiaomi, the fallback service, reboot and HDMI-CEC, migration of real launcher preferences and supported provider settings, same-package upgrade and rollback rehearsal, and a focused performance and offline pass on optimized builds. Keep using the separate preview for the current tasks. Kotlin Home remains available for comparison and recovery. Forced GLES selected the adapter but rendered black with pipeline errors. Vulkan works on the personal TV, so GLES work and TalkBack acceptance are deferred for this pass.
