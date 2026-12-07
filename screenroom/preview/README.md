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

The unsigned APK is `screenroom/preview/build/outputs/apk/release/preview-release-unsigned.apk`. Sign it with the key appropriate for the intended installation, then verify the signed APK with the Android SDK build tools. See the media preview section for the personal build option.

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

## Launcher performance pass

From the repository root, run the same D-pad workload against the installed
preview with:

```sh
scripts/benchmark-tv.sh --serial <device-ip>:5555 /tmp/screenroom-favorites
scripts/benchmark-tv.sh --serial <device-ip>:5555 --workload hero /tmp/screenroom-hero
```

The hero workload warms the first two cards on the row above Favorites before
sampling. Use `--workload rapid-hero` for repeated direction changes and
`--trace` when you need the Android graphics and input trace. Each sample
reports the fraction of sub-100 ms presentation intervals that fit within one
refresh, the median interval, gaps of 100 ms or more, and frames presented
during a three-second idle window. The raw SurfaceFlinger timestamps are
saved beside the startup timings. For the Kotlin reference, add
`--component local.screenroom/local.screenroom.MainActivity`.

Measured on the Xiaomi MiTV AFMU0, firmware `V816.0.11.0.UZFAABX`, with the
separate ARMv7 Rust release on Mali-G310 Vulkan at 1920 × 1080. The installed
Kotlin reference used its existing optimized APK. Each SurfaceFlinger sample
used a process restart, three seconds to settle, and the same ten D-pad events
(Right ×3, Left ×3, Down ×2, Up ×2), followed by five seconds of idle sampling.

| Build | APK SHA-256 | PSS after input | Main layer presentation interval |
| --- | --- | ---: | --- |
| Installed Rust baseline | `39d2403f0d3aa5a190310632c67a1f970fcfd10a725055fb7a9740ffbff796d0` | 247 MiB | 43 samples, 42 at 66–86 ms |
| Kotlin reference | `1043c532c8db2095f2d513249681c490277a07f77f130ff4083bd88bfe40152a` | 130 MiB | 25 samples, 20 at 16 ms |
| Rust after Home and renderer resource changes | `106617fc73f7f46967b9569341b443b2d1de5ffafbab062ba6ca7bd7a85d855f` | 170 MiB | 25 samples, all at 86 ms or longer |
| Rust after the first shader pass | `2a47388bed84bace9175c2d6f2bbdce0d2c07fd5fa885be2409b42bdae755089` | 197 MiB | 36 samples, 17 at 33 ms and 16 at 50–66 ms |
| Rust with cheaper image and opacity-only gradient shaders and ThinLTO | `b256b6eee2186e660c0790eb6c15a3deebe94ab18b81d1ff580cba9b572c8989` | 159 MiB | 37 samples, median 33 ms |
| Rust using attachment clear for opaque backdrops | `19d180a148ea54bc6af8f4e96faf8c24939380936b239f0ebed577a105ba1470` | 117 MiB | 36 samples, median 33 ms |

In a separate trace with 12 alternating Right and Left presses, median native
`QueuePresentKHR` time fell from 62.7 ms (53 calls) to 23.7 ms (62 calls) after
the first shader pass and to 21.8 ms (59 calls) with the image and opacity
changes. Median acquire and submit calls stayed near 0.1 ms. The median time
from key delivery to the first subsequent return from `QueuePresentKHR` fell
from 68.2 ms to 27.3 ms across 12 keys per build. Presentation intervals
include time between inputs. Each sampled launcher produced zero frames in its
five-second idle window. In the attachment-clear build, median time in
`QueuePresentKHR` was 13.8 ms across 189 calls in a separate paced Favorites
run. The first matching SurfaceFlinger presentation after each of eight keys
had a median of 63.4 ms on Rust and 58.0 ms on Kotlin. This associates keys
with the first buffer whose desired presentation timestamp follows the key,
so it estimates display latency. The same run used 148 MiB PSS on Rust and
102 MiB on Kotlin. The focused run and the ten-key sample give different
memory results, and consistently lower memory and 60 Hz frame pacing remain
unverified. Asking Android for a shallower swapchain raised the
median estimated input-to-display time to 92.0 ms in the same eight-key
scenario. The release keeps the original queue depth.

The packaged ARMv7 native library went from 21.68 MB with the default Cargo
release profile to 19.31 MB after ThinLTO, one codegen unit, and symbol
stripping, including the later shader changes. The single process launch
samples varied considerably, from 230 to 1199 ms across intermediate builds.
They do not establish a startup speedup.

The Linux fixture rendered Home and responded to rightward focus movement,
opening the drawer from the toolbar, and Escape to return. The shared storage,
WebGL, and subpixel shaders passed Naga validation. On the TV, a cold app
process automatically populated both Trending shelves. Ten Right presses
scrolled Trending TV past its initial viewport to One Piece. Its hero and
detail artwork loaded, the detail screen offered the Stremio action and showed
TMDB attribution, and returning through the toolbar showed Earth and the app
drawer.

### Frame pacing and hero transitions

The ARMv7 Vulkan preview APK `f9f7a46407b1283003e40e597094ab76f052979d0da09a109486cf2e352092dd`
uses FIFO presentation and skips fragment edge calculations for pixel-aligned,
unclipped rectangular artwork. The hero uses Kotlin's 230 ms easing curve,
keeps the current blend when reversing between two images, and releases the
outgoing layer after the fade. The preview rendered its full-size 1920 × 1080
scene with the existing artwork crop and rounded card edges.

