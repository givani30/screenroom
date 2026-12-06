# Screenroom v2 execution plan

Implement the full Rust + GPUI rewrite in this worktree. Use [rust_arch.md](rust_arch.md) for design intent and this plan for implementation order and acceptance. Use the working launcher already installed on the TV as the behavioral reference and the Kotlin checkout at `../android-tv` (commit `f7d525b` when this plan was updated) as the source reference. Install the Rust preview alongside it. Compare behaviors directly as each slice lands and capture screenshots only where they help resolve a visual question. The release frontend is GPUI, with Kotlin hosting Android integration.

## 1. Prove the Android host on the target TV

- [x] Add a root Cargo workspace with a platform-independent core and a GPUI app. Share GPUI views with a Linux entry point. Keep Android glue in the existing Gradle project and add a separate Rust preview variant with its own application ID, such as `local.screenroom.v2`. Add modules or crates as dependency boundaries become concrete.
- [x] Pin a compatible GPUI, gpui-mobile, and renderer set in the lockfile. Pin the Rust and NDK toolchains used by the build. Check the TV ABI with `adb shell getprop ro.product.cpu.abilist`, package it, and keep Android API 29 as the minimum. Document build, install, launch, and log commands from a clean checkout.
- [ ] Ship a representative toolbar and scrollable shelf with local artwork, fonts, visible focus, and one real app launch. Exercise physical D-pad presses, repeats, long Select, Back, text entry, background/foreground transitions, and surface recreation. Verify the selected graphics backend on-device and exercise GLES independently if it is required for supported devices.
- [ ] Wire the existing Kotlin Home fallback into the preview and verify its target is the preview activity. Before changing Home routing, record the current Home component and confirm the recovery steps in the [TV setup guide](screenroom/README.md). Test ordinary Home routing, the Xiaomi fallback, reboot, HDMI-CEC, and switching back to the original launcher. Check TalkBack traversal and activation on the native surface early enough to identify any host work.

**Exit gate** — A pinned APK works on the physical TV as a launcher, preserves its surface and input behavior across lifecycle transitions, and has a viable accessibility path. Use this slice as the foundation for the production launcher. Fix blocking host or renderer gaps before scaling up renderer-dependent work. Continue independent work on navigation, provider fixtures, and migration if TV access is delayed. Document any downstream patches and the build that uses them.

The [preview notes](screenroom/preview/README.md) record the Vulkan smoke test and Home routing results. The [legacy data inventory](screenroom/preview/legacy-data.md) covers the preferences and Keystore data needed for the eventual upgrade rehearsal.

## 2. Implement the navigation contract and launcher UI

- [ ] Put logical focus, row memory, routes, modal restoration, and navigation transitions in Rust using stable IDs. GPUI reports layout and scrolls the selected item into view. Test empty and hidden shelves, removed items, reordered rows, rapid repeats, and async feed updates without a renderer.
- [ ] Implement the Home screen, Favorites editing, app drawer, toolbar, settings, and details views against local fixtures. Home enters Favorites with an explicit empty-state target. Toolbar Down reaches the first visible shelf. Modal Back restores the originating item or a deterministic fallback. Check these transitions with the remote as well as in core tests.
- [ ] Connect package discovery, app artwork, launching, package refresh, settings intents, TV listings permission, and Keystore access through coarse-grained Android calls. Keep UI-thread Android actions on that thread and keep blocking reads off the GPUI foreground executor.

**Exit gate** — The preview can replace the reference for local app browsing, favorites, and launching. Focus and settings remain consistent after activity recreation and process restart.

## 3. Port media and artwork in end-to-end slices

- [ ] Port TV listings first, preserving publisher IDs, row membership, timestamp ordering, and intent behavior. Verify Watch Next, Stremio previews, and SmartTube using live data where available and saved, sanitized fixtures for intermittent cases.
- [ ] Verify eligible Jellyfin resume entries through Android Watch Next and their playback intents. Jellyfin account setup stays in the Jellyfin app. Port TMDB matching, cache lifetimes, weekly shelves, digital availability filtering, details, attribution, and the conditional Stremio action. Compare request and parsing behavior against fixtures. Verify the supported live paths separately.
- [ ] Implement fallback artwork, focused-card hero transitions, and ambient glow. Decode and resize off the UI thread, deduplicate requests, and bound queues and cache memory. Reject stale artwork results after focus changes. Measure the GPUI image path before adding custom renderer hooks or shaders.
- [ ] Exercise cache-only startup, offline launch, timeouts, denied permissions, missing apps, and individual provider failures. Preserve usable cached content across a failed refresh. Keep settings responsive while network work is running.

