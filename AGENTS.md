# Screenroom development steering

## Development and verification efficiency

- Treat verification as engineering work with a cost. Match its depth to the change’s risk, complexity, and reversibility. Account for runtime, inference and context use, tool overhead, and human intervention.
- Batch related changes before checking them. During development, prefer the cheapest targeted check that provides enough evidence. Run comprehensive checks at meaningful integration boundaries.
- Reuse evidence when the relevant implementation and test conditions are unchanged. Reinspect screenshots, logs, or runtime state only to resolve a specific question. Before an expensive check, identify which engineering decision or acceptance gate its result could change.
- Use the Linux GPUI fixture as the primary development environment. Reserve Android builds and physical-device runs for completed milestones and questions that depend on Android, the renderer, or device performance.
- Request manual verification only when automation cannot provide sufficient evidence. When device access is unavailable, keep working on independent changes.
- Optimize for reliable, completed functionality per unit of time.

## Project conventions

- Keep platform-independent behavior in `crates/screenroom-core`; it must not depend on GPUI, JNI or Android APIs.
- Keep Android glue in the Kotlin host (`screenroom/preview` and `screenroom/shared`) and behind coarse JNI calls.
- Shared GPUI views live in `crates/screenroom-ui`; keep the Linux entry point usable for navigation and layout checks.
- Record build identifiers, checks, device observations and remaining gaps in `screenroom/preview/README.md`.
- Treat `screenroom/preview/legacy-data.md` as the upgrade and recovery runbook. Do not claim cutover acceptance until its device checks have been completed.
