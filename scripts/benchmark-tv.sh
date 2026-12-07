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
# A smooth paced sequence can exceed SurfaceFlinger's 127-frame history.
# Read once during the sequence while the device-side input loop continues.
if [[ $workload != rapid-hero ]]; then
    (sleep 2.5; "${device[@]}" shell "dumpsys SurfaceFlinger --latency '$layer'" > "$output.mid-latency") &
    mid_reader=$!
else
    : > "$output.mid-latency"
fi
"${device[@]}" shell "for key in $keys; do input keyevent \"\$key\"; sleep $pause; done"
if [[ -n ${mid_reader:-} ]]; then wait "$mid_reader"; fi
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

python3 - "$output" "$workload" "$trace" "$layer" <<'PY'
import math
import re
import statistics
import sys
from bisect import bisect_left, bisect_right
from pathlib import Path

prefix, workload, traced, layer = sys.argv[1:]
layer_name = re.sub(r"^[0-9a-f]+ ", "", layer)


def surface_timestamps(suffix):
    header, *rows = Path(f"{prefix}.{suffix}").read_text().splitlines()
    return int(header), sorted({
        (desired, presented, ready)
        for desired, presented, ready in (map(int, row.split()) for row in rows if row.strip())
        if 0 < presented < 2**63 - 1
    }, key=lambda timestamps: timestamps[1])


period, timestamps = surface_timestamps("latency")
history_may_wrap = len(timestamps) >= 127
mid_file = Path(f"{prefix}.mid-latency")
if mid_file.exists() and mid_file.stat().st_size:
    _, early = surface_timestamps("mid-latency")
    if early:
        history_may_wrap = len(early) >= 127
        timestamps = sorted(set(early).union(timestamps), key=lambda row: row[1])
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
for refreshes in sorted({round(ms * 1e6 / period) for ms in active}):
    count = sum(round(ms * 1e6 / period) == refreshes for ms in active)
    print(f"{refreshes} refresh intervals: {count}")

