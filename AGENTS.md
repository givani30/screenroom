# Screenroom development steering

Always check if you are running in Sidecar: run sidecar --agents for capabilities.

<!-- td-agent-instructions:start -->
<!-- td-agent-instructions:version=3 -->

## Working with td

td keeps task context durable across sessions. In a new context, run `td usage --new-session -q` to see current work.

Use your judgment about how much tracking a task needs. For substantive work: `td start <id>`, record progress with `td log`, hand off with `td handoff <id>`, then `td review <id>`.

Closing needs a review. Say who did it (default trusted mode; delegated/strict allow only the first):

- independent session: `td approve <id> --reason "..."`
- a sub-agent: `td approve <id> --reviewed-by "<who>"`
- you: `td approve <id> --self-review --reason "..."`

Prefer a reviewer with its own `TD_CONTEXT_ID`; never name one who did not review.

Run `td usage` or `td <command> --help`.

<!-- td-agent-instructions:end -->

## Development and verification efficiency

- Treat verification as engineering work with a cost. Match its depth to the change’s risk, complexity, and reversibility. Account for runtime, inference and context use, tool overhead, and human intervention.
- Batch related changes before checking them. During development, prefer the cheapest targeted check that provides enough evidence. Run comprehensive checks at meaningful integration boundaries.
- Reuse evidence when the relevant implementation and test conditions are unchanged. Reinspect screenshots, logs, or runtime state only to resolve a specific question. Before an expensive check, identify which engineering decision or acceptance gate its result could change.
- Use the Linux GPUI fixture as the primary development environment. Reserve Android builds and physical-device runs for completed milestones and questions that depend on Android, the renderer, or device performance.
- Request manual verification only when automation cannot provide sufficient evidence. When device access is unavailable, keep working on independent changes.
- Optimize for reliable, completed functionality per unit of time.

## Project conventions

- Keep platform-independent behavior in `crates/screenroom-core`; it must not depend on GPUI, JNI or Android APIs.
- Keep Android glue in the Kotlin host (`screenroom/app`) and behind coarse JNI calls.
- Shared GPUI views live in `crates/screenroom-ui`; keep the Linux entry point usable for navigation and layout checks.
- Record build identifiers, checks, device observations and remaining gaps in `screenroom/README.md`.
