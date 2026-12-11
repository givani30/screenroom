# Vendored forks: pristine base + one-commit-per-patch

Every directory under `vendor/` forks an upstream crate. The carried divergence
lives on a dedicated **orphan branch per fork** so it is derivable with one
command and a snapshot bump is a mechanical rebase instead of archaeology:

```
vendor/<fork>  (branch, orphan)
├── commit 1      pristine upstream snapshot   ← tagged vendor-base/<crate>/<version>
└── commits 2..N  one commit per carried patch ← tip == vendor/<fork> on the main branch
```

- The branch tip is byte-identical to the working-tree `vendor/<fork>` directory;
  nothing in the build reads the branches. The branches are derived state and
  are **never pushed**; `vendor/reconstruct-branches.sh` reproduces them from
  the pinned upstream sources.
- `Cargo.toml` (workspace root) excludes all three forks from the workspace and
  routes `gpui-pre-wgpu` / `accesskit_android` through `[patch.crates-io]`.

## Deriving divergence

```bash
# full divergence of a fork (the "carried patch set" in one diff):
git diff vendor-base/gpui-pre-wgpu/0.3.12 refs/heads/vendor/gpui-pre-wgpu
# enumerate the patches:
git log --oneline vendor-base/gpui-pre-wgpu/0.3.12..refs/heads/vendor/gpui-pre-wgpu
# sanity: working tree still matches the branch tip (must print nothing):
git diff refs/heads/vendor/gpui-pre-wgpu HEAD:vendor/gpui-pre-wgpu
```

## Bases

