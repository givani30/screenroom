# Performance pass plan (Rust launcher)

The findings below describe the baseline at `e129922`. The performance pass
covers the Xiaomi MiTV AFMU0 (Mali-G310, ARMv7). See the preview README for
measured results and open acceptance targets.

## Context

Rust removes categories of overhead but does not automatically produce a
faster rendering pipeline. The Kotlin launcher benefits from a mature,
Android-optimized graphics stack; the Rust build runs on a comparatively
experimental GPUI Android port (frame scheduling, texture management, driver
behavior all less proven). None of that excuses per-frame waste we control in
our own code — the findings below are all in our tree, statically verified
against the source.

What landed in `e129922`: spring-based focus animations, eased horizontal and
vertical scrolling, hero crossfade, title fade, hero backdrop layout fix,
personal-build TMDB token config, and removal of the direct Jellyfin
integration (~900 lines gone).

## Targets for the sprint

| Metric | Target |
| --- | --- |
| Frame time at 60 Hz | ≤ 16.67 ms |
| Frame time (preferred) | ≤ 12 ms |
| Idle rendering | No unnecessary frames |
| Focus animation | No unrelated layout recalculation |
| Settled hero | One artwork layer |
| Off-screen cards | Virtualized or culled |
| D-pad responsiveness | At least equal to Kotlin |
| Memory consumption | Below Kotlin baseline |

## Implementation

- Home uses indexed catalog and app lookups, cached drawer search strings and
  artwork requests, and a shared horizontal viewport window for cards and tile
  requests. Lightweight placeholders preserve the scroll handle's item indices.
- Shelf cards keep a fixed size. Only the focused and most recently exited
  cards run a focus spring, which animates the focus ring and illumination.
  Boundary repeats and settled scrolls skip animation work.
- The hero retains the last image while a replacement is pending. A settled
  scene draws one artwork layer. App and toolbar focus, or a failed replacement,
  use Earth. A hero slot is reserved independently of tile prefetch, and
  changing focus cancels stale hero work.
- The drawer uses the warm inventory. Package events refresh apps and artwork.
  Equivalent listing snapshots skip shelf rebuilding. The scoped TV provider
  query hid both Watch Next and SmartTube rows on the Xiaomi. The working
  preview uses the provider's default projection and filters in Rust.
- TMDB refreshes at startup and foreground return. TV and movies publish
  independently, and Sources reports refresh failures. Requests share a
  transport and keep the parsed match cache in memory.
- Disk trimming runs when the artwork cache reaches its file or byte budget.
  The clock updates at minute boundaries in a dedicated view.
- The renderer allocates path targets only for scenes using paths, keeps
  unchanged uniforms on the GPU, and moves gradient coordinate calculations
  and common rectangular sprite setup to the vertex stage.

## Results on the Xiaomi

The Vulkan renderer changes produced the clearest measured gain. In paced
Favorites profiling, median time inside `QueuePresentKHR` fell from 62.7 ms
before the shader changes to 23.7 ms after moving gradient coordinates to the
vertex stage. It reached 13.8 ms in a later run after the image and opacity
fast paths and the attachment clear for opaque backdrops. This measures the
presentation call. Displayed frame intervals in the ten-key run still had a
33 ms median, compared with 66–86 ms for most frames on the installed Rust
baseline and around 16 ms for most Kotlin frames.

- Both launchers produced zero frames in the five-second idle sample.
- The eight-key Favorites test estimated median input-to-display latency at
  63.4 ms for Rust and 58.0 ms for Kotlin. The slowest presses were 125.3 ms
  and 68.9 ms, respectively. A shallower swapchain raised the Rust median to
  92.0 ms, so the original queue depth was restored.
- PSS varied with the workload. Rust used 117 MiB versus Kotlin's 130 MiB
  after the ten-key run, and 148 MiB versus 102 MiB in paced Favorites
  navigation. Memory parity remains open.
- The packaged ARMv7 native library shrank from 21.68 MB to 19.31 MB after
  release profile tuning and the later shader changes. Startup samples varied
  too much to establish a speedup.
- The TV build loaded both Trending shelves automatically. Horizontal
  scrolling, media hero and details, Earth fallback, and the app drawer were
  exercised. The Linux fixture and workspace tests passed.

