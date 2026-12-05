# **Screenroom v2 — Rust + GPUI**

**Engineering objective:** build a production-quality, remote-first, GPU-accelerated television interface with deterministic navigation, sophisticated artwork presentation and minimal runtime overhead on inexpensive Android TV hardware.

I would approach this as a deliberate rearchitecture of Screenroom, preserving its existing product identity and functionality while replacing the underlying application and rendering architecture.

I've inspected your [current Screenroom repository](https://github.com/givani30/screenroom/tree/f7d525b26eab38f38bd119dd7f3d47669208534a?utm_source=chatgpt.com), including the media repository, backdrop renderer, Android manifest, Home override service and build configuration. This plan is therefore based on your actual application, rather than a generic Rust GUI architecture.

## **1. Architectural principles**

- **Rust-first:** application state, navigation, provider integrations, caching, artwork management and UI.
- **GPUI-native:** use GPUI's existing rendering, layout, text and event infrastructure rather than developing an entire graphics engine.
- **Thin Android compatibility layer:** retain Kotlin where Android platform APIs genuinely require it.
- **Platform-independent core:** develop and test most of Screenroom on Linux, while supporting Android TV as the primary deployment target.
- **Deterministic behavior:** explicitly define navigation, lifecycle and animation semantics rather than relying on framework heuristics.
- **Feature parity:** the final product must retain the functionality of the current Kotlin version.

This is a full-product architecture, not a reduced proof of concept.

## **2. Complete technology stack**

| Layer                   | Technology                      | Responsibility                        |
| ----------------------- | ------------------------------- | ------------------------------------- |
| Primary language        | Rust                            | Application logic and UI              |
| UI framework            | GPUI                            | Layout, rendering, events, components |
| Android backend         | `gpui-mobile`                   | Android platform implementation       |
| Graphics API            | `wgpu`                          | Vulkan, with OpenGL ES fallback       |
| Custom shaders          | WGSL                            | Ambient glow, gradients, transitions  |
| Android integration     | Kotlin + JNI                    | System services, intents, permissions |
| Async runtime           | Tokio                           | Network requests and background tasks |
| HTTP client             | `reqwest` + rustls              | Provider APIs and artwork retrieval   |
| Serialization           | `serde`, `serde_json`           | API responses and configuration       |
| Database                | SQLite + `rusqlite`             | Persistent metadata and cache index   |
| Image processing        | `image`, `fast_image_resize`    | Decoding, resizing and preprocessing  |
| Colour extraction       | `palette` + quantization        | Artwork-derived ambient colours       |
| Memory caching          | `moka`                          | Bounded in-memory caches              |
| Logging                 | `tracing`                       | Structured runtime instrumentation    |
| Error handling          | `thiserror`, `anyhow`           | Typed errors and diagnostics          |
| Testing                 | `proptest`, `insta`, `wiremock` | Navigation, state and provider tests  |
| Benchmarking            | Criterion, Perfetto             | CPU and frame performance             |
| Build system            | Cargo, cargo-ndk, Gradle        | Native libraries and APK packaging    |
| Development environment | Nix flake                       | Reproducible development toolchain    |

These are proposed dependency choices. Exact versions must be selected together, particularly for GPUI, its platform backend and wgpu.

### **GPUI dependency strategy**