**Exit gate** — Every applicable media and artwork row in the parity matrix passes. Provider-dependent cases have either live evidence or an explicit unresolved status.

## 4. Validate upgrades, performance, and release

- [ ] Inventory legacy preference keys, formats, and Keystore aliases from the reference code. Use a legacy APK and an update APK signed with the same test key to rehearse an in-place upgrade of `local.screenroom`. Verify favorites and ordering, display preferences, home-row configuration, and supported provider settings. Retain the component names needed for Android settings and Home, or verify how those settings are restored. Make migration retryable after interruption.
- [ ] Exercise rollback with realistic signing and version codes. Verify a switch to an installed fallback launcher without removing v2. For same-package rollback, verify a compatible forward-versioned recovery APK and retained user data before relying on that procedure.
- [ ] Run comparable optimized builds on the physical TV. Measure cold cached startup, warm Home, input-to-display latency, frame misses during active navigation, idle rendering, and process memory through repeated launch/return and cache churn. Record scenarios, sample counts, build IDs, and traces. Use the architecture document’s numbers as provisional targets. Document measured results and resolve any target changes before cutover.
- [ ] Run the full parity matrix on the release candidate with the physical remote. Verify API 29 compatibility on an appropriate device or emulator and document the physically tested TV models and graphics paths. Package a reproducible signed release, retain attribution and licenses, and verify shared APKs omit personal TMDB credentials.

**Exit gate** — Release is ready after on-device parity, performance, upgrade, and rollback pass. Record the result and supporting evidence for each gate before replacing the reference build.

## Feature-parity matrix

Use the reference code and the [TV setup guide](screenroom/README.md) to settle current behavior. For device-dependent rows, record the firmware, provider version, and permissions alongside the result.

| Area | Scenarios to verify |
| --- | --- |
| Home and lifecycle | Manual launch, preferred Home, opt-in Xiaomi fallback, physical Home from another app, reboot, HDMI-CEC, restore original Home, surface recreation, launch and return |
| Navigation | Initial Favorites focus, toolbar Down, empty/hidden shelves, stable focus during refresh, modal restoration, Back, rapid D-pad repeats, single activation on long Select |
| Apps and settings | Leanback app inventory, icons, app drawer, pin/unpin/reorder, package changes, UI scale, glow, home-row ordering and visibility, system permission and settings actions |
| TV listings | Timestamped Watch Next, separate Stremio Continue Watching, SmartTube Recommended, publisher artwork and deep links, denied permission, absent publishers |
| Jellyfin | Android Watch Next publication, progress and labels, playback intent, return to Home, and behavior when the app publishes no eligible entry |
| TMDB | Unambiguous match and ambiguous rejection, original artwork while pending or on failure, match/miss expiry, weekly Trending Movies and TV, movie offer filter, details and rating, conditional Open in Stremio, credits, missing token |
| Artwork and presentation | Visual check against reference captures, fonts, icon and hero fallbacks, ambient glow toggle, rapid focus without stale hero, cached navigation without flashing, bounded memory |
| Offline and recovery | Startup from cache, local app launch, isolated provider failure, process death, existing launcher preferences and supported provider settings after upgrade, recovery launcher |

## Scope and tracking

Record the build identifier, relevant checks, observed device behavior, and remaining gaps as each milestone lands. Verify reversible changes with the smallest check that demonstrates the behavior and reuse existing coverage where it answers the question. Use direct TV testing for launcher routing, lifecycle, real provider playback, and release acceptance. Repeat a check when a relevant change or inconclusive result warrants it. Diagnose blocked checks promptly, request the specific access needed through the available approval mechanism, and continue independent work while access is pending.

Carry each slice through integration and verification, and deploy to the TV when in scope and authorized. Before cutover, apply the stricter upgrade and rollback checks in milestone 4. Keep SQLite, a unified catalog, recommendations, custom renderer extensions, Nix, and extra automation out of the critical path unless measured needs or feature parity make them necessary.