The [preview device notes](screenroom/preview/README.md#launcher-performance-pass)
record the workload, build hashes, and measurement limits.

## Remaining work

1. Package and test the shorter focus spring on the TV. The candidate passed
   the Linux fixture check and compiled for ARMv7. Packaging stopped before
   deployment. Compare the number of frames emitted after a single keypress
   and check that rapid reversals keep the focus treatment legible.
2. Repeat the same paced and rapid D-pad sequences on both launchers. Capture
   input-to-display tail latency and sustained presentation intervals. The
   16.67 ms frame target and Kotlin responsiveness parity remain open.
3. Compare PSS after repeated navigation and launch/return with matching
   populated shelves. Repeat cold starts to separate startup variance from
   release profile effects.
4. Verify a failed hero replacement on the TV alongside cached transitions
   and app/toolbar fallback. Check that the retained image clears to Earth
   once the replacement fails.

## Next performance experiments

Use the [verified release trace](screenroom/preview/README.md#verified-release-trace)
as the comparison point. At 59.94 Hz, the refresh budget is 16.68 ms. Rust
landed 51/103 active hero intervals within one refresh, with a 33.4 ms median.
Median GPUI preparation was 8.5 ms. The longest measured renderer call was
present at 12.0 ms median, while command encoding and queue submission
together had individual medians below 1 ms.

1. ~~**Cull vertically offscreen shelves.**~~ **Tried and rejected.** The
   implementation preserved each row's measured footprint and scroll index,
   kept focused and exiting rows live with 10 rem of overscan, and was
   pixel-identical to the baseline across all Linux fixture states (heights
   560 and 300, including rapid reversals, long scrolling, Compact scale, and
   focus restoration). On the Xiaomi it engaged (the row below the viewport
   was culled persistently) but median preparation did not fall — 8.4 and
   11.3 ms against the 8.1–8.5 ms baseline over two traced hero runs — while
   the one-refresh share dropped from 48–50% to 39–40%, key-to-display rose
   from 102.6 to 111.7–114.0 ms, and the present-to-buffer-ready p90
   worsened from 4.5–7.2 ms to 33–36 ms. Preparation is only about a third
   of the 25.1 ms frame callback, so removing card construction for the
   one cullable row does not pay for the added churn. The change is reverted;
   the patch is preserved in the session notes.
2. ~~**Compare a SurfaceView host against the NativeActivity window.**~~
   **Tried, wait follows the new surface — host migration stopped.** The
   opt-in `SurfaceHomeActivity` renders the same Vulkan scene through GPUI
   Mobile's process-lived `android::host` into a separate SurfaceFlinger
   layer. In a same-APK paced-hero A/B (two runs per arm), one-refresh share
   was 37% on the SurfaceView against 36–38% on the NativeActivity control,
   median spacing stayed 33.4 ms, present stayed at a 14.3–14.4 ms median,
   and input-to-display did not regress (104.2 vs 108.8 ms). The trace shows
   the same long `waitForever` inside
   `QueuePresentKHR > queueBuffer > queueBuffer` on both arms, now on the
   SurfaceView's BLAST queue. The wait is the Vulkan producer's buffer-queue
   backpressure, not the activity window's surface. Details in
   [the preview README](screenroom/preview/README.md#surfaceview-host-tried-no-cadence-gain).
   Pass 2 should therefore start from GPU timestamps on the existing Vulkan
   path: determine whether reducing GPU work can shorten the fence wait the
   present call absorbs.

Run the following passes in order. Pass 1 changes what the GPU receives
and may change when buffers become available. Start Pass 2 from the
accepted Pass 1 build, or from the verified control if the caching
candidate is rejected. Capture the handoff measurements on that build
before choosing a scheduling or presentation change.

### Constraints for both passes

- Prioritize Screenroom's performance on the Xiaomi. Make structural
  changes where the workload justifies them. Keep changes specific to
  Screenroom and its local dependencies.
- Keep the Linux fixture usable for routine layout, animation, and visual
  checks where practical. Batch changes into meaningful checkpoints and
  deploy to the TV when the result answers a device-specific question.
- Preserve resolution, image quality, animation behavior, functionality,
  and responsiveness. Use matched visual captures and exercise navigation,
  rapid reversals, layout changes, and launch and return.
- Compare optimized ARMv7 release builds on the same TV with the same
  scene, artwork, output mode, and input sequence. Verify the signed APK
  and installed APK hashes, the renderer and the measured surface layer.
  Use the existing benchmark for paced Favorites, paced hero, rapid hero,
  and idle. Compare with the verified Rust control and use Kotlin as a
  same-device reference.
- Judge improvements by actual presented frames, missed refreshes,
  frame-time distributions, input-to-display latency, GPU workload,
  and memory. Record medians and tail behavior. Repeat a comparison
  when the gain is close to run-to-run variance. Label CPU submit and
  present spans as host-side measurements and state any limitations in
  GPU or latency measurement.

### Pass 1 — GPU-side caching and composition

The Xiaomi checkpoint retained stable foreground batches during media
hero transitions. The measured median GPU render time fell from 23.7 to
18.4 ms in paced hero navigation. The median presentation interval fell
from 33.4 to 16.7 ms and the p95 stayed at 33.4 ms. Start Pass 2 with
this build and investigate the remaining GPU and presentation tails.
The [preview device notes](screenroom/preview/README.md#gpu-foreground-caching-pass-1)
record the APK, cache footprint, and comparison.

Retain rendered GPU content that can be reused across frames. Start with
populated Home during hero fades and focus transitions. Separate shelves,
posters, and text that stay static from content that changes frequently.
Animate opacity, position, and scale from retained textures where that
reduces total work and preserves sampling, clipping, and compositing.

Choose layer boundaries by update frequency, overlap, and texture cost.
Use the simplest implementation that demonstrably reuses rendered pixels
on this workload. Modify Screenroom and its local GPUI renderer where
necessary. Keep the implementation private to the paths that use it.
Account for the cost of cache fills, passes, copies, blending, and
overdraw when deciding which content to retain.

Invalidate cached pixels when their inputs change, including artwork
arrival, text and progress updates, style or focus changes, scale,
viewport, and clipping changes. Track texture bytes and bound retention.
Release or rebuild resources on eviction, resize, and renderer or device
recreation. Exercise warm reuse as well as cold fills and invalidation
while navigating.

At the device checkpoint, show that unchanged content reuses rendered
pixels and quantify the net change in GPU workload, frame preparation,
presented intervals, missed refreshes, input latency, and memory.
Capture both cached hero switches and navigation that invalidates layers.
Record the accepted build, cache footprint and behavior, and remaining
frame-time costs for Pass 2. If the candidate adds memory or compositing
cost without a useful measured gain, record the result and restore the
control before handing off.

### Pass 2 — Presentation and frame scheduling

On the Xiaomi, GPU completion is the main dependency delaying buffer
readiness. Rapid hero rendering takes about 19 ms per frame against a
16.68 ms refresh budget. Paced hero and Favorites have GPU p95 times
above 50 ms. The contribution of individual rendering layers and the
cause of the longer tail remain unmeasured.

The retained changes are fence-to-display tracing and the Continue Watching
artwork fix. The artwork fix avoids the publisher-to-TMDB swap on warmed
entries and reduced frames drawn in paced hero navigation. GPU p95 remained
above 50 ms. Mailbox missed more refreshes, the FIFO worker shifted waiting
into acquire without a repeatable cadence gain, and sprite clipping failed
to improve all workloads consistently. The three experiments were removed.
[Xiaomi Pass 2 captures](screenroom/preview/README.md#presentation-and-frame-scheduling-pass-2)

Pass 2 is paused. When it resumes, replay a fixed scene and input sequence
on the Xiaomi. Compare full rendering with diagnostic runs that omit one
layer at a time: backdrop, tint, and foreground. Measure the first few
frames after idle and the sustained frames separately. Use the result to
choose an optimization, then verify cadence with the full visual workload.

Use the Pass 1 handoff to identify where the next frame loses time. Follow
input and frame demand through CPU preparation, swapchain acquisition,
GPU submission, buffer readiness, presentation, and display. Examine
buffer reuse, frames in flight, fence dependencies, VSync alignment,
and how queued work affects D-pad delivery and input-to-display latency.
The earlier present call measured 12.0–13.1 ms at the median. Treat that
as historical evidence and confirm which waits remain after Pass 1.

Use the existing phase trace first. Add GPU timestamps or fence and
buffer correlation when needed to distinguish GPU execution, swapchain
backpressure, and compositor handoff. Test a targeted change to the
identified dependency, buffer lifetime, scheduling decision, or surface
path. Local GPUI, Vulkan, and Android backend changes are in scope.
If work moves across threads, verify that the underlying wait is removed
from the frame's critical path and that buffering and input latency
improve. Keep frame demand event-driven when idle.

Accept changes that improve actual display cadence and missed refreshes
while preserving input responsiveness, including tail latency and rapid
reversals. Check for waiting shifted into acquisition, deeper queuing,
or a higher submit rate with the same display cadence. If the surface
path changes, exercise recreation, background and return, IME, and
accessibility before making it the default.

### Pass 3 — GPUI Home rendering

**Recommendation.** Compare two ways of drawing one complete Home interaction
on the Xiaomi before investing in another general renderer change. Pass 1
moved paced hero from 51/104 to 79/112 one-refresh intervals by changing
what gets drawn. Favorites still draws directly: the early cache trial
filled nine times for one hit.

1. **Give GPUI Home a retained scene with explicit moving parts.** Keep GPUI
   layout and input handling. At layout or content change, produce stable
   shelf geometry, artwork handles and text runs; on animation ticks update
   just scroll offsets, the entering/exiting focus treatments, title and
   fade progress. Keep focus out of resting card content so moving it does
   not invalidate a row. Reuse geometry or small bounded surfaces where
   their lifetime justifies it. This targets Favorites as well as hero and
   avoids inferring stability from consecutive renderer batches. It can
   save preparation yet still shade too many pixels. Check GPU time and
   displayed frames before expanding the scene to other routes.
2. **Fuse backdrop composition into a single draw.** A smaller independent
   option if fixed-scene attribution implicates the backdrop: sample the two
   cropped hero images, apply the current blend and tint in one fragment
   operation, and draw the result at output resolution. Use one image at
   rest. Validate crop, color space, gradient, Earth fallback and interrupted
   fades against the existing output. This can remove overlapping draws;
   the two texture reads during a fade remain. It has limited scope if the
   worst frames are first-frame wakeups or foreground cache fills.

**Decision sequence.** First replay identical populated content and D-pad
timings on the current release and Kotlin reference. Separate the first
frame after idle from sustained motion, using the existing fence trace.
On the Rust build, replay the sequence with backdrop, tint and foreground
omitted one at a time. Prioritize a retained scene if redrawing stable
foreground content accounts for missed refreshes during focus or scroll.
Prioritize backdrop fusion if backdrop and tint dominate hero frames.
Validate the selected change against the Rust control with all layers visible.

Use the existing paced Favorites, paced hero, rapid reversal and idle
workloads at 1080p. Record first visible focus response, input p90, missed
refreshes, display interval distribution and PSS for control and candidate. Report GPU
timing only where comparable. Require a repeatable reduction in misses
across the affected workloads with preserved visuals, input tails and idle
behavior before adoption. Keep the 16.68 ms display and 12 ms p95 GPU
headroom targets separate.

Backdrop fusion reduced misses in all three Xiaomi workloads, including
the paced replay and rapid reversal repeats. GPU p95 and input tails
improved, with remaining cadence and GPU headroom gaps.
[Xiaomi Pass 3 captures](screenroom/preview/README.md#gpui-home-rendering-pass-3)

### Pass 4 — Post-Pass-3 experiments

Pass 3 data on the Xiaomi shows Rapid Hero (continuous 2-image crossfade)
already near the 12 ms headroom target at **12.9–14.7 ms GPU p95**, whereas
**Paced Hero jumps to 31.2 ms GPU p95** and **Favorites (1-image Earth
backdrop, no foreground cache) jumps to 43.9 ms GPU p95**, with first-visible
focus response at **96–100 ms** versus Kotlin's **62 ms** and PSS at
**157–194 MiB** versus **102–130 MiB**. The Pass 4 experiments target those
remaining gaps:

1. **Mali DVFS cold-wakeup mitigation (ADPF).** Wire `APerformanceHintManager`
   via `dlsym` (API 33+, opt-out via `debug.screenroom.adpf=0`) to report frame
   work durations and fire a boost hint on `KeyDown` after idle so PowerHAL
   ramps clocks before `Home::render` and Vulkan submit; verify Mali `devfreq`
   frequencies during paced vs rapid runs.
2. **Eliminate zero-progress Frame 1.** Seed `HeroFade`, `start_pending_scrolls`,
   and `focus_spring` by one refresh step (~16 ms) so Frame 1 after a D-pad
   press renders visible focus, fade, and scroll progress instead of burning a
   cold frame at `t = 0`.
3. **Pre-bake media card scrims & rounded corners + fix `shaders.wgsl`
   opacity-only gradient gate.** Bake the 42%→100% bottom scrim and
   rounded-corner alpha into the `320×180` BGRA tile decode pass (collapsing 3
   rounded SDF / `pow(2.4)` draws into 1 `plain` sprite draw), and lift the
   opacity-only gradient fast path out of `if (unrounded && no_border)` in
   `shaders.wgsl` so `focus_ring` and fallback cards skip
   `srgba_to_linear(pow(..., 2.4))`.
4. **Upgrade fused backdrop & Earth asset.** Downsample `backdrop.jpg`
   (`1700×1131` → `960×639` on Android, cutting ~11 MiB PSS and 3.7× texture
   fetch footprint on Favorites); disable blending (`blend: None`) on the opaque
   fused backdrop, split into branchless 1-image and 2-image pipelines, and
   hoist normalized UVs and tint alpha into `@vertex` varyings (removing
   per-fragment `textureDimensions` and divisions).
5. **Fix `retained.rs` pipeline recompilation & per-frame byte copying.**
   Persist the composite `RenderPipeline` across layer evictions and
   `HERO_VISIBLE` toggles, and replace per-frame `Vec<u8>`/`Arc<[u8]>` instance
   copies with fixed-size 128-bit content hashes.
6. **Input, CPU prep, and ARMv7 NEON cleanup.** Short-circuit JNI
   `new KeyEvent()` in `unicode_char_for_key_event` for non-character
   D-pad/navigation keys, isolate `HeroTitle` into its own `Entity` (like
   `Clock` and `HeroBackdrop`), and enable `-C target-feature=+neon` for
   `armv7-linux-androideabi`.
7. **Follow-up candidates (deferred until measured after items 1–6).** Opaque
   (`blend: None`) card-interior pipeline for Mali Forward Pixel Kill, hoisting
   `focus_ring` overlays out of resting shelves to unlock foreground caching on
   Favorites, and planar YCbCr 4:2:0 (`R8Unorm` + `Rg8Unorm`) hero backdrops if
   backdrop bandwidth still dominates.

**Pass 4 measured outcome on Xiaomi (`ea9d9cfd...`):** Rapid Hero reached
**91/92** one-refresh intervals (`16.7 ms` active p95, `1` missed refresh) with
**7.8 ms median / 8.0 ms p95 GPU render time** (meeting the 12 ms GPU p95
target) and `154.6 MiB` PSS. Favorites moved from `43.9 ms` to **17.9 ms GPU
p95** (`145/151` one-refresh, `16.7 ms` active p95, `6` misses, `117.1 MiB` PSS,
`52.6 ms` input median, `46.8 ms` first-after-idle callback-to-display). Paced
Hero moved from `31.2 ms` to **23.4 ms GPU p95** (`139/147` one-refresh, `8`
misses, `67.2 ms` input p90). All three workloads emitted zero idle frames. An
ADPF A/B (`debug.screenroom.adpf=0`) left GPU p95 unchanged (`18.0 ms`
Favorites, `23.4 ms` Paced Hero), showing Mali GPU DVFS still accounts for the
remaining paced-only 18–23 ms GPU p95 tail. See
[Xiaomi Pass 4 captures](screenroom/preview/README.md#pass-4).

### End-to-end acceptance

The target is one new frame per refresh while visual changes are active
at 59.94 Hz, with zero unnecessary idle frames. Once base cadence is
stable, quantify the margin for additional effects using GPU frame-time
tails or the incremental cost of a representative effect. The working
base-scene target is about 12 ms at p95 against the 16.68 ms refresh
interval. Verify the effect in the same workload before claiming usable
headroom. Record build identities, measured improvements, rejected
experiments, and any target still open.

## Baseline findings

Ordered by expected impact on the device. All references are to the tree at
`e129922`.

### 1. Per-frame costs in the render path (high)

Everything in `Home::render` (`crates/screenroom-ui/src/lib.rs:1290`)
re-executes on every animation frame: eased scrolls (`advance_scroll` calls
`cx.notify()` per frame, `lib.rs:787`), focus springs, hero/title crossfades,
while the 30 s clock (`lib.rs:199`) causes a separate periodic invalidation.
The costs below compound during animation.

#### 1a. Unvirtualized shelves with a spring per card

`lib.rs:1550` renders every item of every shelf with no culling, and `card()`
(`lib.rs:1077`) constructs a new `SpringAnimation` (`focus_spring`,
`lib.rs:76`) for **every** card on **every** frame, focused or not. With ~5
shelves × 20 items plus two TMDB rows that is 100+ spring objects, closures,
`format!` element ids, and `label.to_owned()` allocations per frame —
sustained for the full 220 ms scroll/focus tween.

Fix: only attach the spring when focused (or recently focused), and window the
element tree to the visible horizontal range. `prepare_artwork`
(`artwork.rs:270`) already computes a 7-item window for artwork; the element
tree does not reuse it.

#### 1b. Layout-based focus scaling

`lib.rs:1189`:

```rust
card.w(rems(width * scale))
    .h(rems(width * 9.0 / 16.0 * scale))
```

Card scaling changes the card's *layout dimensions* each frame instead of
applying a visual transform to an already laid-out card. Nuance: the outer
wrapper keeps the resting footprint, so the row does not reflow — but the
inner card's layout still recomputes every frame of the tween. Prefer a
render-time transform/scale on the settled layout.

#### 1c. `Catalog::entry` allocates a `String` per comparison

`catalog.rs:78` does `find(|entry| entry_id(entry) == id)` and `entry_id`
`format!`s a fresh `String` for every entry probed. It is called per shelf item
per render for labels (`lib.rs:1621`) and again per tile in `prepare_artwork`.
With ~40 catalog entries × ~100 items that is thousands of string allocations
per frame. The shelf item ids already *are* the `tmdb:<kind>:<id>` strings —
build a `HashMap<String, Entry>` (or key by `(kind, id)`) when the catalog
refreshes instead.

#### 1d. `prepare_artwork` rebuilds request keys every render

`artwork.rs:270`: up to ~35 tile/hero requests per frame each clone URL strings
(`listing.artwork.clone()`; `Entry::tile_artwork()` `format!`s fresh TMDB
URLs), dedup via `Vec::contains`, then BTreeMap lookups keyed by an owned
`Request`. Cache the resolved `(id, hero) → Request` map and invalidate on
catalog or listings changes, and when an async TMDB match changes the focused
hero's candidate URLs. Gate Home artwork preparation to `Route::Home`. It
currently runs in All Apps and Settings as well, while Details has its own path.

#### 1e. Drawer: `matching_apps` lowercases every label every frame

With the drawer open, `lib.rs:1709` collects matches per render;
`Launcher::matching_apps` (`launcher.rs:151`) allocates a lowercase copy of
the query **and** of every app label per call. Hundreds of `String`
allocations per frame on a device with a large app inventory. Precompute a
lowercase search index in `replace_apps` (or cache the match result and
invalidate on query/app changes). The query is also lowercased twice
(`lib.rs:1375` and again inside `matching_apps`).

#### 1f. Settled scroll offsets can schedule an animation

For a fully visible tile, `scroll_to_focus` (`lib.rs:690`) uses the current
offset as its target. `queue_scroll` (`lib.rs:743`) checks for duplicate active
targets but still starts an animation from an already settled offset. This
can cause full Home invalidations when a D-pad press or boundary repeat moves
nothing. Skip settled targets and retarget in-flight work from its current
offset.

### 2. Hero crossfade overdraw (high)

`MediaArtwork::previous_hero` (`artwork.rs:49`, set at `artwork.rs:323`) keeps
the previous hero image as the base layer and **is never cleared after the
230 ms crossfade finishes**. `lib.rs:1313` still maps it to the base layer, so
once the incoming hero is fully opaque the app keeps drawing two full
backdrops — the exact case where overdraw hurts most on a Mali GPU.

Fix: draw the base during the transition, then release the outgoing image and
omit the base once the incoming hero is opaque. Clearing `previous_hero` alone
still draws Earth underneath because the base layer is unconditional
(`lib.rs:1330`, `:1401`). With no media hero, Earth is the sole artwork layer.
The base spans up to 79% of the viewport, so confirm the settled scene
contains one artwork image. Distinguish a media request that is still loading
from a focus target with no hero request. `prepare_artwork` retains
`displayed_hero` in both cases today, so moving to an app or the toolbar can
keep rendering the previous title's artwork instead of returning to Earth.

### 3. I/O and event paths (medium)

- **Focused heroes wait behind stale prefetch.** Heroes and tiles share two
  request slots (`artwork.rs:68`). Each request can try up to six candidates
  in sequence. Old jobs keep their slots after focus moves. Reserve capacity
  for the active hero or let it preempt stale work, with deduplication and
  bounded cancellation during rapid repeats.
- **Warm refreshes rebuild app and TV listings snapshots.** Activation
  refreshes apps and listings (`lib.rs:155`) and drawer open refreshes apps
  again (`lib.rs:456`). `HomeActivity.launcherSnapshot` passes up to 48
  Base64 artworks through JNI. Rust parses, decodes Base64, and hashes them
  again even when GPUI reuses unchanged artwork by content ID. Use the warm
  inventory for drawer open and refresh artwork when packages or artwork
  change. `TvListings.kt:33` queries complete tables with a null projection
  before filtering columns locally. Narrow the projection and scope where
  supported, preserving ordering and cached fallback.
- **New `reqwest::Client` per TMDB operation.** Every `refresh_catalog`,
  `open_catalog_details`, and `match_focused_media` calls `Tmdb::new`, which
  builds a fresh client (`screenroom-media/src/lib.rs:28`) — new connection
  pool and TLS handshake each time. Artwork downloads already do this right
  (`screenroom-media/src/artwork.rs:5` caches one static client). Cache the
  `Tmdb` client keyed by token; invalidate on token save.
- **`match_focused_media` re-parses the whole match cache per focus change**
  (`catalog.rs:455`): each focus move across a non-recommended listing does a
  JNI `readCatalogMatches` + full `MatchCache` JSON parse (up to 256 records),
  then re-serializes and saves it. Keep the parsed cache in memory and persist
  on mutation only.
- **`store_artwork` trims the entire cache directory on every write**
  (`artwork.rs:230`): under a global static mutex it `read_dir`s + `stat`s
  every file and sorts, per stored image. Move the trim to a periodic or
  every-N-writes pass.
- **Linear scans in the render loop.** `Launcher::app` (`launcher.rs:148`) is
  called per shelf item per render; `is_pinned` per drawer tile. A
  `HashMap<&str, index>` built in `replace_apps` makes these O(1).

### 4. Idle and low-impact items (low)

- 30 s clock timer notifies the whole `Home` entity (`lib.rs:199`) → full tree
  re-render twice a minute. If frame budgets stay tight after the high items,
  isolate the clock into its own entity. Cache the formatted clock string
  between minute boundaries instead of `chrono` formatting per render
  (`lib.rs:1297`).
- `sync_shelves` deep-clones all shelves into `navigation.replace_shelves`
  (`lib.rs:336`) and `Catalog::shelves()` regenerates `entry_id` strings each
  call. Fine at current call frequency (refresh/settings changes only); keep
  an eye on it if callers change to per-keystroke.
- `restore_favorites` is O(n²) `contains` (`launcher.rs:104`) — n is tiny,
  leave it.
- `BTreeMap` for `listings`/`app_artwork`/`horizontal_scroll` where a
  `HashMap` would be slightly faster — immaterial at these sizes.
- **No `[profile.release]` tuning** for the Android `cdylib`. `lto = "thin"`,
  `codegen-units = 1`, `strip = true` typically shave cold-start and binary
  size on device. Measure before/after, don't blind-ship.

### 5. Unknown / external (no code fix available yet)

**GPUI Android renderer maturity** (`gpui-pre` wgpu backend): frame pacing,
texture upload paths, and driver interactions may be inefficient independent
of our code. This is the "unknown" bucket — verify on device with profiling
before blaming app-level code. The `configure_graphics_backend`
(`android.rs`) Vulkan/GLES switch could support a future comparison. Forced
GLES produced a black screen on this Xiaomi. Use the working Vulkan path for
the current baseline and compare it with optimized Kotlin on the same TV.

## What is already done right (do not re-litigate)

- All JNI, JSON, base64, image decode (4096 px / 48 MB limits), and disk cache
  work runs off the UI thread via `spawn_blocking` on a 2-worker tokio runtime.
- Decode downsamples hero (960×540) and tiles (320×180) before GPU upload;
  evicted images go through `window.drop_image`.
- Bounded caches throughout: 4 hero + 40 tile images, 256 match records, 100
  availability outcomes, 80 files / 48 MB on disk; artwork candidates ≤ 6;
  trending availability requests `buffer_unordered(5)`; ≤ 2 concurrent artwork
  loads.
- 200 ms debounce + abort-on-supersede in `match_focused_media` prevents
  request storms during fast focus movement.
