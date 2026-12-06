# Performance pass plan (Rust launcher)

Status: planning document, no code changed yet. Consolidates the static analysis
of commit `e129922` with external review feedback. The goal is a single
dedicated optimization sprint on the Xiaomi MiTV AFMU0 (Mali-G310, ARMv7)
before further feature work.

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

## Findings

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

## Suggested attack order

1. **1c, 1f, 2** — index catalog entries, skip zero-distance scroll work, and
   settle the hero to one artwork layer.
2. **1a/1b** — springs only for focused and exiting cards, visual scaling,
   and horizontal windowing of the shelf element tree.
3. **1d/1e and artwork priority** — gate Home artwork by route, prioritize
   the active hero, cache artwork requests, and index drawer search.
4. **3** — reduce snapshot churn, reuse the client and match cache, and
   throttle cache trimming.
5. Profile on the TV (frame times, overdraw, idle frames) against the targets
   table before deciding whether renderer or backend work is warranted.

Record measurements, device observations, and remaining gaps in
`screenroom/preview/README.md` as items land.