| Xiaomi build | Favorites at one refresh | Hero at one refresh | Median interval, Favorites / Hero |
| --- | ---: | ---: | ---: |
| Compatibility preview | 24/79 | — | 33.4 ms / — |
| FIFO only | 42/87 | 29/91 | 33.4 ms / 33.4 ms |
| FIFO, artwork shader, and eased hero | 40/87 | 48/99 | 33.4 ms / 33.4 ms |
| Kotlin reference | 99/104 | 122/122 | 16.7 ms / 16.7 ms |

These are individual paced samples. In the Rust hero run, median
`QueuePresentKHR` time fell from 11.9 ms on FIFO alone to 8.2 ms, and the
estimated median key-to-display time went from 117.9 ms to 105.0 ms across six
presses per build. The final paced Rust samples had zero idle frames. Sustained
60 Hz remains open. The rapid hero run presented 38 of 78 intervals one
refresh apart and returned to the starting card and artwork. The Linux fixture
exercised the same fade with local images and rapid reversals. Moving Vulkan
presentation to a worker left the median at
33.4 ms, and the GLES trial still hit invalid pipelines. The preview retains
synchronous Vulkan presentation.

### Frame preparation and pacing follow-up

A second pass compared the existing Choreographer scheduler with a 16.67 ms
wall clock and with immediate frame demand paced only by Vulkan FIFO. All
three used the same scene and artwork at 1920 × 1080.

| Scheduler | Hero at one refresh | Median hero interval | Favorites at one refresh |
| --- | ---: | ---: | ---: |
| Choreographer | 49/101 | 33.4 ms | 40/87 |
| Fixed clock | 46/96 | 33.4 ms | 46/93 |
| FIFO backpressure | 48/101 | 33.4 ms | 45/92 |

The fixed clock and FIFO-only pacing offered no sustained improvement. The
preview uses Choreographer. With the opt-in app trace, the instrumented
Choreographer run spent a median 12.9 ms preparing each drawn hero frame and
11.5 ms rendering and presenting it. The benchmark now reports these phases
and the SurfaceFlinger ready-to-display split directly from `--trace` captures.

The shelf-cache APK `21fefa34e6248396f6fa172035891e41d4bcc95da1cfaacc0cd495c2ab9721c1`
reuses the layout and paint of resting shelf cards with stable bounds,
artwork, labels, and progress. In the instrumented hero comparison, median
preparation dropped from 12.9 to 9.1 ms. Median render and present time rose
from 11.5 to 15.3 ms, and the total frame callback median stayed at 25.1 ms.
The hero reached one refresh on 50/102 active intervals and Favorites on
45/97. Both retained a 33.4 ms median and presented zero idle frames. The
Linux fixture matched the previous hero capture pixel for pixel in the
compared crop excluding the clock. The shelf cache and the trace markers
are enabled in the installed Vulkan preview.

### Verified release trace

The optimized ARMv7 release APK
`4ce75bf2d8cb8ca1ebd065938f2ff2fd4dd64234e0df85b739012e413eecbf4a`
was built from the shelf-cache checkpoint with the detailed renderer trace
spans. The Cargo library matched Gradle's merged input, Gradle's stripped
library matched the APK entry, and the installed APK had the same SHA-256
as the signed local APK. Logcat confirmed Mali-G310 Vulkan. The final capture
showed the populated Continue Watching row at 1920 × 1080.

The paced hero workload on the 59.94 Hz display presented **51/103 active
intervals in one refresh**, with a **33.4 ms median** and zero frames in the
three-second idle sample. The earlier detailed capture's 50.0 ms median
and 41.2 ms median preparation did not reproduce. The cause of that
discrepancy is unverified.

| Host-side trace span | Median | p90 |
| --- | ---: | ---: |
| GPUI frame callback | 25.1 ms | 26.4 ms |
| GPUI frame preparation | 8.5 ms | 12.2 ms |
| Render and present | 16.1 ms | 17.5 ms |
| Swapchain acquire | 0.2 ms | 5.2 ms |
| Instance encoding | 0.2 ms | 0.3 ms |
| Command encoding | <0.1 ms | 0.1 ms |
| Queue submit | 0.7 ms | 1.0 ms |
| Present call | 12.0 ms | 16.0 ms |

Render and present includes the renderer subphases. These are host-side
durations, so the present span combines any waits inside the call. It does
not isolate GPU execution. The benchmark estimated key-to-display latency
at 102.6 ms median and 111.7 ms p90 from six presses. The local raw capture
and summary use the prefix `/tmp/screenroom-phase-verified-hero`.

### Vertical shelf culling (tried and reverted)

Vertical shelf culling skipped card construction and layout for shelves fully
outside the vertical viewport plus 10 rem of overscan, while keeping each
row's layout footprint, scroll index, focused row, and exiting row intact by
reusing the existing spacer path. In the Linux fixture it was pixel-identical
to the baseline in every compared state at window heights 560 and 300 —
including rapid Up/Down reversals, long scrolling, the Settings page, the
Compact toggle, and the compact-scale sweep (AE = 0 in all 27 captures with
the clock strip masked) — and a temporary probe proved culling engaged at the
smaller height. `cargo test --locked --workspace` passed.

On the Xiaomi the change engaged (the row below the viewport stayed culled)
but did not help. Two matched traced hero runs against two baseline runs:

| Metric | Baseline runs | Culling runs |
| --- | --- | --- |
| One-refresh share | 51/103, 33/69 (48–50%) | 24/61, 24/60 (39–40%) |
| Median display spacing | 33.4 ms | 33.4 ms |
| GPUI preparation median | 8.5 / 8.1 ms | 11.3 / 8.4 ms |
| Present-to-buffer-ready p90 | 4.5 / 7.2 ms | 33.1 / 35.6 ms |
| Input-to-display median | 102.6 ms both | 114.0 / 111.7 ms |
| Frames per key period | 18–20 | 10–12 |