| Fork | Base tag | Upstream source | Verification |
|---|---|---|---|
| `vendor/gpui-pre-wgpu` | `vendor-base/gpui-pre-wgpu/0.3.12` | crates.io package `gpui-pre-wgpu` 0.3.12 — the gpui-pre snapshot of zed@d2a4fb6 (`gpui_wgpu` crate) | byte-identical to the cargo-cache `.crate` tarball (checksum verified by cargo) |
| `vendor/gpui-mobile` | `vendor-base/gpui-mobile/5f6afdb` | [itsbalamurali/gpui-mobile](https://github.com/itsbalamurali/gpui-mobile) crate subtree at `5f6afdb570ac2d14f239c8b1e81e483392e9afdd`, the revision recorded in the vendored README | `git archive` of that revision |
| `vendor/accesskit-android` | `vendor-base/accesskit-android/0.7.5` | crates.io package `accesskit_android` 0.7.5 (AccessKit) | byte-identical to the cargo-cache `.crate` tarball |

## Patch series

Each patch commit replays one screen repo commit's change to the fork directory
(the screen commit it came from is named in the patch message), so the series is
historically faithful and mechanical to rebuild.

### vendor/gpui-pre-wgpu → 12 patches

| # | Patch (screen commit) | Why |
|---|---|---|
| 1 | Select one Android graphics backend per native surface (b6bbced) | **Surface-init Vulkan→GLES fallback**: `AndroidGraphicsBackend` (Vulkan/Gles/Auto) chosen per native surface in `WgpuRenderer::new`/`new_for_instance`; device creation falls back to GLES when Vulkan init fails. Also drops registry packaging artifacts (`Cargo.lock`, `Cargo.toml.orig`) the in-tree fork doesn't carry and adds the fork README. |
| 2 | Optimize Rust launcher rendering and navigation (6570b0e) | shader + renderer tweaks for launcher frame cost (quad/shadow path shortcuts). |
| 3 | Improve Android frame pacing and hero transitions (a96196f) | shader tweak supporting paced hero transitions. |
| 4 | Trace renderer phases and record the shelf culling result (8b5b2e3) | introduces ATrace `FrameTrace` (`src/frame_trace.rs`) + `ndk-sys` dep + per-phase spans in the renderer. |
| 5 | Improve gpu caching (e35cea5) | retained-texture cache experiment (`wgpu_renderer/retained.*`, removed again in #10), `GpuTiming` timestamp queries (`timing.rs`), atlas/context feature plumbing. |
| 6 | Trace Android frame readiness and cache Continue Watching artwork (07c4ab6) | `FrameTrace::record_clock_offset` (BOOTTIME↔MONOTONIC correlation for SurfaceFlinger traces). |
| 7 | Fuse GPUI Home backdrop composition on Vulkan (e001cf9) | fused backdrop pass: `wgpu_renderer/backdrop{.rs,.wgsl}` draws the Home ambient background in one opaque Vulkan pass. |
| 8 | Pass 4: optimize Home backdrop, tile baking, Frame-1 latency, ARMv7 pipeline (ea37213) | backdrop polish, parallax/scrim variants, crossfade; atlas size plumbing. |
| 9 | Visual pass (Sprints 1-4): motion system, ambient cinematic Home (a2f81bb) | `ScreenroomBackdropStyle` / `set_screenroom_home` API for backdrop styles. |
| 10 | Finish Sprint 5 TV navigation and renderer cleanup (566d5f3) | removes the retained-texture experiment (#5) — net simplification. |
| 11 | perf: complete rendering plan Slice 1 — shadows, banner baking, Details fusion (d8d64da) | shadow shader rework (vertex-precomputed blur params, analytic interior shortcuts), banner Details fusion in backdrop. |
| 12 | perf: complete rendering plan Slice 2 — quad specialization, vertex clip, f16, dynamic instances (aa91189) | `QuadKind` classification + dedicated simple/rounded-quad pipelines, `clip_bounds_to_mask` vertex clipping, `enable f16` shader variants (skipped on GLES), dynamic instance-buffer offsets, opacity-only-gradient fast path. |

Note: patches #5 and #10 add/remove the same experiment. On a rebase, if the
upstream snapshot supersedes them, dropping both is valid.

### vendor/gpui-mobile → 9 patches

| # | Patch (screen commit) | Why |
|---|---|---|
| 1 | Connect the Android launcher accessibility tree to AccessKit (741a69a) | **AccessKit plumbing**: vendored the fork + `src/android/accessibility.rs` attaching accesskit_android's `InjectingAdapter` to the activity's content view (`accessibilityHost()`), `a11y_init`/`a11y_tree_update` in `window.rs`, `accesskit`/`accesskit_android` deps, vendoring README. Base is upstream 5f6afdb; upstream later landed its own (different) implementation in 698c611, which we deliberately do not track. Why 698c611 cannot be the base: it was authored 2026-12-09, three days **after** the fork was vendored (screen 741a69a, 2026-12-06), and the vendored `src/android/accessibility.rs` (65 lines) exists in no upstream commit — a base of 698c611 would make patch #1 delete upstream code (`a11y.rs`, `GpuiInputActivity.java`) the fork never contained. |
| 2 | Improve Android frame pacing and hero transitions (a96196f) | `Mailbox` → `Fifo` present mode (surface pacing). |
| 3 | Cache resting shelf cards and trace frame preparation (60ec5a5) | ATrace `FrameTrace` spans around render/frame-callback phases in `window.rs`. |
| 4 | Try a SurfaceView host … (dbb518f) | host-driven entry: `surface_from_java` (JNI Surface → ANativeWindow) + `seed_host_vm` so the JNI entry point can attach the JVM. |
| 5 | Pass 4: … ARMv7 pipeline (ea37213) | ADPF thermal/headroom governor (`adpf.rs`, removed again in #7) + JNI hooks. |
| 6 | Improve TV hold actions, card artwork, Apps key … (ed625c4) | **IME/keyboard plumbing**: map `AKEYCODE_ALL_APPS` → "all_apps" key intent. |
| 7 | Finish Sprint 5 TV navigation and renderer cleanup (566d5f3) | removes the ADPF experiment (#5). |
| 8 | add wallpaper presets (81eed65) | host entry adjustments for wallpaper-backed rendering. |
| 9 | Complete Sprint 4: Android recreation fix … (b819701) | **activity recreation fix**: `ANDROID_APP`/`PLATFORM` `OnceLock`→`RwLock` so a recreated activity rebinds cleanly, lifecycle-flag reset in `init_platform`, `PLATFORM` cleared on loop exit. |

### vendor/accesskit-android → 1 patch

| # | Patch (screen commit) | Why |
|---|---|---|
| 1 | Preserve Android preview startup fixes … (653a54c) | crash guard in `send_completed_event`: when an accessibility service fires during an activity transition the host view's parent can be null/absent — drop the event instead of unwrapping/panicking. Also drops registry packaging artifacts (`.cargo_vcs_info.json`, `.gitignore`). `java/dev/accesskit/android/Delegate.java` is pristine upstream (upstream ships the compiled `classes.dex` alongside it). |

## Snapshot bump procedure

When a new upstream snapshot must be consumed (e.g. gpui-pre publishes 0.3.13,
or gpui-mobile moves forward):

1. **Obtain the pristine source** for the new version:
   - registry crates (`gpui-pre-wgpu`, `accesskit_android`): `cargo fetch` the
     new version and take the registry copy (cargo has already
     checksum-verified it), or download the `.crate` from crates.io and verify
     its checksum against the index.
   - `gpui-mobile`: `git fetch` upstream and pin the revision; record it.
2. **Create the new base commit** from the pristine source:
   ```bash
   git worktree add /tmp/bump refs/heads/vendor/<fork>
   # replace all files in /tmp/bump with the pristine snapshot
   # (rsync -a --delete --exclude .git, keeping .cargo-ok out), then:
   git add -A && git commit -m "<crate> <version> pristine upstream"
   git tag vendor-base/<crate>/<new-version>   # while HEAD is that commit
   ```
3. **Rebase the patch series** onto the new base:
   ```bash
   git rebase --onto vendor-base/<crate>/<new-version> \
               vendor-base/<crate>/<old-version> refs/heads/vendor/<fork>
   ```
   Resolve conflicts per patch; drop patches the new snapshot already contains
   (`git rebase` skips empty ones). Each patch rebases independently — that is
   the point of the layout.
4. **Report the divergence**: update the patch tables above (rationale per
   patch), and review `git diff vendor-base/<crate>/<new-version> refs/heads/vendor/<fork>`.
5. **Sync the working tree**: copy the branch tip into `vendor/<fork>` on the
   main branch (`rsync -a --delete` from the bump worktree, minus `.git`),
   commit on the main branch referencing the new base tag.
6. **Verify**: `git diff refs/heads/vendor/<fork> HEAD:vendor/<fork>` must be
   empty, then `cargo check --workspace --all-targets` and `cargo test` must
   pass unchanged.

## Rebuilding the branches from scratch

```bash
git clone https://github.com/itsbalamurali/gpui-mobile /tmp/gpui-mobile-upstream
vendor/reconstruct-branches.sh /tmp/gpui-mobile-upstream
```

Requires the pinned versions in the cargo registry cache
(`gpui-pre-wgpu-0.3.12`, `accesskit_android-0.7.5`). The script is idempotent:
rebuilding produces identical commits (timestamps are pinned to the replayed
screen commits).
