"""Capture a release gameplay run at 1440p DLSS Quality on Windows.

    cargo build --release --locked --example hybrid_bench
    python tools/hybrid_bench.py original
    python tools/hybrid_bench.py balanced

Use --stress on both to start at the round 19/20 transition in rain.
The window needs focus throughout gameplay. No frame generation is requested.
Frame times are consecutive render submissions. The 1% low is 1000 divided
by the mean of the slowest 1% of those intervals in ms. GPU durations are
Vulkan timestamps. Optionally supply --presentmon for a separate ETW trace.
"""
import argparse
import csv
import json
import math
import os
from pathlib import Path
import re
import shutil
import statistics
import struct
import subprocess
import time


ROOT = Path(__file__).resolve().parents[1]
PROFILE = ROOT / "target/release"
RESULTS = ROOT / "target/hybrid"

# Use the game's actual WDDM allocation counter. nvidia-smi reports board totals
# and often has no per-process data on Windows.
VRAM = r"""
$ErrorActionPreference = 'Stop'
$game = Get-Process -Id $args[0]
$category = [System.Diagnostics.PerformanceCounterCategory]::new('GPU Process Memory')
do {
    $names = $category.GetInstanceNames() | Where-Object { $_ -like "pid_$($game.Id)_*" }
    if (!$names) { Start-Sleep -Milliseconds 250 }
} until ($names -or $game.HasExited)
$counters = @($names | ForEach-Object {
    [System.Diagnostics.PerformanceCounter]::new('GPU Process Memory','Dedicated Usage',$_)
})
while (!$game.HasExited) {
    $bytes = ($counters.RawValue | Measure-Object -Sum).Sum
    $now = [DateTimeOffset]::UtcNow.ToUnixTimeMilliseconds()
    Write-Output "$now,$bytes"
    Start-Sleep -Milliseconds 250
}
"""


def capture(args, folder):
    exe = args.exe.resolve()
    if not exe.exists():
        raise FileNotFoundError(f"Build hybrid_bench first: {exe}")
    for dll in ("nvngx_dlss.dll", "nvngx_dlssd.dll"):
        source = exe.parent.parent / dll
        if source.exists() and exe.parent.name == "examples":
            shutil.copyfile(source, exe.parent / dll)
    isolated = folder / "local" / "Origins"
    isolated.mkdir(parents=True)
    settings = Path(os.environ["LOCALAPPDATA"]) / "Origins/settings.json"
    if settings.exists():
        shutil.copyfile(settings, isolated / settings.name)
    env = dict(os.environ, LOCALAPPDATA=str(isolated.parent), ORIGINS_BENCH_DIR=str(folder),
               ORIGINS_RENDERER=args.mode, ORIGINS_DLSS_QUALITY="1", ORIGINS_GPU_TIMINGS="1",
               RUST_LOG="warn,origins=info,bevy_render::renderer=info",
               DISABLE_VULKAN_OW_OBS_CAPTURE="1", DISABLE_VK_LAYER_reshade_1="1")
    if args.stress:
        env["ORIGINS_BENCH_STRESS"] = "1"
    else:
        env.pop("ORIGINS_BENCH_STRESS", None)
    # QPC and Python's perf_counter share an epoch on Windows.
    offset = time.time_ns() - time.perf_counter_ns()
    with ((folder / "game.log").open("wb") as game_log,
          (folder / "capture.log").open("wb") as log,
          (folder / "vram.csv").open("wb") as memory):
        game = subprocess.Popen([exe, "--asset-root", ROOT / "target/assets"], cwd=ROOT, env=env, stdout=game_log,
                                stderr=subprocess.STDOUT, creationflags=subprocess.CREATE_NO_WINDOW)
        monitors = []
        try:
            (folder / "run.json").write_text(json.dumps(dict(
                pid=game.pid, mode=args.mode, stress=args.stress, exe=str(exe),
                offset_ns=offset, rr=env.get("ORIGINS_DLSS_RR", "default"))))
            if args.presentmon:
                monitors.append(subprocess.Popen(
                    [args.presentmon, "--process_id", str(game.pid), "--no_console_stats",
                     "--session_name", f"Origins-{game.pid}", "--terminate_on_proc_exit",
                     "--qpc_time_ms", "--output_file", folder / "presentmon.csv", "--no_track_input"],
                    stdout=log, stderr=log, creationflags=subprocess.CREATE_NO_WINDOW))
            monitors.append(subprocess.Popen(
                ["pwsh", "-NoProfile", "-CommandWithArgs", VRAM, str(game.pid)],
                stdout=memory, stderr=log, creationflags=subprocess.CREATE_NO_WINDOW))
            if game.wait(timeout=180) != 0:
                raise RuntimeError(f"Game failed or interrupted, see {folder / 'game.log'}")
        finally:
            if game.poll() is None:
                game.kill()
                game.wait()
            for program in monitors:
                try:
                    program.wait(timeout=10)
                except subprocess.TimeoutExpired:
                    program.kill()
                    program.wait()