Preparation is only about a third of the 25.1 ms frame callback, so skipping
construction for the one row that was cullable at 1080p saved nothing
measurable. The baseline's strict one-refresh/two-refresh alternation became
irregular clusters, and the compositor handoff p90 degraded roughly fivefold.
The culling code was reverted from the tree; the patch is preserved in the
session notes and the experiment is recorded in
[rust_performance.md](../../rust_performance.md#next-performance-experiments).

### SurfaceView host (tried, no cadence gain)

The opt-in `local.screenroom.SurfaceHomeActivity` renders the same Vulkan GPUI
scene into a `SurfaceView` on its own SurfaceFlinger layer, using the
process-lived render thread of GPUI Mobile's `android::host` entry point
instead of the NativeActivity glue. `HomeActivity` stays the default and the
control; the preview is launched explicitly with
`am start -n local.screenroom.v2/local.screenroom.SurfaceHomeActivity`.
Shared host-side JNI methods moved to `RustHost`; both activities delegate.
Preview gaps: IME callbacks are stubs (no text input) and Back is forwarded
to GPUI but never leaves the activity.

Release APK `1c941c841e955c69843897df1c0ac81f85bc0fdbca6ea1ced66406af5e8a17cc`
signed and installed with matching SHA-256, Mali-G310 Vulkan at 1920 × 1080,
scale 2.0. The launcher rendered identically to the NativeActivity control in
screenshots and D-pad navigation worked. `benchmark-tv.sh` now also matches
`SurfaceView[<component>` layers, so the trace samples the BLAST buffer layer
(69 latency rows) rather than the parent window (2 rows).

Matched paced-hero A/B, two runs per arm on the same APK:

| Arm | One-refresh share | Median spacing | Present median | Input to display |
| --- | --- | ---: | ---: | ---: |
| NativeActivity control | 21/59, 23/61 (36–38%) | 33.4 ms | 14.4 ms | 108.8 ms |
| SurfaceView | 23/62, 23/62 (37%) | 33.4 ms | 14.3 ms | 104.2 ms |

The traces show the same long `waitForever` inside
`QueuePresentKHR > queueBuffer > queueBuffer` on both arms, now produced
through the SurfaceView's BLAST queue. The buffer-queue wait follows the
Vulkan producer to the new surface, cadence stays at 33.4 ms, and
input-to-display does not regress. Per the plan this stops the host
migration; the next experiment is GPU timestamps on the existing Vulkan
path to see whether reducing GPU work shortens the fence wait.

### GPU foreground caching (Pass 1)

Android Home with a media hero retains one contiguous run of repeated
foreground draw batches in a Vulkan texture. A hit replaces the run with
one scissored, native-resolution composite at the same point in draw order.
The hero fade and changing focus still draw directly. Moving shelves, new
artwork, text, progress, style, and clipping changes change the batch
inputs. The cache holds one 8,294,400-byte texture at 1920 × 1080 under an
8 MiB limit. It drops the texture on resize, surface teardown, or device
recovery. The Earth backdrop uses direct rendering. Early Favorites
profiling found nine fills for one hit, which led to that eligibility rule.

The optimized ARMv7 release APK
`a54c0d500df4356f21a0169fe7c092f9f5a15f71344acc1acb40a8988a41a147`
was signed and installed with a matching hash. Both arms used the
NativeActivity SurfaceFlinger layer, Mali-G310 Vulkan at 1920 × 1080, and
59.94 Hz. The comparison used the same APK, artwork, and D-pad workloads.

| Workload | One-refresh intervals, direct → cached | Active missed refreshes | GPU median / p95 | Input median / p90 |
| --- | --- | --- | --- | --- |
| Paced hero | 51/104 → 79/112 | 54 → 38 | 23.7 / 50.5 → 18.4 / 53.3 ms | 102.5 / 113.0 → 90.9 / 96.7 ms |
| Rapid hero | 38/79 → 57/86 | 41 → 31 | 24.7 / 24.8 → 19.4 / 19.5 ms | 74.6 / 111.8 → 64.1 / 94.4 ms |

Paced hero preparation measured 9.1 → 8.4 ms at the median and host present
measured 11.5 → 8.6 ms. Both hero workloads moved from a 33.4 ms to a
16.7 ms median presentation interval. The active p95 remained at 33.4 ms.
Favorites used direct drawing in both arms and landed 46/93 and 47/95
intervals within one refresh, with median input estimates of 94.8 and
95.4 ms. All six first runs presented zero frames in their three-second idle
windows. A second paced hero pair landed 47/102 → 71/107 within one refresh
and repeated the 23.7 → 18.4 ms GPU median. The cached repeat recorded one
idle frame. Post-workload PSS was 161.1 → 162.3 MiB for paced hero and
167.8 → 166.5 MiB for rapid hero. These are process snapshots. The retained
texture has its own 7.9 MiB allocation while live.
Vulkan timestamps span the render passes, including a fill when it occurs.
The benchmark correlates input with SurfaceFlinger presentation, and active
statistics exclude gaps of 100 ms or more. The installed Kotlin reference
had a 16.7 ms active p95 across all three workloads.

The paced and rapid hero screenshots from the first pairs matched within
0.02 RGB levels RMS after excluding the clock. A separate scrolling run
recorded 6 fills and 103 hits. Later screenshot pairs drifted as artwork
changed, and the extended scale and launch-return sequence did not yield
matched captures. The Linux fixture built and the workspace tests passed.

Set `adb shell setprop debug.screenroom.gpu_cache 0` for direct drawing.
The benchmark restarts the process and reports cache fills, hits, and GPU
timestamps with `--trace`. Restore default caching with
`adb shell 'setprop debug.screenroom.gpu_cache ""'`.

### Presentation and frame scheduling (Pass 2)

GPU completion is the main dependency delaying buffer readiness on the
Xiaomi. Rapid hero GPU p95 is 19.5 ms against a 16.68 ms refresh budget.
Paced hero and Favorites exceed 50 ms at GPU p95. The retained changes
improve trace correlation and artwork selection. The display cadence
target remains open. Pass 2 is paused at the
[fixed-scene profiling checkpoint](../../rust_performance.md#pass-2--presentation-and-frame-scheduling).

The Pass 1 build (`306652f`) reproduced the paced hero result on the Xiaomi
Mali-G310 at 1920×1080 and 59.94 Hz. It displayed 82 of 117 active intervals
in one refresh, missed 39 refreshes, and emitted zero frames in the
three-second idle sample. GPU render time was 18.4 ms median and 49.0 ms p95.
The host spent 8.6 ms median in present, including 8.0 ms in the nested
`queueBuffer` fence wait. In 97 of 100 waits of at least 1 ms, that wait
ended within 1 ms of the same process's GPU completion monitor.
SurfaceFlinger recorded 55 latch attempts with an unsignaled fence. BLAST
acquire to release took 64.7 ms median across 122 matched frame IDs. The
timing correlation is consistent with the previous-buffer GPU fence throttle
in Android's [BufferQueueProducer](https://android.googlesource.com/platform/frameworks/native/+/refs/heads/android13-qpr3-s11-release/libs/gui/BufferQueueProducer.cpp).

Mailbox was available on the Xiaomi. The signed test APK
`4f8d624911c35715197375adcdeacb56419ca353eb9cb617cbf5eee80b42a575`
used the same NativeActivity and cache for FIFO and Mailbox. Median acquire
fell below 1 ms with Mailbox, while the paced workload missed 66 and 71
refreshes in two Mailbox runs versus 58 on the same APK with FIFO. In rapid
hero, Mailbox increased missed refreshes from 30 to 53 and reduced
one-refresh intervals from 59/86 to 12/61. The paced input latency estimate's
p90 increased from 90.0 ms to about 100.5 ms. Idle stayed at zero. The test
override was removed.

A second signed APK
(`4988d85b938dd8496737ab0eba13b77fa409d030ea72b58cae08c65167608364`)
tried FIFO presentation on a dedicated thread, with one present outstanding
and a join before acquiring the next image. Paced hero missed 38 refreshes
inline and 39 with the worker. Median acquire increased from 1.5 to 5.7 ms
and its p90 from 8.1 to 17.8 ms, plus a separate worker wait. Favorites
presentation p95 rose from 33.4 to 50.0 ms and estimated input p90 rose
from 109.0 to 113.3 ms. An initial rapid-hero improvement did not
reproduce: the repeat worker run missed 40 refreshes, the surrounding
inline runs missed 28 and 29, and the worker's p90 input estimate was
100.0 ms versus 89.8 and 93.1 ms. The GPU itself was slower in the repeat
worker run, so the rapid differences cannot be attributed to threading.
Both arms emitted zero idle frames in these samples. During paced hero,
SurfaceFlinger reported 24,883,200 bytes in buffers at peak for all
tested modes. The worker was removed.

The installed Kotlin reference
(`1043c532c8db2095f2d513249681c490277a07f77f130ff4083bd88bfe40152a`)
had 16.7 ms active presentation p95 and zero missed refreshes in both
hero workloads. It missed 13 in Favorites, with a 33.4 ms p95. The rapid
and Favorites input p90 estimates were 57.6 and 63.7 ms. The paced-hero
input estimate contained an outlier over 800 ms and is inconclusive.

`scripts/benchmark-tv.sh --trace` reports producer waits and BLAST lifetimes
by frame ID alongside displayed intervals. It uses the Android GPU monitor's
fence number and aligned BOOTTIME and MONOTONIC clocks to match GPU submit
and GPUI callback spans to SurfaceFlinger rows with uniquely matching buffer
ready times. Mailbox can replace queued frames, so ordinal pairing would
associate unrelated submissions with display timestamps. Input latency
remains an estimate from the synthetic key timestamp to the first display
row whose desired timestamp follows it. FrameTimeline provided display
rows but no layer attribution for this NativeActivity capture.

The final trace-only APK
(`f85a47e90ef558baf9d8b05780ad11102a564b88be753153768a4b7e6686c2b8`)
matched 114 of 115 displayed hero buffers. Submit start to buffer ready
was 29.9 ms median and 55.4 ms p90. GPUI callback start to display was
62.8 ms median and 84.9 ms p90. SurfaceFlinger measured a separate
23.4 ms median from buffer ready to display. The app ran at 16.7 ms
median and 33.4 ms p95 presented intervals, with 43 missed refreshes
and zero frames in the three-second idle sample. ARMv7 release packaging
and signature verification, the installed hash check, and Linux
`cargo check --locked -p screenroom-ui` passed.

Raw captures are in `/tmp/screenroom-pass2/`.

The sprite clipping experiment trimmed geometry outside the image's content
mask before fragment shading. On the signed
`743e4ab7fdece2099a2a8b03e62f5ba969bc609b002f7228767bb443cf9e3e2e`
build, paced hero missed 33 and 35 refreshes versus 43 on the paired
control, with the same 18.4 ms median GPU time. Rapid hero GPU p95 stayed
at 19.5 ms. Favorites presentation p95 rose from 33.4 to 50.0 ms on one
run and returned to 33.4 ms on repeat. The shader change was removed
because it did not consistently improve the three workloads.

Continue Watching now hydrates saved TMDB matches for the row, uses TMDB
tile art and backdrops when available, and retains the current backdrop
while resolving the next selection. A bounded prefetch warms one adjacent
matched backdrop in the existing decoded hero cache. On the signed
`98193568ff29412d5b03d9a6ced76d61bd3969b3914677f1798806337784da62`
build, captures on the Xiaomi showed the preferred artwork on multiple
tiles and the preferred backdrop in the first screenshot after moving
between two warmed entries. The publisher art remains the fallback when
TMDB has no usable image. The installed hash matched, and the media and
Linux UI tests passed.

Paced hero had 75 and 70 active intervals versus 110 before the artwork
change, with 22 and 30 missed refreshes versus 43. The longer tail
persisted. GPU p95 was 53.4 and 57.8 ms, and presentation p95 was 33.4
and 50.1 ms. Rapid hero GPU p95 held at 19.5 ms, and Favorites GPU p95
held near 60 ms. All four samples returned zero idle frames. These runs
used different artwork by design, so the frame count and GPU timings
describe the visible artwork change together.

### GPUI Home rendering (Pass 3)

The Xiaomi replay used populated Favorites and Continue Watching at
1920 × 1080 and 59.94 Hz. The installed Rust control was the Pass 2
artwork build above. The Kotlin reference APK was
`1043c532c8db2095f2d513249681c490277a07f77f130ff4083bd88bfe40152a`.
The visible content matched in the exercised rows, with differences in
title wrapping and focus styling between implementations.

| Drawn scene | Favorites misses | Paced hero misses | Rapid hero misses |
|---|---:|---:|---:|
| Rust control | 52 | 24 | 25 |
| Kotlin reference | 12 | 0 | 0 |
| Rust without backdrop images | 42 | 9 | 4 |
| Rust without tint | 13 | 10 | 4 |
| Rust without foreground | 8 | 12 | 1 |

Omission runs used `debug.screenroom.omit` with `backdrop`, `tint`, or
`foreground` and restarted the process between runs. Clear the property
with `adb shell 'setprop debug.screenroom.omit ""'`. The foreground
experiment kept layout and input but hid the visible focus treatment.
The benchmark now samples SurfaceFlinger during paced runs as well as
afterward to recover history when the 127-frame buffer wraps. This recovered
all six Kotlin paced hero responses and 150 one-refresh intervals.

Rust fence matches put median callback-to-display at 91 ms for the
first frame after idle and 76 ms during sustained Favorites motion.
Paced hero measured 89 and 62 ms. A separate Favorites screen recording
measured the first visible focus change at 110 ms on Rust and 62 ms on
Kotlin. These are capture estimates.

The candidate fused backdrop art and tint into one draw on Vulkan. The
installed test APK hash matched
`8c08b9ef34c7012ec616374b038220d1b2830459265a20f1dfcfc1fc694a54e1`.

| Workload | One-refresh intervals, control → candidate | Misses | Input p90 (ms) | GPU p95 (ms) | PSS (MiB) |
|---|---:|---:|---:|---:|---:|
| Favorites | 45/92 → 98/114 | 52 → 26 | 109.4 → 100.0 | 60.4 → 45.5 | 149 → 149 |
| Paced hero | 57/78 → 85/94 | 24 → 13 | 95.9 → 77.6 | 53.3 → 36.3 | 157 → 155 |
| Rapid hero | 51/75 → 79/82 | 25 → 4 | 98.6 → 71.1 | 19.5 → 13.5 | 205 → 162 |

All six samples drew zero idle frames. Trace counters confirmed single-image
fusion in all three candidate workloads. Settled Earth and both hero
screenshots matched the control in the sampled backdrop region to within
0.05 RGB levels on average on a 0–255 scale. First visible Favorites focus
response in a separate video sample was 100 ms with the candidate.
The repeat with an added ordering guard missed 21, 19, and 23 refreshes
respectively. The guard allowed fusion on only 30 paced hero and 14
rapid hero frames. Rapid hero GPU p95 returned to 19.5 ms.

The revised compositor handles shelf sprites that GPUI orders between
the two backdrop images. The test APK was
`87c4311dc45a7d7fb01335c6a4dd62a6784d19377c598f55d86e3123d9ae1b37`.

| Workload | One-refresh intervals | Misses | Input p90 (ms) | GPU p95 (ms) | PSS (MiB) |
|---|---:|---:|---:|---:|---:|
| Favorites | 113/124 | 17 | 101.3 | 43.9 | 157 |
| Paced hero | 93/100 | 8 | 78.9 | 31.2 | 162 |
| Rapid hero | 77/83 | 8 | 81.8 | 14.7 | 168 |

A separate rapid hero run recorded 90/92 one-refresh intervals, 5 misses,
56.0 ms input p90, and 12.9 ms GPU p95. The trace confirmed 74 fused
two-image draws. All runs drew zero frames during the three-second idle
sample. The first visible Favorites response measured 96 ms.
Settled Earth and both hero backdrop samples differed by less than 0.5
RGB levels on average on a 0–255 scale. A screen recording of the
reversal showed the blend progressing in both directions. The desktop
UI tests also passed, including the fade reversal continuity test.
In a separate immediate reversal capture, the estimated blend peaked at
0.81 and returned through intermediate values toward the original image.

The paired repeat reproduced the result. Favorites missed 52 → 20
refreshes and paced hero missed 26 → 10. Input p90 was 120 → 96 ms
and 98 → 78 ms, respectively. PSS was 157 → 194 MiB for Favorites and
164 → 157 MiB for hero. The Favorites memory measurement varied between
runs. Paced hero presented one frame in its three-second idle sample near
the clock minute boundary. The source of that frame was outside the trace.
An additional eight-second trace of the settled Home showed zero GPUI
frames. The installed candidate hash matched. Output cadence under motion and
the 12 ms GPU p95 target remain open.

### Pass 4

The Pass 4 ARMv7 release APK
`ea9d9cfd957597db57daf3e8bff8ce7112f6810101b34d694fd3cbd4cb8aa0a7`
(`19,652,020` byte `libscreenroom_ui.so`, built with `-C target-feature=+neon`)
matched the installed hash on the Xiaomi (SDK 34, Mali-G310 Vulkan, 1920 × 1080
at 59.94 Hz). It combines Earth downsampling (`960×639`), opaque branchless 1-
and 2-image fused backdrop pipelines with vertex-interpolated UVs, pre-baked
`320×180` media tile scrims and rounded corners, the lifted opacity-only
gradient path in `shaders.wgsl`, persistent composite pipeline + 128-bit
`BatchHasher` in `retained.rs`, isolated `HeroTitle` entity, 16 ms Frame 1
animation leads, D-pad JNI keycode short-circuiting, and opt-out-able ADPF
hints (`debug.screenroom.adpf`).

Logcat confirmed Mali-G310 Vulkan and `ADPF hint session created for tid=31023
target=12ms`. Visual captures on Favorites and Continue Watching showed clean
Earth and hero backdrops, baked media scrims and rounded corners, focus rings,
and titles.

| Workload | One-refresh intervals | Active p95 | Misses | GPU median / p95 (ms) | Input median / p90 (ms) | PSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| Favorites | 145/151 | 16.7 ms | 6 | 6.0 / 17.9 | 52.6 / 79.1 | 119,866 |
| Paced hero | 139/147 | 33.4 ms | 8 | 7.8 / 23.4 | 61.5 / 67.2 | 157,334 |
| Rapid hero | 91/92 | 16.7 ms | 1 | 7.8 / 8.0 | 51.7 / 71.5 | 158,318 |

All three runs presented zero frames in the three-second idle window. Trace
counters confirmed 159 fused 1-image backdrop draws in Favorites, 153 fused
draws (75 1-image, 78 2-image) in Paced hero, and 93 fused 1-image draws in
Rapid hero, with `GPU cache lookup` at `0.2 ms` median / `0.3 ms` p90 (0 cache
fills/hits in these runs). First-after-idle callback-to-display dropped to
`46.8 ms` on Favorites and `57.6 ms` on Paced hero.

An ADPF A/B check (`debug.screenroom.adpf=0`) showed GPU p95 was unchanged
(`18.0 ms` Favorites, `23.4 ms` Paced hero; Favorites `143/149`, 6 misses; Paced
hero `142/147`, `16.7 ms` active p95, 5 misses, `62.7 ms` first-after-idle
callback-to-display). Thus the Pass 4 GPU and cadence gains came from the
shader, backdrop, Earth, tile-baking, NEON, and Frame-1 changes rather than
ADPF.

### Visual Pass — Sprints 1 & 2 (Motion, Elevation & Cinematic Home)

Tagged Pass 4 (`54ac2e6`) as `perf-pass4-baseline`. The Sprint 1–2 ARMv7 release
APK `114d38edae01276697d0a2e14dff4adf71788670e21bb3e2f5f76203a778909a`
(benchmarked on `ee2241c3f61362ae06feff42a0bfc19cb6b0d53840b0662ed42c8549cbf4d32f`,
`19,658,852` byte `libscreenroom_ui.so`, matched installed SHA-256 on the
Xiaomi, Mali-G310 Vulkan, 1920 × 1080 at 59.94 Hz) adds:

- Centralized, interruptible motion primitives in `screenroom-core::motion`
  (`Spring1D`/`Spring2D` for focus elevation, horizontal/vertical shelf scrolls,
  and subtle backdrop parallax; `ColorLerp` for 400 ms ambient transitions;
  consistent 16 ms presentation lead; zero idle frames when settled).
- Dynamic focus elevation (~5% symmetric expansion, subtle upward lift, and a
  localized 8 px ambient-tinted `BoxShadow`) inside fixed card slots with
  resting cards remaining on `CachedShelfCard`; focused media cards fade out
  their duplicate bottom title while keeping the progress bar and a focused-only
  source badge on Continue Watching.
- Decode-time dominant ambient color extraction in `screenroom-core::color`
  driving vertex-interpolated ambient edge glow and left-side editorial
  readability scrim inside the single-pass fused `backdrop.wgsl` shader
  (100% fused across all sampled frames), plus vertex-UV backdrop parallax.
- Isolated `HeroStage` entity with quiet Earth/Apps mode (steady 44% hero stage
  height eliminating vertical viewport jumps) and editorial Media mode
  (`Instrument Serif` display titles, eyebrow, `year · genres · ★ rating`,
  episode labels from `TvListings.kt`, word-boundary synopsis, no action-hint
  clutter).
- Separate `Continue Watching · Stremio` and `Continue Watching` (Android Watch
  Next) shelves preserved; focused-only source pill on Watch Next cards; smooth
  per-shelf top opacity dissolve when scrolling vertically, bottom floor
  vignette, and flush right-edge shelf bleed.
- Expanded Linux desktop fixture (`demo.rs`) with multi-palette cinema artwork
  and sample Trending/Continue Watching rows.

| Workload | One-refresh intervals | Active p95 | Misses | GPU median / p95 (ms) | Input median / p90 (ms) | PSS (KiB) |
|---|---:|---:|---:|---:|---:|---:|
| Favorites | 126/137 | 33.4 ms | 11 | 7.6 / 25.2 | 63.0 / 80.6 | 123,138 |
| Paced hero | 163/168 | 16.7 ms | 7 | 12.2 / 30.7 | 74.9 / 83.3 | 157,370 |
| Rapid hero | 107/111 | 16.7 ms | 5 | 12.1 / 28.1 | 49.2 / 92.4 | 167,892 |

All three runs presented zero frames in the three-second idle window. Both hero
workloads held a `16.7 ms` active p95 at 59.94 Hz (97.0% Paced hero, 96.4% Rapid
hero one-refresh intervals).

### Visual Pass — Sprints 3 & 4 (Cinematic Details & Secondary Surfaces)

The Sprint 3–4 ARMv7 release APK
`4b9376193dcfe24617f723f74d710a5c50a855ffddd03a402d3060b02317a2b4`
(`19,724,828` byte `libscreenroom_ui.so`, matched installed SHA-256 on the
Xiaomi, Mali-G310 Vulkan, 1920 × 1080) adds:

- **Cinematic Media Details (`details_view.rs`, `catalog.rs`, `tmdb.rs`):**
  Shared Android/Linux editorial layout preserving the cached Home hero
  backdrop and ambient palette, adding TMDB tagline, TV season count, and
  `watch/providers` matched against installed Android TV apps
  (`screenroom-core::details::match_installed_providers`). Primary playback CTA
  (`▶ Open in Stremio` / `▶ Resume in <Publisher>`) receives default focus
  right below the synopsis alongside secondary installed providers (`Open in
  Prime Video`, etc.) and a quiet `‹ Back` pill; TMDB API attribution removed
  from Details (retained in Settings → Credits).
- **Secondary Surfaces (`settings.rs`, `tmdb_token.rs`, `lib.rs`):**
  Layered dark-glass translucent surfaces over the live Home backdrop with
  160 ms ease-out entrance transitions (zero idle frames when settled).
  Redesigned two-column Settings with tracked uppercase headers, hairline
  borders, and live status pills (`24-hour`, `Standard`, `On`, `Visible`),
  subpage breadcrumbs and info cards, polished All Apps / Edit Favorites drawer
  with elevated focus tiles and app count, centered dark-glass App Actions /
  TMDB Token / Move Favorites sheets (with live app artwork in reorder strip),
  and long-press media `Route::ContextActions` menus (Resume, View Details for
  TMDB-matched listings, Open publisher app).
- Workspace tests (`cargo test --locked --workspace`): 35 tests passing.

### TV UX refinements & bottom-row scroll alignment (`12230e255fb3a7e231d8cacd440d751989838020b4fd3310f4977518c5f6e83e`)

- **APK SHA-256:** `12230e255fb3a7e231d8cacd440d751989838020b4fd3310f4977518c5f6e83e`
- **Immediate long-hold triggers (`lib.rs`):** Added a 480 ms `schedule_long_press`
  timer while `enter` is held (ignoring `event.is_held` auto-repeats) for Home
  shelf items and All Apps / Edit Favorites tiles, so context actions open on
  hold instead of waiting for key release.
- **Clean Continue Watching menu & persistent hide/restore (`lib.rs`, `settings.rs`, `RustHost.kt`):**
  Removed redundant `Open {publisher}` when `Resume in {publisher}` / `Watch in {publisher}`
  is present, added `Remove from Continue Watching` (`Preferences::hidden_listings`,
  auto-restored if `played` advances), and added **Restore hidden Continue Watching**
  under **Settings → Home rows**.
- **Distinct Card vs Hero artwork (`tmdb.rs`, `catalog.rs`, `artwork.rs`, `demo.rs`):**
  Hydrated `Entry::card_backdrop_path` from TMDB `/{kind}/{id}/images`
  (`select_card_backdrop` prefers distinct localized landscape backdrops for
  cards while Hero keeps `backdrop_path`), and updated listing artwork
  resolution to prefer distinct card/publisher art over Hero art.
- **Remote Apps button mapping (`keyboard.rs`, `AndroidManifest.xml`, `home_override.xml`, `HomeOverride.kt`, `HomeActivity.kt`, `android.rs`, `lib.rs`):**
  Mapped `AKEYCODE_ALL_APPS` (284) to `"all_apps"` and `Intent.ACTION_ALL_APPS` /
  `HomeOverride` key & window interception to toggle `Route::AppDrawer`.
- **Bottom-most row scroll consistency (`lib.rs`):** Added trailing scroll space
  inside `home-shelves` so the bottom-most row scrolls to the same top focal line
  under the Hero as every other row without hiding the row above in an
  intermediate scroll state.
- **Checks & Xiaomi MiTV (`1920 × 1080`, Vulkan Mali-G310) observations:**
  - `cargo test --locked --workspace`: 37 tests passing (0 warnings).
  - Trending TV screenshot confirmed distinct localized title-card artwork on
    cards vs clean wide backdrops on Hero, and bottom-most row (**Trending TV**)
    aligned cleanly at the top focal line under the Hero.
  - `am start -a android.intent.action.ALL_APPS -n local.screenroom.v2/local.screenroom.HomeActivity`
    opened **All apps** cleanly; `enabled_accessibility_services` was `null` on
    the test unit so `KEYCODE_ALL_APPS` system interception via `HomeOverride`
    still requires enabling **Screenroom accessibility** + **Display over other apps**.

### Visual Pass — Sprint 5

The ARMv7 API 29 release APK
`98072ccee25825ee2a6838ba04693fecedfcd316227c8022dd55d35bb2c02718`
(`19,727,736` byte `libscreenroom_ui.so`) matched the installed APK on the
Xiaomi MiTV AFMU0 (Android SDK 34, Mali-G310 Vulkan).

- Vertical D-pad movement between shelves picks the card closest to the
  focused card's horizontal center, accounting for card width and each shelf's
  scroll offset. Toolbar and route restoration continue to use logical focus.
- A long Select opens app or media actions during the hold and consumes the
  release. A separate Select activates the highlighted menu action.
- Removed the experimental retained foreground cache, Android ADPF hints, and
  alternate SurfaceView activity. The release uses the NativeActivity host
  and retains the fused Home backdrop pipeline.
- All 38 workspace tests passed. The vendored renderer's test target requires
  upstream fixtures and dev dependencies absent from this snapshot. Its
  backdrop WGSL test passed in isolation against the workspace's Naga build.

On the Xiaomi at 59.94 Hz, both APKs ran the traced Favorites and Trending
Movies workloads. Values are previous APK → Sprint 5, with one run per
workload. The previous APK is the TV UX build listed above.

| Workload | Active p95 (ms) | Missed refreshes | GPU p95 (ms) | Input-to-display p90 (ms) | Frames in 3 s idle |
| --- | ---: | ---: | ---: | ---: | ---: |
| Favorites | 33.4 → 33.4 | 13 → 13 | 26.3 → 26.3 | 94.5 → 89.2 | 0 → 0 |
| Paced hero | 33.4 → 33.4 | 12 → 10 | 34.5 → 32.7 | 78.1 → 74.6 | 0 → 1 |
| Rapid hero | 16.7 → 16.7 | 0 → 0 | 12.3 → 12.3 | 71.6 → 64.3 | 1 → 0 |

The previous renderer recorded 68 retained-cache hits in paced hero and 15
in rapid hero. Presentation p95 stayed the same across all three workloads
after removal. The 12 ms GPU p95 target remains open.

ADB-injected D-pad input confirmed that App Options stayed open through
Select release on Home and in All Apps, and that a media context menu waited
for a separate Select before opening Details. A down-and-up move between
Trending Movies and SmartTube Recommended returned to the horizontally aligned
card. Ten cycles through Settings, Edit Favorites, Home Rows, All Apps,
App Options, and Media Details kept the same process. End-of-cycle PSS ranged
from 160,175 to 169,141 KiB and settled at 157,965 KiB. Device logs showed no
preview crashes during the run. Separate checks opened Reorder Favorites,
Sources, TMDB access token, Credits, and Home button on the same APK.
Physical remote and full release parity remain tracked in
[the execution plan](../../rust_execution.md).

## Media preview

The optimized compatibility APK (`03ac72c4edafade65347628dcb1866bfe4d4feb3f8392c6b3d62da5f542a4df5`) restored Continue Watching above Favorites and SmartTube Recommended on the Xiaomi. Both were absent on the preceding performance build despite TV listings permission already being granted. Restoring the provider's default projection and leaving Watch Next filtering in Rust recovered both rows on cold launch. Trending Movies and Trending TV remained visible. Android Settings opened from Rust Settings and Back returned to the Rust activity.

Open **Settings → Sources → Allow TV listings** to load Android Watch Next, Stremio previews, and SmartTube recommendations from installed publishers. Jellyfin account setup happens in the Jellyfin app. The Rust launcher uses eligible Jellyfin entries published to Android Watch Next. Live publication and deep links still need verification on the installed Jellyfin version.

The separate optimized personal preview can embed the owner's TMDB token. Supply the reference checkout's token file to Gradle:

```sh
(cd screenroom && ./gradlew --offline -PscreenroomGraphicsBackend=auto \
    -PscreenroomPersonalTmdbTokenFile="$HOME/Code/android-tv/.env" :preview:assembleRelease)
```

The file can contain `TMDB_ACCESS_TOKEN` or the legacy `TVDB_LOCAL_ACCESS_TOKEN` entry. Ordinary release and same-package upgrade builds omit the embedded token. The separate debug preview accepts `SCREENROOM_PREVIEW_TMDB_TOKEN`. Keep token-bearing APKs local. A saved token under **Settings → Sources** overrides the APK token. Removing the saved token restores the build-time fallback.

The preview refreshes TMDB on startup and foreground return. With a working token and enabled rows, Trending Movies and Trending TV appear as each request finishes. **Settings → Sources → Refresh media** retries manually and reports failures. SmartTube Recommended uses TV listings. TMDB details display artwork attribution.

Settings controls the clock format, UI scale, ambient glow, shelf order and visibility, and Android Home setup. The preview uses the Kotlin launcher's preference keys and value formats for those controls.

TV listings keep the last successful snapshot across a provider error and clear it when permission is denied. Media artwork uses a bounded on-disk cache and two request slots. Provider fixtures cover listing classification and order, TMDB title disambiguation, and digital offer detection. Live listings, playback and return, and Stremio handoff still need acceptance on the latest preview.

## Linux and core development

```sh
cargo run --locked -p screenroom-ui
cargo test --locked -p screenroom-core -p screenroom-media
```

`cargo run -p screenroom-ui` renders the shared Home from local fixtures (favorites, app drawer, settings, media rows with TV listings and a simulated Jellyfin Watch Next item) without Android services or network access, so navigation and layout changes can be checked on the desktop. `cargo test --locked --workspace` covers randomized navigation invariants, drawer search resolution, listing classification and ordering, and TMDB title disambiguation. Instrument Serif is loaded from the Kotlin app's resources. The four Manrope faces in `crates/screenroom-ui/assets` are static instances of its original Manrope variable font, generated with FontTools `varLib.instancer --static --update-name-table --no-recalc-timestamp` at weights 400, 500, 600, and 700. GPUI selects the correct weight using the metadata of each face. The existing Manrope license is included in the preview.

The preview pins GPUI and its renderer at 0.3.12 and GPUI Mobile at Git revision `5f6afdb570ac2d14f239c8b1e81e483392e9afdd`. The renderer and GPUI Mobile snapshot carry local Android patches for backend selection and accessibility. The Java IME host comes from the same GPUI Mobile revision and is included under Apache 2.0.