if traced == "true":
    stages = [(desired, presented, ready) for desired, presented, ready in timestamps
              if 0 < desired <= ready <= presented]
    if stages:
        ready_ms = statistics.median((ready - desired) / 1e6 for desired, _, ready in stages)
        display_ms = statistics.median((presented - ready) / 1e6 for _, presented, ready in stages)
        print(f"SurfaceFlinger median: desired to ready {ready_ms:.1f} ms, ready to display {display_ms:.1f} ms")

    # Every frame-phase span is a B|tid|name / E|tid pair from ATrace.
    MARKER = re.compile(
        r"-\s*(\d+)\s+\(\s*(\d+)\)\s+.*?\s(\d+\.\d+):\s*tracing_mark_write:\s*(.*)$"
    )
    EVENT_TIME = re.compile(r"eventTimeNano=(\d+)")
    BLAST_ACQUIRED = re.compile(r"onFrameAvailable - .*\(f:\d+,a:(\d+)\)")
    BLAST_RELEASE = re.compile(r"releaseBuffer - (.*)\(f:\d+,a:\d+\)frame=(\d+)")
    BLAST_ACQUIRE = re.compile(r"acquireNextBufferLocked - (.*)\(f:\d+,a:\d+\)frame=(\d+)")
    FENCE_QUEUED = re.compile(r"Trace GPU completion fence (\d+)")
    FENCE_WAIT = re.compile(r"waiting for GPU completion (\d+)")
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
        "queueBuffer fence wait",
    )
    times = {name: [] for name in phases}
    times.update({"GPUI frame": [], "GPUI frame preparation": [], "GPUI render and present": []})
    deliveries = set()
    acquired_counts = {}
    acquired_frames = {}
    releases = {}
    queue_waits = []
    completions = {}
    tracked_fences = {}
    clock_offsets = {}
    submitted = {}
    unsignaled_latches = 0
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
        thread, process, timestamp, payload = marker.groups()
        timestamp = float(timestamp)
        stack = stacks.setdefault(thread, [])
        if payload.startswith("B|"):
            name = payload.split("|", 2)[-1]
            if name.startswith("fence unsignaled ") and name.endswith(layer_name):
                unsignaled_latches += 1
            if (acquired := BLAST_ACQUIRED.fullmatch(name)) and any(
                phase == "GPU present" for _, phase in stack
            ):
                count = int(acquired.group(1))
                acquired_counts[count] = acquired_counts.get(count, 0) + 1
            if acquired := BLAST_ACQUIRE.fullmatch(name):
                if any(phase == "GPU present" for _, phase in stack):
                    window, frame = acquired.groups()
                    acquired_frames[process, window, int(frame)] = timestamp
            if released := BLAST_RELEASE.fullmatch(name):
                window, frame = released.groups()
                releases[process, window, int(frame)] = timestamp
            if fence := FENCE_QUEUED.fullmatch(name):
                if thread in submitted and any(phase == "GPU present" for _, phase in stack):
                    tracked_fences[process, int(fence.group(1))] = submitted[thread]
            stack.append((timestamp, name))
        elif payload.startswith("C|"):
            fields = payload.split("|")
            if len(fields) == 4 and fields[2] in counters:
                counters[fields[2]].append(int(fields[3]))
            if len(fields) == 4 and fields[2] == "GPU BOOTTIME minus MONOTONIC ns":
                clock_offsets.setdefault(process, []).append(int(fields[3]))
        elif payload.startswith("E") and stack:
            start, name = stack.pop()
            enclosing = stack[-1][1] if stack else None
            if name.startswith("deliverInputEvent") and (event := EVENT_TIME.search(name)):
                deliveries.add(int(event.group(1)))
            if name in times:
                times[name].append((timestamp - start) * 1000)
            if name == "waitForever":
                parents = {phase for _, phase in stack}
                if {"GPU present", "queueBuffer"} <= parents:
                    times["queueBuffer fence wait"].append((timestamp - start) * 1000)
                    queue_waits.append((process, timestamp - start, timestamp))
                if enclosing and (fence := FENCE_WAIT.fullmatch(enclosing)):
                    completions.setdefault(process, []).append((timestamp, int(fence.group(1))))
            if name == "GPUI render and present" and enclosing == "GPUI frame":
                times["GPUI frame preparation"].append((start - stack[-1][0]) * 1000)
            if name == "GPU submit":
                submitted.pop(thread, None)
                if stack and stack[0][1] == "GPUI frame":
                    submitted[thread] = (stack[0][0], start)
            if name == "GPU present":
                submitted.pop(thread, None)
    for name in ("GPUI frame", "GPUI frame preparation", "GPUI render and present", *phases):
        samples = sorted(times[name])
        if samples:
            p90 = samples[math.ceil(0.9 * len(samples)) - 1]
            print(f"{name}: {len(samples)} calls, median {statistics.median(samples):.1f} ms, p90 {p90:.1f} ms")
    if acquired_counts:
        counts = ", ".join(f"{buffers} acquired × {count} frames"
                           for buffers, count in sorted(acquired_counts.items()))
        print(f"BLAST acquired at enqueue: {counts}")
    if queue_waits and completions:
        # Both threads can wake on the same fence in either order. These
        # matches indicate timing proximity; ATrace does not expose a fence ID.
        waits = [(process, end) for process, duration, end in queue_waits if duration >= 0.001]
        matched = 0
        for process, end in waits:
            signals = completions.get(process, [])
            index = bisect_right(signals, (end - 0.001, math.inf))
            if index < len(signals) and signals[index][0] <= end + 0.001:
                matched += 1
        print(f"Queue waits ≥1 ms ending within 1 ms of GPU completion: {matched}/{len(waits)}")
    lifetimes = sorted((released_at - acquired_frames[key]) * 1000
                       for key, released_at in releases.items() if key in acquired_frames)
    if lifetimes:
        p90 = lifetimes[math.ceil(0.9 * len(lifetimes)) - 1]
        print(f"BLAST acquire to release: {len(lifetimes)} matched frame IDs, "
              f"median {statistics.median(lifetimes):.1f} ms, p90 {p90:.1f} ms")
    print(f"SurfaceFlinger latch attempts with unsignaled fence: {unsignaled_latches}")

    # The GPU monitor wakes shortly after the producer fence signals. Match
    # only unique near-coincident ready timestamps after aligning the clocks.
    ready_rows = sorted((ready, presented) for _, presented, ready in stages)
    candidates = {}
    for process, offsets in clock_offsets.items():
        if max(offsets) - min(offsets) > 100_000:
            continue
        offset = round(statistics.median(offsets))
        for completion, fence in completions.get(process, []):
            frame = tracked_fences.get((process, fence))
            if frame is None:
                continue
            signal = round(completion * 1e9) - offset
            left = bisect_left(ready_rows, (signal - 500_000, 0))
            right = bisect_right(ready_rows, (signal + 500_000, math.inf))
            if right == left + 1:
                callback, submit = frame
                ready, presented = ready_rows[left]
                candidates.setdefault(left, []).append((
                    (ready + offset - submit * 1e9) / 1e6,
                    (presented + offset - callback * 1e9) / 1e6,
                ))
    matched_frames = [matches[0] for matches in candidates.values() if len(matches) == 1]
    if matched_frames:
        print(f"Fence matches to displayed frames: {len(matched_frames)}/{len(ready_rows)}")
        for label, samples in zip(("GPU submit start to buffer ready", "GPUI callback to display"),
                                  zip(*matched_frames)):
            samples = sorted(samples)
            p90 = samples[math.ceil(0.9 * len(samples)) - 1]
            print(f"{label}: median {statistics.median(samples):.1f} ms, p90 {p90:.1f} ms")
        # The workload starts from rest. Classify using the entire display
        # history, so a missing fence match cannot create an artificial gap.
        prior = dict(zip(frames[1:], frames))
        groups = {"first after idle": [], "sustained": []}
        for index, matches in candidates.items():
            if len(matches) == 1:
                presented = ready_rows[index][1]
                if presented not in prior and history_may_wrap:
                    continue  # Oldest surviving frame may be mid-animation.
                first = presented not in prior or presented - prior[presented] >= 100_000_000
                groups["first after idle" if first else "sustained"].append(matches[0][1])
        for label, samples in groups.items():
            if samples:
                print(f"GPUI callback to display ({label}): {len(samples)} frames, "
                      f"median {statistics.median(samples):.1f} ms")

    gpu_times = sorted(value / 1e6 for value in counters["GPU render elapsed ns"])
    if gpu_times:
        p95 = gpu_times[math.ceil(0.95 * len(gpu_times)) - 1]
        print(f"GPU render timestamps: {len(gpu_times)} samples, median {statistics.median(gpu_times):.1f} ms, p95 {p95:.1f} ms")
    if batches := counters["GPU cached batches composed"]:
        print(f"Cached batches replaced by one composite: median {statistics.median(batches):g} per cache draw")
    if fills := counters["GPU cached composite pixels"]:
        print(f"Cache fill bounds: median {statistics.median(fills):g} pixels")

    # Input-to-display estimate: the first frame whose desired presentation
    # time follows the key, minus the key's own monotonic event time.
    # Each synthetic key's down and up events share the same event time,
    # which the set above deduplicates.
    latencies = []
    for event in sorted(deliveries):
        if history_may_wrap and stages and event < stages[0][0]:
            continue  # SurfaceFlinger's ring may have dropped the response.
        after = [row for row in stages if row[0] > event]
        if after:
            latencies.append((after[0][1] - event) / 1e6)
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