def distribution(values):
    samples = sorted(values)
    return dict(samples=len(samples), mean=statistics.mean(samples),
                p50=statistics.median(samples),
                p95=samples[math.ceil(len(samples) * 0.95) - 1],
                p99=samples[math.ceil(len(samples) * 0.99) - 1])


def gpu_metrics(folder, mode, start, stop):
    log = (folder / "game.log").read_text(encoding="utf-8", errors="replace")
    dlss = re.search(r"DLSS (Super Resolution|Ray Reconstruction) Quality configured", log)
    if not dlss:
        raise ValueError("Game did not confirm DLSS Quality")
    stats = {"dlss_feature": dlss.group(1)}
    matches = re.findall(r"Origins GPU frame=(\d+) scene_ms=([.\d]+) trace_ms=([.\d]+) geometry_ms=([.\d]+)", log)
    samples = [(float(scene), float(trace), float(geometry))
               for frame, scene, trace, geometry in matches
               if start["frame"] <= int(frame) < stop["frame"]]
    if mode != "original" and (not samples or any(trace <= 0 for _, trace, _ in samples)):
        raise ValueError("Missing or zero hybrid GPU timestamps, refusing to report hybrid FPS")
    if mode == "original" and any(trace > 0 for _, trace, _ in samples):
        raise ValueError("Original rendering requested but ray dispatch was recorded")
    if samples:
        for key, values in zip(("scene_ms", "trace_ms", "geometry_ms"), zip(*samples)):
            stats[key] = distribution(values)
    return stats


def summarize(folder):
    for name in ("spawn", "final"):
        with (folder / f"{name}.png").open("rb") as image:
            header = image.read(24)
        if header[:8] != b"\x89PNG\r\n\x1a\n" or struct.unpack(">II", header[16:24]) != (2560, 1440):
            raise ValueError(f"Missing or invalid 1440p {name} screenshot")
    run, start, stop = [json.loads((folder / f"{file}.json").read_text())
                        for file in ("run", "start", "stop")]
    gpu = gpu_metrics(folder, run["mode"], start, stop)
    begin = start["unix_ns"] / 1e6
    end = stop["unix_ns"] / 1e6
    frames = [f for f in json.loads((folder / "submitted.json").read_text())
              if start["frame"] <= f[0] <= stop["frame"]]
    if [f[0] for f in frames] != list(range(start["frame"], stop["frame"] + 1)):
        raise ValueError("Missing render submissions or DLSS inputs in capture window")
    sizes = {(f[2], f[3]) for f in frames}
    if not sizes <= {(1706, 960), (1707, 960)}:
        raise ValueError(f"Could not verify DLSS Quality input size: {sizes}")
    milliseconds = [(b[1] - a[1]) / 1e6 for a, b in zip(frames, frames[1:])]
    if min(milliseconds) <= 0 or not all(map(math.isfinite, milliseconds)):
        raise ValueError("Invalid render submission times")
    slow = sorted(milliseconds, reverse=True)[:math.ceil(len(milliseconds) * 0.01)]
    with (folder / "vram.csv").open() as file:
        memory = [int(size) / 2**20 for stamp, size in filter(None, csv.reader(file))
                  if begin <= int(stamp) < end]
    stats = dict(mode=run["mode"], stress=run["stress"], frames=len(milliseconds),
                 input_sizes=sorted(f"{w}x{h}" for w, h in sizes), output="2560x1440",
                 seconds=sum(milliseconds) / 1e3, fps=1000 / statistics.mean(milliseconds),
                 low_1pct_fps=1000 / statistics.mean(slow),
                 process_peak_mib=max(memory, default=None), memory_samples=len(memory),
                 start=start, stop=stop, gpu=gpu, frame_ms=distribution(milliseconds))
    report = json.dumps(stats, indent=2)
    (folder / "summary.json").write_text(report)
    print(report)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["original", "balanced", "quality", "ultra"])
    parser.add_argument("--stress", action="store_true")
    parser.add_argument("--exe", type=Path, default=PROFILE / "examples/hybrid_bench.exe")
    parser.add_argument("--presentmon", type=Path, help="Optional path to PresentMon 2")
    args = parser.parse_args()
    output = RESULTS / f"{args.mode}-{time.strftime('%Y%m%d-%H%M%S')}"
    print(output, flush=True)
    capture(args, output)
    summarize(output)
