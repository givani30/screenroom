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
# The component can own more than one layer, and the drawing layer is listed
# either as "<name>#<id>" or as "<surface id> <name>#<id>". A SurfaceView host
# draws through "SurfaceView[<name>...]" layers instead of the parent window
# layer, so match those too and let the frame history decide.
mapfile -t candidates < <("${device[@]}" shell dumpsys SurfaceFlinger --list |
    awk -v prefix="$package/$activity#" -v surfaceview="SurfaceView[$package/$activity" '
        index($0, prefix) == 1 { print }
        { name = $0; sub(/^[0-9a-f]+ /, "", name) }
        index(name, prefix) == 1 { print }
        index(name, surfaceview) == 1 { print }')
layer=
best=0
for candidate in "${candidates[@]}"; do
    rows=$("${device[@]}" shell "dumpsys SurfaceFlinger --latency '$candidate'" |
        awk '$2 > 0 && $2 < 9223372036854775806 { count++ } END { print count + 0 }')
    if ((rows > best)); then
        best=$rows
        layer=$candidate
    fi
done
if [[ -z $layer ]]; then
    echo "Could not find the native SurfaceFlinger layer for $component" >&2
    exit 1
fi
echo "Sampling SurfaceFlinger layer: $layer" >&2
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
missed_refreshes = sum(max(0, round(interval * 1e6 / period) - 1) for interval in active)
p95_interval = sorted(active)[math.ceil(0.95 * len(active)) - 1]
idle_start = max((presented for _, presented, _ in surface_timestamps("idle-start")[1]), default=0)
idle_frames = len({presented for _, presented, _ in surface_timestamps("idle-end")[1]
                   if presented > idle_start})
print(
    f"{workload}: {1e9 / period:.2f} Hz display, {single_refresh}/{len(active)} "
    f"one-refresh intervals, median {statistics.median(active):.1f} ms, "
    f"{len(intervals) - len(active)} intervals ≥100 ms, {idle_frames} frames in 3 s idle"
)
print(f"Active presentation p95 {p95_interval:.1f} ms, {missed_refreshes} missed refreshes")

if traced == "true":
    stages = [(desired, presented, ready) for desired, presented, ready in timestamps
              if 0 < desired <= ready <= presented]
    if stages:
        ready_ms = statistics.median((ready - desired) / 1e6 for desired, _, ready in stages)
        display_ms = statistics.median((presented - ready) / 1e6 for _, presented, ready in stages)
        print(f"SurfaceFlinger median: desired to ready {ready_ms:.1f} ms, ready to display {display_ms:.1f} ms")

    # Every frame-phase span is a B|tid|name / E|tid pair from ATrace.
    # SurfaceFlinger reports CLOCK_MONOTONIC while atrace reports CLOCK_BOOTTIME,
    # so the input events (which carry their monotonic event time) give the
    # constant offset between the two clocks.
    MARKER = re.compile(
        r"-\s*(\d+)\s+\(\s*\d+\)\s+.*?\s(\d+\.\d+):\s*tracing_mark_write:\s*(.*)$"
    )
    EVENT_TIME = re.compile(r"eventTimeNano=(\d+)")
    phases = (
        "GPU acquire",
        "GPU scene prep",
        "GPU encode instances",
        "GPU encode commands",
        "GPU cache lookup",
        "GPU cache fill",
        "GPU cache hit",
        "GPU submit",
        "GPU present",
    )
    times = {name: [] for name in phases}
    times.update({"GPUI frame": [], "GPUI frame preparation": [], "GPUI render and present": []})
    presents = []  # (GPUI frame start, GPU present end) in atrace seconds
    deliveries = []  # (atrace seconds, monotonic event time in seconds)
    counters = {
        "GPU render elapsed ns": [],
        "GPU cached batches composed": [],
        "GPU cached composite pixels": [],
    }
    stacks = {}
    for line in Path(f"{prefix}.trace").read_text(errors="replace").splitlines():
        marker = MARKER.search(line)
        if not marker:
            continue
        thread, timestamp, payload = marker.groups()
        timestamp = float(timestamp)
        stack = stacks.setdefault(thread, [])
        if payload.startswith("B|"):
            stack.append((timestamp, payload.rsplit("|", 1)[-1]))
        elif payload.startswith("C|"):
            fields = payload.split("|")
            if len(fields) == 4 and fields[2] in counters:
                counters[fields[2]].append(int(fields[3]))
        elif payload.startswith("E") and stack:
            start, name = stack.pop()
            enclosing = stack[-1][1] if stack else None
            if name.startswith("deliverInputEvent") and (event := EVENT_TIME.search(name)):
                deliveries.append((start, int(event.group(1)) / 1e9))
            if name in times:
                times[name].append((timestamp - start) * 1000)
            if name == "GPUI render and present" and enclosing == "GPUI frame":
                times["GPUI frame preparation"].append((start - stack[-1][0]) * 1000)
            if name == "GPU present" and stack and stack[0][1] == "GPUI frame":
                presents.append((stack[0][0], timestamp))
    for name in ("GPUI frame", "GPUI frame preparation", "GPUI render and present", *phases):
        samples = sorted(times[name])
        if samples:
            p90 = samples[math.ceil(0.9 * len(samples)) - 1]
            print(f"{name}: {len(samples)} calls, median {statistics.median(samples):.1f} ms, p90 {p90:.1f} ms")

    gpu_times = sorted(value / 1e6 for value in counters["GPU render elapsed ns"])
    if gpu_times:
        p95 = gpu_times[math.ceil(0.95 * len(gpu_times)) - 1]
        print(f"GPU render timestamps: {len(gpu_times)} samples, median {statistics.median(gpu_times):.1f} ms, p95 {p95:.1f} ms")
    if batches := counters["GPU cached batches composed"]:
        print(f"Cached batches replaced by one composite: median {statistics.median(batches):g} per cache draw")
    if fills := counters["GPU cached composite pixels"]:
        print(f"Cache fill bounds: median {statistics.median(fills):g} pixels")

    # atrace stamps CLOCK_BOOTTIME while SurfaceFlinger reports CLOCK_MONOTONIC.
    # Match the queued buffers to the presented frames in order and use the
    # fastest handoff as the clock offset, so the handoff and end-to-end rows
    # are relative to that frame.
    working = [row for row in stages if row[2] < 2**63 - 2]
    if presents and working:
        presents.sort()
        rows = sorted(working, key=lambda row: row[2])
        count = min(len(presents), len(rows))
        presents, rows = presents[-count:], rows[-count:]
        handoffs = [row[2] / 1e9 - present for (_, present), row in zip(presents, rows)]
        shift = min(handoffs)
        handoff = sorted((value - shift) * 1000 for value in handoffs)
        display = sorted((row[1] - row[2]) / 1e6 for row in rows)
        callback = sorted((row[1] / 1e9 - (start + shift)) * 1000
                          for (start, _), row in zip(presents, rows))
        for label, samples in (("present call to buffer ready", handoff),
                               ("buffer ready to display", display),
                               ("frame callback to display", callback)):
            p90 = samples[math.ceil(0.9 * len(samples)) - 1]
            print(f"{label}: {len(samples)} frames, median {statistics.median(samples):.1f} ms, p90 {p90:.1f} ms")

    # Input-to-display estimate: the first frame whose desired presentation
    # time follows the key, minus the key's own monotonic event time.
    presses = []
    for stamp, event in sorted(deliveries):
        if not presses or stamp - presses[-1][0] > 0.1:
            presses.append((stamp, event))
    latencies = []
    for _, event in presses:
        after = [row for row in working if row[0] / 1e9 > event]
        if after:
            latencies.append((after[0][1] / 1e9 - event) * 1000)
    if latencies:
        latencies.sort()
        p90 = latencies[math.ceil(0.9 * len(latencies)) - 1]
        print(
            f"input to display estimate: {len(latencies)} keys, median "
            f"{statistics.median(latencies):.1f} ms, p90 {p90:.1f} ms, "
            f"slowest {latencies[-1]:.1f} ms"
        )

print(f"Raw captures: {prefix}.*")
PY
