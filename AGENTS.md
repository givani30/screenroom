# Screenroom development steering

## Development and verification efficiency

- Treat the Linux GPUI application as the primary development and verification environment.
- Batch related implementation changes before performing integration checks.
- Do not build, install or launch Android APKs after individual component changes.
- Reserve physical-device testing for completed milestones, Android-specific functionality, rendering compatibility and performance measurements.
- Do not request manual user verification unless automated verification is genuinely insufficient.
- Avoid repeatedly validating unchanged functionality.
- When device access is unavailable, continue implementing independent workstreams rather than stopping.
- Prefer comprehensive implementation passes followed by consolidated verification over repetitive implementation–deployment–inspection cycles.
- Optimize for completed functionality per development session, not the number of intermediate checkpoints verified.

## Project conventions

- Keep platform-independent behavior in `crates/screenroom-core`; it must not depend on GPUI, JNI or Android APIs.
- Keep Android glue in the Kotlin host (`screenroom/preview` and `screenroom/shared`) and behind coarse JNI calls.
- Shared GPUI views live in `crates/screenroom-ui`; keep the Linux entry point usable for navigation and layout checks.
- Record build identifiers, checks, device observations and remaining gaps in `screenroom/preview/README.md` as milestones land.
- Update `rust_execution.md` checkboxes only when the stated acceptance evidence exists.
