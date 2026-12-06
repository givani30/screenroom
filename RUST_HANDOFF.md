# Screenroom Rust continuation

Continue the Rust and GPUI Mobile rewrite on `experiment/rust-gpui` in `~/Code/android-tv-rust-gpui`. The Kotlin reference is in `~/Code/android-tv`. Read [AGENTS.md](AGENTS.md) for the verification workflow and [rust_execution.md](rust_execution.md) for the full parity and cutover criteria.

The TV last ran the optimized Rust preview under the separate package `local.screenroom.v2`, with Vulkan on the Xiaomi MiTV AFMU0 at 1920 × 1080. The visual pass at `4c6e1c9` was installed and Home, All Apps, and Settings were checked with ADB D-pad input. Its Home layout, weighted Manrope, and rounded app artwork are the baseline to preserve. The Kotlin package is `local.screenroom`. Both were installed during comparison. The launcher defaults were left alone. Recent screenshots, if still available on this machine, are `/tmp/screenroom-home-comparison.png` and `/tmp/screenroom-polish-panels.png`.

## Latest checkpoint

The optimized Vulkan preview from `a542151` is the latest build verified on the TV. It restored **Continue Watching** above Favorites and **SmartTube Recommended** by reverting to the Android TV provider's default query. The preview already had listings permission. Both TMDB Trending rows appeared on cold launch. Android Settings opened from Rust, and Back returned to the Rust activity. Reuse this evidence unless those paths change. The APK hash and device observations are in the [preview README](screenroom/preview/README.md).

Keep the performance pass's warm app inventory, indexed lookups, bounded artwork work, and single settled hero layer. Keep the compatible TV provider query. Jellyfin account setup stays in the Jellyfin app. Direct server pairing and Quick Connect were intentionally removed. The separate personal build can embed the approved TMDB token via `-PscreenroomPersonalTmdbTokenFile=$HOME/Code/android-tv/.env`. A saved token takes precedence.

## Engineering work to take up next

1. **Finish visual parity in the Linux fixture.** Refine the Earth backdrop framing and the long-title layout against Kotlin's `ui/HeroBackdrop.kt` and `MainActivity.kt`. Focus scale, eased scrolling, and hero and title fades already exist. Preserve those paths while fixing reproducible differences in the hero-to-shelf boundary, layout at Compact scale, or focus motion. Avoid restoring an opaque strip across live artwork. On TV, use an Overgeared-style hero only to settle differences the fixture cannot answer.
2. **Resolve launcher-owned playback or resume gaps as they are reproduced.** Inspect the outgoing intent and route restoration when a deep link fails or Back returns to the wrong tile. Repair the launcher path if it drops a valid intent or loses the origin. If Jellyfin publishes an eligible Watch Next row that Rust drops, fix the provider mapping or classification and preserve publisher metadata. A missing provider entry or an app keeping Back inside its own task calls for documenting the dependency. Keep the user out of routine D-pad checks.
3. **Prepare the actual cutover.** Refresh the same-package upgrade and forward-versioned recovery packages from the current source, and check the migration path for the real favorites, display and row preferences, and supported provider settings. Rehearse on separate test data before touching the installed Kotlin package or preferred Home. Fix reproducible migration, recovery, or routing defects as part of this work.

## Evidence still needed for a release

Batch the current-build drawer search and launch, a real media deep link and return to the originating tile, and Jellyfin Watch Next publication into an available TV session. Android Settings return is already established. Real playback return is still open because SmartTube's earlier Back stayed inside its own task. Compare input and presentation on the same content and focus sequence if motion changes materially. Physical Home, reboot, HDMI-CEC, and rollback belong to the cutover session.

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

Sign the separate preview with the existing local debug signing key for the device session. See the [preview build and device notes](screenroom/preview/README.md). ADB was previously authorized and reached the TV at `192.168.0.4:5555`. Use the separate preview and open `local.screenroom.v2/local.screenroom.HomeActivity` when the TV is available. Use ADB for ordinary D-pad input and navigation. Use physical input or the owner's assistance where necessary, such as a real Home or HDMI-CEC test or signing into the Jellyfin app. Batch the remaining checks for changed paths. Record the APK hash and what was actually observed. Compare matching TV captures by screen and focus state where useful, since live provider contents can differ.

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