There is one important complication: the new [official GPUI repository](https://github.com/zed-industries/gpui?utm_source=chatgpt.com) still contains only a placeholder README as of December 5, 2026.

However, [gpui-mobile](https://github.com/itsbalamurali/gpui-mobile?utm_source=chatgpt.com) already documents support for:

- Android ARM64, API 26 and later.
- Vulkan and OpenGL ES 3.0 rendering.
- Hardware keyboard input.
- Native Android activities.
- Text rendering through cosmic-text and swash.
- Custom Android activity hosts and IME integration.&#x20;

  [image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

  GitHub+1



I would maintain a pinned, compatible set of GPUI and gpui-mobile revisions, with a small Screenroom-specific fork if necessary.

Do not depend on floating Git branches. GPUI's evolving platform APIs would otherwise become a recurring maintenance problem.

## **3. System architecture**

## **Screenroom UI**

GPUI · Rust

Home screen

Catalog details

Application drawer

Settings

Search & discovery

Source management

Actions · State snapshots · Events

## **Screenroom Core**

Platform-independent Rust

**State engine**

Application state

**Navigation engine**

Spatial focus

**Content engine**

Media aggregation

**Animation engine**

Transition state

**Asset manager**

Artwork lifecycle

**Configuration**

User preferences

**Data & services**

Tokio · SQLite · HTTP

TMDB

Jellyfin

Provider registry

Artwork caches

**Platform adapter**

JNI · Kotlin

Installed apps

TV listings

Android lifecycle

Secure storage

### **Platform rendering backend**

GPUI Mobile / Desktop

**Android TV**

Vulkan / GLES

**Linux desktop**

Development & testing

The key architectural decision is that **GPUI is responsible for presenting Screenroom, not defining its application behavior.** Navigation, content organization and business logic should remain independently testable Rust code.

## **4. Repository structure**

I would retain the current repository and introduce a dedicated `v2` development branch, with a Cargo workspace structured approximately as follows:

```
screenroom/
├── Cargo.toml
├── Cargo.lock
├── rust-toolchain.toml
├── flake.nix
├── crates/
│   ├── screenroom-core/
│   │   ├── state/
│   │   ├── actions/
│   │   ├── navigation/
│   │   ├── models/
│   │   └── config/
│   │
│   ├── screenroom-ui/
│   │   ├── screens/
│   │   ├── components/
│   │   ├── layout/
│   │   ├── animations/
│   │   └── theme/
│   │
│   ├── screenroom-artwork/
│   │   ├── decode/
│   │   ├── cache/
│   │   ├── palette/
│   │   ├── textures/
│   │   └── shaders/
│   │
│   ├── screenroom-media/
│   │   ├── providers/
│   │   │   ├── tmdb.rs
│   │   │   ├── jellyfin.rs
│   │   │   └── tv_listings.rs
│   │   ├── catalog/
│   │   ├── matching/
│   │   └── aggregation/
│   │
│   ├── screenroom-storage/
│   ├── screenroom-platform/
│   ├── screenroom-android/
│   └── screenroom-desktop/
│
├── android/
│   ├── app/
│   │   └── src/main/
│   │       ├── kotlin/
│   │       ├── res/
│   │       └── AndroidManifest.xml
│   └── build.gradle.kts
│
├── assets/
│   ├── fonts/
│   ├── icons/
│   ├── shaders/
│   └── themes/
│
├── tests/
│   ├── fixtures/
│   ├── navigation/
│   ├── integration/
│   └── screenshots/
│
├── benchmarks/
├── docs/
├── scripts/
└── xtask/
```

The workspace should enforce dependency direction. For example, `screenroom-core` must not depend on GPUI, JNI or Android-specific APIs.

This also makes the project considerably easier for multiple coding agents to work on independently.

## **5. Application state architecture**

I would use a typed, event-driven architecture with a reducer for authoritative application state and GPUI entities for presentation state.

Asynchronous effects return results as new actions. Rendering never waits for networking or artwork decoding.

Conceptually:

```
pub struct AppState {
    pub route: Route,
    pub home: HomeState,
    pub navigation: NavigationState,
    pub settings: Settings,
    pub catalog: CatalogState,
    pub providers: ProviderState,
    pub lifecycle: LifecycleState,
}

pub enum Action {
    Navigate(Direction),
    Select,
    LongPress,
    Back,
    Home,

    OpenDetails(MediaId),
    LaunchApp(AppId),
    LaunchMedia(MediaId),

    FeedUpdated(ProviderId, FeedSnapshot),
    ArtworkReady(ArtworkId, Generation),
    PackageChanged,
    LifecycleChanged(LifecycleState),

    UpdateSettings(SettingsPatch),
}

pub fn reduce(
    state: &mut AppState,
    action: Action,
) -> Vec<Effect> {
    // Deterministic state transitions.
    // Side effects are returned, not executed here.
}
```

The reducer should handle logical state. GPUI should independently own local animation values, element geometry and transient presentation state, so a change in one card does not unnecessarily invalidate the entire application.

## **6. Deterministic spatial navigation**

This is one of the most important parts of the redesign, given the behavior you've already encountered with Compose.

Screenroom should have an explicit logical navigation model using stable IDs rather than relying on whichever elements happen to be rendered at a particular moment.

● Initial focus● Toolbar Down target

The navigation engine maintains:

```
pub struct NavigationState {
    pub focused: FocusId,
    pub row_memory: HashMap<RowId, ItemId>,
    pub modal_stack: Vec<NavigationContext>,
    pub viewport: ViewportState,
}
```

### **Navigation contract**

| Input                   | Required behavior                |
| ----------------------- | -------------------------------- |
| Home                    | Return to Favorites              |
| Up / Down               | Move to adjacent nonempty row    |
| Left / Right            | Move within the current row      |
| Down from toolbar       | Enter first rendered shelf       |
| Up from first shelf     | Enter toolbar                    |
| Select                  | Activate focused element         |
| Long Select             | Open context actions             |
| Back from modal         | Restore exact previous focus     |
| Back from discovery     | Return toward Favorites          |
| Direction at boundary   | Remain in launcher               |
| Focused item disappears | Select nearest valid alternative |
| Feed refresh            | Preserve focus by stable item ID |

The horizontal position can be restored using per-row focus memory, with geometric proximity as a fallback.

**Crucially, focus and scrolling must be separate concepts.** The navigation engine selects the destination immediately; the viewport controller then scrolls and animates to it.

This eliminates the need for fragile patterns such as waiting one frame and hoping a `FocusRequester` has become available.

Property-based tests should verify that every navigation action produces either a valid focus target or an intentional no-op, regardless of shelf ordering, item counts or asynchronous feed updates.

## **7. Rendering and artwork engine**

Your current `BackdropRenderer.kt` generates composited CPU-side bitmaps using Android Canvas, shaders, gradients and palette extraction before displaying them.

For the Rust version, I would change the architecture substantially.

### **Current rendering pipeline**

### **Proposed GPUI rendering pipeline**

Reuse uploaded source textures and animate composition parameters instead of repeatedly rebuilding equivalent artwork.

### **Rendering layers**

Back-to-front compositing order

The artwork subsystem should handle source selection, aspect-ratio-aware cropping, downsampling, colour extraction, cancellation, prefetching and texture eviction.

GPUI's standard image and gradient primitives should be used wherever they provide the necessary functionality. For effects requiring custom shader passes, extend the GPUI renderer through a narrowly scoped integration.

Do not create a second independent wgpu renderer competing with GPUI for the same display surface.

### **Artwork resolution strategy**

| Artwork type          | Initial resolution target |
| --------------------- | ------------------------- |
| Application icon      | 192–256 px                |
| Poster                | 320 × 480                 |
| Landscape thumbnail   | 480 × 270                 |
| Hero backdrop         | 1280 × 720                |
| High-quality hero     | 1920 × 1080               |
| Ambient colour sample | 64 × 36                   |

These are starting budgets, adjustable by device capability and actual displayed size.

Your 4K television does not require every individual card or backdrop texture to be rendered at native 4K resolution.

### **Texture memory**

### **Uncompressed RGBA texture memory**

480 × 270

0.49 MiB

1280 × 720

3.52 MiB

1920 × 1080

7.91 MiB

3840 × 2160

31.64 MiB

Excludes mipmaps, render targets, row alignment and driver allocations.

A single uncompressed 4K RGBA texture consumes approximately 31.6 MiB. Three such textures during a crossfade and prefetch operation would consume almost 95 MiB before accounting for anything else.

Explicit artwork budgets are therefore much more valuable than simply using the highest available resolution.

## **8. Animation engine**

Screenroom should adopt a unified animation system rather than defining arbitrary animation timings inside individual components.

Proposed motion specification:

| Interaction               | Duration   | Behavior                            |
| ------------------------- | ---------- | ----------------------------------- |
| Focus highlight           | 80–120 ms  | Immediate, interruptible            |
| Card scale                | 100–150 ms | Critically damped or eased          |
| Horizontal scrolling      | 120–250 ms | Velocity-aware                      |
| Vertical shelf transition | 150–250 ms | Retargetable                        |
| Hero artwork crossfade    | 200–350 ms | Crossfade from current visual state |
| Ambient colour transition | 350–600 ms | Smooth interpolation                |
| Modal opening             | 150–220 ms | Fade and subtle scale               |
| Hero loading debounce     | 100–150 ms | Latest selection wins               |

I would use an analytically evaluated critically damped spring for scrolling and focus transitions:

\\[ \ddot{x}+2\omega_n\dot{x} +\omega_n^2(x-r)=0 \\]

Unlike restarting an easing animation from scratch, changing the reference \\(r\\) during an ongoing spring transition can preserve position and velocity continuity.

### **Interactive animation model**

Interruptible critically damped spring

Position

Rendered position

Target

00.511.520150300450600

Time (ms)

Natural frequency

**25 rad/s**

Retarget animation after 150 ms

Illustrative normalized position response, not measured Screenroom animation performance.

Repeated D-pad presses should update the target, not start a backlog of animations. This is particularly important for rapid navigation across large media shelves.

## **9. Provider and content aggregation architecture**

The existing Screenroom already has separate implementations for TMDB, Jellyfin and Android TV listings. I would preserve that separation and formalize it into a provider interface.

### **Provider capabilities**

| Provider              | Continue watching              | Discovery             | Launch                        |
| --------------------- | ------------------------------ | --------------------- | ----------------------------- |
| Android TV listings   | Yes, when published            | Published rows        | Android intent                |
| Stremio               | Published preview channel      | Catalog links         | Stremio deep link             |
| SmartTube             | Published entries if available | Recommended shelf     | Video intent                  |
| Jellyfin              | Resume data                    | Server library        | Client deep link if supported |
| TMDB                  | No                             | Trending, metadata    | Resolve through provider      |
| Native streaming apps | Provider-dependent             | Availability metadata | Supported intent or app       |

The availability and direct-launch behavior of individual streaming apps should never be assumed.

### **Unified catalog model**

Separate canonical media identity from provider-specific items:

```
pub struct MediaItem {
    pub id: MediaId,
    pub title: String,
    pub kind: MediaKind,
    pub release_year: Option<u16>,

    pub identifiers: ExternalIdentifiers,
    pub artwork: ArtworkSet,
    pub metadata: MediaMetadata,

    pub availability: Vec<ProviderOffer>,
}

pub struct ProviderOffer {
    pub provider: ProviderId,
    pub external_id: String,
    pub launch_target: LaunchTarget,
    pub progress: Option<PlaybackProgress>,
}
```

This allows a single movie to appear with multiple launch destinations instead of creating duplicates for every service.

Matching should prioritize exact IMDb, TMDB or other reliable external IDs. Title-based matching should use year, content type and ambiguity checks.

An incorrect artwork match is worse than displaying the original publisher artwork.

### **Recommendations**

The finished product could have a recommendation engine independent of any individual provider:

\\[ S_i = w_tT_i+w_pP_i+w_aA_i+w_fF_i-w_rR_i \\]

Where:

- \\(T_i\\): trending relevance.
- \\(P_i\\): personal preference similarity.
- \\(A_i\\): available playback providers.
- \\(F_i\\): freshness.
- \\(R_i\\): repetition penalty.

The existing TMDB and SmartTube rows remain useful, but a unified discovery shelf could become one of Screenroom's distinguishing features.

Personalized ranking is an optional expansion beyond current feature parity.

## **10. Caching and concurrency**

**L1 — GPU textures**

Immediately visible artwork and nearby cards

64–96 MiB

**L2 — Decoded images**

Preprocessed assets awaiting upload

24–48 MiB

**L3 — Persistent artwork**

Compressed images, HTTP cache and metadata

512 MiB

**L4 — Remote providers**

TMDB, Jellyfin and publisher artwork

On demand

Initial configurable resource budgets for a constrained TV device.

Use a weighted LRU eviction strategy, request deduplication, separate budgets for decoded images and GPU resources, and prioritization by visual proximity.

### **Background task priorities**

| Priority | Workload                               |
| -------- | -------------------------------------- |
| P0       | Input processing and UI state          |
| P1       | Focused card and visible artwork       |
| P2       | Neighboring card prefetch              |
| P3       | Offscreen shelf artwork                |
| P4       | Provider refresh and metadata matching |
| P5       | Cache maintenance                      |

Tokio handles asynchronous I/O. CPU-heavy operations should run in a bounded blocking worker pool, not directly on the async executor or GPUI UI thread.

The app should use a single long-lived Tokio runtime, and bridge completed tasks into GPUI's foreground executor through typed events.

Every artwork request should carry a generation identifier or cancellation token. When an old request finishes after the user has moved to another title, it must not overwrite the current hero.

Other important requirements:

- Bounded queues and concurrency limits.
- No duplicate network requests for the same artwork.
- Batched texture uploads with a per-frame budget.
- Stale-while-revalidate for cached content.
- Independent provider failures.
- No locks held across unnecessary asynchronous operations.

## **11. Android integration**

I would retain a relatively small Kotlin platform layer instead of attempting to eliminate the JVM altogether.

The current Android-specific implementation already solves several device-specific problems, particularly on your Xiaomi Mi Box.

| Component                       | Final implementation                 |
| ------------------------------- | ------------------------------------ |
| Application entry point         | GPUI-compatible Android activity     |
| HOME launcher registration      | Android manifest                     |
| Home override service           | Existing Kotlin implementation       |
| Installed applications          | Android PackageManager               |
| Application icons               | PackageManager / Drawable conversion |
| Watch Next and preview channels | Android ContentResolver              |
| Application launching           | Android Intents                      |
| Permissions                     | Native Android APIs                  |
| Secure credentials              | Android Keystore                     |
| Text input                      | Android IME                          |
| HDMI-CEC integration            | Existing OS behavior                 |
| Memory pressure events          | Android lifecycle callbacks          |

The existing manifest specifies Android 10/API 29 as the minimum supported version. I would preserve that target unless dependency compatibility requires a change.

### **JNI bridge**

Use a narrow, typed bridge with coarse-grained operations.

```
pub trait PlatformServices: Send + Sync {
    fn installed_apps(&self)
        -> Result<Vec<InstalledApp>, PlatformError>;

    fn tv_listings(&self)
        -> Result<Vec<PublishedProgram>, PlatformError>;

    fn launch(&self, target: &LaunchTarget)
        -> Result<(), PlatformError>;

    fn read_secret(&self, key: &str)
        -> Result<Option<String>, PlatformError>;

    fn write_secret(&self, key: &str, value: &str)
        -> Result<(), PlatformError>;

    fn open_system_settings(&self, page: SettingsPage)
        -> Result<(), PlatformError>;
}
```

Blocking platform operations should execute on appropriate worker threads, while activity-related actions are dispatched onto Android's required thread.

Avoid passing every UI element or animation update through JNI. All presentation should happen within GPUI.

### **Home button handling**

This is a non-negotiable compatibility requirement.

Your current repository documents that Xiaomi's Android 14 firmware continued launching Google TV Home even after changing the preferred HOME activity. The existing opt-in accessibility and overlay workaround addresses this.

The Rust version should preserve the tested implementation, including:

- Normal HOME activity registration.
- Optional firmware-specific fallback.
- HDMI-CEC behavior.
- Reboot persistence testing.
- Restoration of the original launcher.
- Explicit user control over accessibility permissions.

There is no reason to rewrite working Android-specific services simply to make the repository entirely Rust.

## **12. UI design system**

I would preserve Screenroom's visual identity while making its layout and component system more systematic.

Conceptual layout schematic for the Rust implementation, not a screenshot or final visual redesign.

Reusable GPUI components should include `MediaCard`, `AppTile`, `Shelf`, `HeroScene`, `FocusRing`, `Toolbar`, `Modal`, `SettingsRow`, `ProviderBadge`, `DetailsPanel` and `PlaybackSelector`.

Use centralized design tokens for typography, spacing, colours, border radii, focus scale, animation timings and backdrop opacity.

Preserve your existing Manrope and Instrument Serif typography, subject to rendering compatibility and bundled font licenses.

For a television interface specifically, prioritize remote navigation, viewing-distance readability, legible contrast, text truncation, predictable selection and minimal visual noise.

## **13. Performance specification**

I would define hard engineering acceptance targets before starting implementation.

Active refresh rate

# **60 FPS**

Frame deadline at 60 Hz

# **16.67 ms**

P95 CPU frame workload

# **≤ 5 ms**

P99 CPU frame workload

# **≤ 8 ms**

Warm Home response

# **≤ 300 ms**

Cold cached startup

# **≤ 1.5 s**

Input-to-display P95

# **≤ 50 ms**

Missed active frames

# **≤ 0.1%**

Proposed target-device acceptance criteria, not guaranteed performance or existing benchmark results.

Additional resource targets:

| Metric                         | Proposed target                       |
| ------------------------------ | ------------------------------------- |
| Steady-state process PSS       | Under 150 MiB                         |
| Peak process PSS               | Under 220 MiB                         |
| Artwork GPU budget             | Approximately 96 MiB                  |
| Idle CPU utilization           | Below 1% of one core, averaged        |
| Idle rendering                 | Invalidation-driven                   |
| Background rendering           | Suspended                             |
| Memory growth during soak test | No unbounded growth                   |
| Network dependency for startup | None                                  |
| Offline functionality          | Cached home and application launching |

The memory targets should be calibrated on the actual device because native graphics allocations and Android process-memory accounting do not necessarily overlap cleanly.

### **Measuring performance properly**

Record:

- P50, P95 and P99 frame times.
- Missed presentation deadlines.
- Key event to displayed frame latency.
- GPU texture upload times.
- Cache hit ratios.
- Artwork decode latency.
- Native and managed memory usage.
- CPU/GPU idle activity.
- Surface recreation and resume latency.

Use Perfetto for system-level traces and Android GPU Inspector or RenderDoc where device support permits. Android also supplies native frame-pacing facilities for Vulkan and OpenGL applications, although integration with GPUI would need investigation.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://developer.android.com\&sz=32)

developer.android.com+2



## **14. Production testing strategy**

I would make this considerably more rigorous than the current agent-driven process of implementing a feature and visually checking whether it works.

| Test layer            | Tooling                 | Coverage                      |
| --------------------- | ----------------------- | ----------------------------- |
| Unit tests            | Cargo test              | Models, state transitions     |
| Property-based tests  | Proptest                | Navigation invariants         |
| Snapshot tests        | Insta                   | State and layout descriptions |
| Provider tests        | Wiremock                | API failures and matching     |
| Screenshot regression | GPUI test harness       | Visual consistency            |
| Android integration   | ADB / instrumentation   | Platform services             |
| Performance tests     | Perfetto / Criterion    | Latency and resource usage    |
| Soak testing          | Automated input scripts | Leaks, crashes, recovery      |

### **Mandatory regression scenarios**

### **Release acceptance checklist**

0/22

**Navigation**

Toolbar Down enters the top shelf

Home consistently returns to Favorites

Empty and hidden shelves are skipped

Rapid D-pad input remains responsive

Focus survives feed updates

Modal dismissal restores originating focus

**Rendering**

No stale artwork after rapid selection changes

Animations remain interruptible

No visible placeholder flashing for cached assets

No unbounded texture memory growth

Vulkan and supported GLES paths validated

**Platform**

HOME works after reboot

HDMI-CEC behavior is preserved

Installed and removed apps update correctly

External app launching and return work

GPU surface loss and recreation recover correctly

Original launcher can be restored

**Content**

Network loss does not block navigation

Jellyfin pairing and playback work

TMDB matching rejects ambiguous titles

Provider failures remain isolated

Settings and favorites persist across upgrades

&#x20;Copy checklist

## **15. Build and deployment infrastructure**

The development workflow should support both fast desktop iteration and actual device validation.

```
# Linux desktop development
cargo run -p screenroom-desktop

# Full workspace tests
cargo test --workspace

# Static analysis
cargo clippy --workspace --all-targets
cargo fmt --all --check

# Build Android native library
cargo ndk \
    -t arm64-v8a \
    -P 29 \
    -o android/app/src/main/jniLibs \
    build --release -p screenroom-android

# Package APK
cd android
./gradlew assembleRelease
```

These are illustrative commands for the proposed repository structure; the Android library crate, signing configuration and pinned dependencies still need implementing.

The gpui-mobile project already documents a comparable cargo-ndk and Gradle integration.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub



For your own development workflow, I would expose everything through a Rust `xtask`:

```
cargo xtask dev
cargo xtask build-tv
cargo xtask deploy-tv
cargo xtask profile-tv
cargo xtask screenshot-tv
cargo xtask test-tv
cargo xtask rollback-tv
```

Agents should not need to rediscover the build, installation or profiling process every time they modify something.

### **Release engineering**

Maintain separate development, profiling and release builds. Use a separate Android application ID during v2 development so that the current working launcher remains available.

At final migration, preserve or migrate favorites, provider credentials, settings and application identity as appropriate. Android signing compatibility must be accounted for before attempting an in-place replacement.

For public distribution, review third-party licenses, artwork terms, TMDB attribution requirements, accessibility service policies and embedded credentials. The current Screenroom is MIT-licensed; gpui-mobile offers an Apache-2.0 licensing option, but the complete dependency tree should still be audited.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub



## **16. Full-product implementation roadmap**

These are engineering workstreams for the complete product, not an MVP feature list.

### **01**

**Platform foundation**

Pinned GPUI backend, Android host, Vulkan/GLES, JNI contracts, build tooling, desktop target

Acceptance: Stable rendering and Android lifecycle on target hardware

### **02**

**Application engine**

State reducer, typed events, navigation engine, settings, storage, lifecycle management

Acceptance: Complete behavioral contracts and automated state tests

### **03**

**Presentation system**

Design tokens, virtualized shelves, hero layout, app drawer, dialogs, animation engine

Acceptance: Full visual and interaction parity

### **04**

**Artwork and graphics**

Image pipeline, caching, texture budgets, GPU effects, prefetching, cancellation

Acceptance: Consistent artwork quality without navigation stalls

### **05**

**Media integration**

TV listings, TMDB, Jellyfin, SmartTube, Stremio, canonical catalog, playback resolution

Acceptance: Existing provider functionality retained and validated

### **06**

**Product completion**

Settings, details, source management, onboarding, recovery, accessibility, migration

Acceptance: Suitable as an everyday replacement launcher

### **07**

**Performance engineering**

Device profiling, frame pacing, memory tuning, regression benchmarks, soak tests

Acceptance: Measured acceptance targets satisfied

### **08**

**Release hardening**

Signing, packaging, documentation, dependency licensing, rollback and compatibility matrix

Acceptance: Stable distributable release

Several workstreams can be developed concurrently once the core contracts are established.

## **17. Multi-agent development strategy**

Given how you already develop Screenroom, I would organize the agents by subsystem ownership.

| Agent                   | Ownership                                        |
| ----------------------- | ------------------------------------------------ |
| Platform engineer       | Android host, JNI, lifecycle, build system       |
| Core engineer           | State architecture, navigation, configuration    |
| UI engineer             | GPUI screens, components, design system          |
| Graphics engineer       | Artwork pipeline, textures, animation            |
| Backend engineer        | Providers, catalog, HTTP, SQLite                 |
| QA/performance engineer | Regression tests, device benchmarks              |
| Integration agent       | Dependency coordination and architectural review |

The most important repository documents would be:

```
AGENTS.md
docs/ARCHITECTURE.md
docs/NAVIGATION_SPEC.md
docs/RENDERING_SPEC.md
docs/PLATFORM_CONTRACT.md
docs/PERFORMANCE_BUDGET.md
docs/ACCEPTANCE_TESTS.md
docs/adr/
```

Each agent should own a bounded subsystem, with changes to shared contracts explicitly coordinated.

The QA agent should not simply repeat the implementation agent's verification. It should independently test the behavioral specification and attempt to break the implementation.

This addresses your earlier frustration: an agent must not be able to declare the focus bug resolved simply because pressing Down no longer exits the launcher.

## **18. Technical risks**

| Risk                                        | Severity    | Mitigation                                    |
| ------------------------------------------- | ----------- | --------------------------------------------- |
| GPUI Android backend immaturity             | High        | Pinned dependencies and maintained fork       |
| Mali/Vulkan driver compatibility            | High        | Physical device testing and GLES fallback     |
| GPUI texture-cache limitations              | Medium–high | Explicit renderer integration                 |
| Android HOME restrictions                   | Medium–high | Preserve existing working fallback            |
| Native accessibility semantics              | Medium–high | Dedicated accessibility integration           |
| Upstream GPUI API changes                   | Medium      | Encapsulate framework dependencies            |
| Native memory leaks                         | Medium      | Soak testing and resource instrumentation     |
| APK size and Rust build times               | Medium      | Release optimization and build caching        |
| Agent-generated architectural inconsistency | High        | Contracts, ownership and automated tests      |
| Feature parity regressions                  | Medium–high | Reference implementation and regression suite |

The biggest unknown is not whether Rust can support this application. It is whether the GPUI Android backend can deliver reliable, performant rendering across the actual target hardware and lifecycle conditions.

That is a platform engineering problem rather than an application design problem.

## **19. Final technology decision**

## **Screenroom v2**

Proposed production stack

Application & presentation

**Rust + GPUI**

Graphics

**wgpu + WGSL**

Platform integration

**Kotlin + JNI**

Services

**Tokio + reqwest**

Persistence

**SQLite + Android Keystore**

Deployment

**Cargo + NDK + Gradle**

My preferred architecture is a **Rust-native, GPU-accelerated media shell built on GPUI, with Kotlin reduced to Android platform integration**.

I would not write a custom graphics engine from scratch, introduce a web runtime, require a separate backend server or retain a Compose frontend alongside GPUI in the final product.

The existing Screenroom should serve as the behavioral and visual reference, not as the architectural template.

The decisions I've made here assume Android TV is the primary target, Linux is the secondary development platform, and the final product retains all existing functionality. I haven't compiled GPUI against your device, benchmarked it against Compose or verified every proposed dependency combination. The performance budgets are engineering objectives, not promises.

Nevertheless, this would be a legitimate architecture for a polished, distributable application—not just a personal launcher experiment.

And potentially a rather interesting Rust open-source project in its own right.
