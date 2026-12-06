#!/usr/bin/env bash
set -euo pipefail

usage() {
    cat <<'EOF'
Usage: benchmark-tv.sh [--serial SERIAL] [--component PACKAGE/ACTIVITY]
                       [--workload favorites|hero|rapid-hero] [--trace] OUTPUT_PREFIX

Restarts the preview and measures SurfaceFlinger presentation during D-pad
navigation. Hero workloads expect Continue Watching one row above Favorites.
Use --trace to also capture Android graphics and input events.
EOF
}

serial=
component=local.screenroom.v2/local.screenroom.HomeActivity
workload=favorites
trace=false
while (($#)); do
    case "$1" in
        --serial) serial=${2:?Missing serial}; shift 2 ;;
        --component) component=${2:?Missing component}; shift 2 ;;
        --workload) workload=${2:?Missing workload}; shift 2 ;;
        --trace) trace=true; shift ;;
        -h|--help) usage; exit 0 ;;
        --*) usage >&2; exit 2 ;;
        *) break ;;
    esac
done
if [[ $# != 1 || $component != */* ]]; then
    usage >&2
    exit 2
fi

output=$1
package=${component%/*}
activity=${component#*/}
[[ $activity != .* ]] || activity=$package$activity
case "$workload" in
    favorites) keys="22 21 22 21 22 21 22 21"; pause=0.65 ;;
    hero) keys="22 21 22 21 22 21"; pause=0.62 ;;
    rapid-hero) keys="22 22 22 21 21 21 22 21"; pause=0.06 ;;
    *) usage >&2; exit 2 ;;
esac

device=(adb)
if [[ -n $serial ]]; then
    device+=(-s "$serial")
fi
mkdir -p "$(dirname "$output")"
"${device[@]}" shell am force-stop "$package"
"${device[@]}" shell am start -W -n "$component" > "$output.startup"
sleep 5
layer=$("${device[@]}" shell dumpsys SurfaceFlinger --list |
    awk -v prefix="$package/$activity#" '!found && index($0, prefix) == 1 { print; found = 1 }')
if [[ -z $layer ]]; then
    echo "Could not find the native SurfaceFlinger layer for $component" >&2
    exit 1
fi
if [[ $workload != favorites ]]; then
    "${device[@]}" shell 'input keyevent 19; sleep 1; input keyevent 22; sleep 1; input keyevent 21; sleep 1'
fi

"${device[@]}" shell "dumpsys SurfaceFlinger --latency-clear '$layer'"
if $trace; then
    "${device[@]}" shell atrace -b 8192 -a "$package" --async_start gfx input view >/dev/null
    trap '"${device[@]}" shell atrace --async_stop > "$output.trace"' EXIT
fi
"${device[@]}" shell "for key in $keys; do input keyevent \"\$key\"; sleep $pause; done"
if [[ $workload == rapid-hero ]]; then
    sleep 0.4
fi
if $trace; then
    "${device[@]}" shell atrace --async_stop > "$output.trace"
    trap - EXIT
fi
"${device[@]}" shell "dumpsys SurfaceFlinger --latency '$layer'" > "$output.latency"
sleep 2
"${device[@]}" shell "dumpsys SurfaceFlinger --latency '$layer'" > "$output.idle-start"
sleep 3
"${device[@]}" shell "dumpsys SurfaceFlinger --latency '$layer'" > "$output.idle-end"

python3 - "$output" "$workload" "$trace" <<'PY'
import math
import re
import statistics
import sys
from pathlib import Path

prefix, workload, traced = sys.argv[1:]


def surface_timestamps(suffix):
    header, *rows = Path(f"{prefix}.{suffix}").read_text().splitlines()
    return int(header), sorted({
        (desired, presented, ready)
        for desired, presented, ready in (map(int, row.split()) for row in rows if row.strip())
        if 0 < presented < 2**63 - 1
    }, key=lambda timestamps: timestamps[1])


period, timestamps = surface_timestamps("latency")
frames = sorted({presented for _, presented, _ in timestamps})
if period <= 0 or len(frames) < 2:
    sys.exit("SurfaceFlinger returned too few valid frames.")
intervals = [(right - left) / 1e6 for left, right in zip(frames, frames[1:])]
active = [interval for interval in intervals if interval < 100]
if not active:
    sys.exit("No presentation intervals under 100 ms.")
single_refresh = sum(interval <= period / 1e6 * 1.1 for interval in active)
idle_start = max((presented for _, presented, _ in surface_timestamps("idle-start")[1]), default=0)
idle_frames = len({presented for _, presented, _ in surface_timestamps("idle-end")[1]
                   if presented > idle_start})
print(
    f"{workload}: {1e9 / period:.2f} Hz display, {single_refresh}/{len(active)} "
    f"one-refresh intervals, median {statistics.median(active):.1f} ms, "
    f"{len(intervals) - len(active)} intervals ≥100 ms, {idle_frames} frames in 3 s idle"
)

if traced == "true":
    stages = [(desired, presented, ready) for desired, presented, ready in timestamps
              if 0 < desired <= ready <= presented]
    if stages:
        ready_ms = statistics.median((ready - desired) / 1e6 for desired, _, ready in stages)
        display_ms = statistics.median((presented - ready) / 1e6 for _, presented, ready in stages)
        print(f"SurfaceFlinger median: desired to ready {ready_ms:.1f} ms, ready to display {display_ms:.1f} ms")
    starts = {}
    durations = {}
    trace_sections = {"GPUI frame", "GPUI render and present", "QueuePresentKHR"}
    for line in Path(f"{prefix}.trace").read_text(errors="replace").splitlines():
        event = re.search(r"(?:android_main|gpui-present)-(\d+).*? (\d+\.\d+): tracing_mark_write: (.*)", line)
        if not event:
            continue
        thread, timestamp, marker = event.groups()
        stack = starts.setdefault(thread, [])
        if marker.startswith("B|"):
            stack.append((float(timestamp), marker.rsplit("|", 1)[-1]))
        elif marker.startswith("E") and stack:
            start, name = stack.pop()
            if name in trace_sections:
                durations.setdefault(name, []).append((float(timestamp) - start) * 1000)
            if name == "GPUI render and present" and stack and stack[-1][1] == "GPUI frame":
                durations.setdefault("GPUI frame preparation", []).append((start - stack[-1][0]) * 1000)
    for name in ("GPUI frame", "GPUI frame preparation", "GPUI render and present", "QueuePresentKHR"):
        samples = sorted(durations.get(name, []))
        if samples:
            p90 = samples[math.ceil(0.9 * len(samples)) - 1]
            print(f"{name}: {len(samples)} calls, median {statistics.median(samples):.1f} ms, p90 {p90:.1f} ms")

print(f"Raw captures: {prefix}.*")
PY
