# Four-map Zombies combat performance

At 4K with Quality ray tracing, DLSS Performance and Ray Reconstruction, the four maps averaged **125.8 FPS** across 17 round-15 fights. Every map averaged above 60 FPS and had a combined 1% low above 60. The slowest full second contained 89 frames.

**The Farm launcher fight had a 57.4 FPS 1% low.** It was the only one of 17 locations below 60 on that measure. Of 32,101 Quality frames, 25 took longer than 16.67 ms. Two frames on Buried took over 33.33 ms. The longer Farm repeat and the second 15-second run reproduced the sub-60 low. Those repeats are listed separately below.

| Map | Fights | Average FPS | Map 1% low | Lowest fight average | Lowest 1% low | Slowest second | Frames over 16.67 ms | Worst frame (ms) |
|---|---:|---:|---:|---:|---:|---:|---:|---:|
| TranZit | 5 | 115.8 | 64.0 | 107.9 | 57.4 | 89 | 19 / 8,693 | 25.6 |
| Die Rise | 4 | 133.3 | 77.7 | 129.2 | 71.8 | 105 | 2 / 8,002 | 17.1 |
| Buried | 4 | 128.4 | 73.6 | 124.4 | 69.7 | 96 | 4 / 7,710 | 38.3 |
| Origins | 4 | 128.2 | 80.3 | 118.3 | 73.6 | 98 | 0 / 7,696 | 16.4 |

The map 1% low uses all frame times for that map. The lowest fight columns keep each location separate. The slowest second comes from a single continuous fight. The counts use the exact frame budget of 1/60 s.

## Combat by renderer

| Rendering | Fights | Average FPS | 1% low | Slowest second | Shots | Kills | Movement (m) |
|---|---:|---:|---:|---:|---:|---:|---:|
| RT off + SR | 17 | 145.0 | 82.2 | 100 | 1,092 | 151 | 397.3 |
| Balanced + RR | 17 | 127.4 | 73.2 | 89 | 1,084 | 149 | 392.5 |
| Quality + RR | 17 | 125.8 | 71.1 | 89 | 1,064 | 165 | 394.7 |

SR means DLSS Super Resolution. RR means DLSS Ray Reconstruction. All three use Performance mode. Numbers below include every measured frame, including the first time a shot or kill effect appeared in the sample.

## Test setup

- Tested the Windows release profile at `8e31a66a` on a Core i7-12700KF, 32 GB RAM and GeForce RTX 4080 with 16 GB VRAM. The later Rust formatting commit did not change gameplay. The Vulkan driver reported 621.40. The desktop ran at 3840 × 2160 and 240 Hz.
- Each sample used one visible, focused, borderless game at 3840 × 2160, DLSS Performance and the game's default `AutoVsync` setting. Ray Reconstruction was on for Balanced and Quality. With ray tracing off the game used DLSS Super Resolution. The hybrid logs reported 1920 × 1080 internal targets. No frame generation.
- Each fight started a fresh game with a separate save and a test-only asset manifest that skips intro playback. A local launcher used the normal game app with developer tools disabled. No other game, compiler or linker ran during captures. The benchmark driver and temporary timers are excluded from the game.
- The driver unlocked doors, placed the player, equipped the selected weapon and seeded a round-15 population with seed `0xb02`. It protected the player from damage. It strafed, aimed at actual zombies, fired bursts, reloaded when empty and alternated aim input for single weapons. Mustang & Sally used the primary trigger. Enemy movement, physics, aiming, weapon effects, scoring, sound and rendering ran in the game at normal speed.
- Ten seconds of warmup preceded each 15-second sample. The trigger could start in the final quarter-second of warmup. Counts include changes during the measured window only. The run checked frame continuity, focus, size, renderer, DLSS mode, weapon ID and actual shots. The sample includes combat stalls. Different movement, enemy positions, reloads and kills make small differences between presets inconclusive.

## Reading the numbers

Each result is **average FPS / 1% low / slowest second (shots, kills)**. Average FPS divides frames by total measured time. The 1% low is 1,000 divided by the mean frame time in milliseconds of the slowest 1% of frames, rounded up to a whole number of frames. The third number is the minimum number of completed game frames in any full rolling second. Timings use wall-clock intervals between successive end-of-frame game updates. Display scanout and input latency were not measured.

Across the 51 main fights, 101,604 frames covered 1,184.5 metres of movement, 3,240 shots and 465 kills. Each fight registered at least one kill. Every measured frame had at least one living enemy. The largest group had 22. The results cover fresh solo sessions with open routes. They do not predict a particular round in a normal progression run.

The goal is 60 FPS at Quality with DLSS Performance and Ray Reconstruction. A short sample can expose a dip but cannot guarantee a floor throughout a complete playthrough.

## Results by location

| Map and location | Weapon | RT off | Balanced | Quality |
|---|---|---:|---:|---:|
| TranZit · Depot | SLDG HAMR | 126.7 / 72.1 / 103 (121, 14) | 114.2 / 73.1 / 100 (103, 15) | 109.5 / 66.2 / 97 (121, 14) |
| TranZit · Diner | Porter’s Mark II Ray Gun | 139.7 / 78.5 / 113 (82, 13) | 124.8 / 67.9 / 106 (82, 13) | 125.0 / 82.0 / 118 (81, 17) |
| TranZit · Farm | Dystopic Demolisher | 168.5 / 104.8 / 149 (8, 9) | 109.3 / 54.6 / 89 (8, 10) | 107.9 / 57.4 / 89 (8, 10) |
| TranZit · Town | Mustang & Sally | 139.9 / 76.5 / 100 (21, 13) | 114.6 / 71.0 / 96 (18, 14) | 115.1 / 71.5 / 94 (19, 14) |
| TranZit · Power station | Porter’s X2 Ray Gun | 164.8 / 98.0 / 143 (30, 14) | 118.7 / 61.7 / 101 (37, 19) | 121.7 / 60.5 / 98 (31, 14) |
| Die Rise · Lobby | Lamentation | 139.5 / 77.6 / 115 (75, 8) | 129.4 / 75.7 / 105 (74, 8) | 131.6 / 78.5 / 118 (76, 9) |
| Die Rise · Freight gap | Porter’s X2 Ray Gun | 157.1 / 110.1 / 143 (37, 6) | 136.6 / 93.3 / 125 (38, 8) | 138.3 / 85.2 / 121 (36, 8) |
| Die Rise · Rooftop | Porter’s Mark II Ray Gun | 145.1 / 81.1 / 110 (82, 3) | 126.7 / 78.4 / 106 (82, 2) | 129.2 / 71.8 / 106 (82, 4) |
| Die Rise · Tower | Mustang & Sally | 151.8 / 94.7 / 129 (23, 2) | 137.1 / 92.2 / 127 (23, 2) | 134.1 / 79.2 / 105 (23, 2) |
| Buried · Mineshaft | LSAT | 143.7 / 86.4 / 124 (97, 6) | 137.3 / 77.8 / 114 (97, 3) | 132.9 / 74.9 / 112 (97, 4) |
| Buried · Overlook | Actuated Neutralizer 94000 | 146.2 / 93.0 / 129 (97, 4) | 143.3 / 91.8 / 136 (97, 1) | 129.8 / 80.8 / 116 (97, 5) |
| Buried · Jail window | Porter’s Mark II Ray Gun | 140.8 / 79.2 / 108 (71, 10) | 128.6 / 83.5 / 113 (79, 9) | 126.7 / 74.3 / 108 (61, 10) |
| Buried · Upper floor | Mustang & Sally | 135.8 / 77.2 / 110 (20, 7) | 126.0 / 79.6 / 111 (19, 5) | 124.4 / 69.7 / 96 (18, 6) |
| Origins · Generator 1 | BoomHilda | 151.5 / 79.9 / 127 (86, 13) | 132.5 / 82.9 / 121 (87, 11) | 127.4 / 73.6 / 98 (84, 12) |
| Origins · Trench | SLDG HAMR | 130.8 / 79.6 / 112 (123, 12) | 120.1 / 80.2 / 109 (121, 11) | 118.3 / 80.3 / 108 (121, 12) |
| Origins · No Man’s Land | Porter’s Mark II Ray Gun | 144.0 / 85.8 / 119 (82, 7) | 136.0 / 90.5 / 123 (82, 6) | 136.1 / 88.7 / 123 (73, 14) |
| Origins · Excavation | Porter’s X2 Ray Gun | 140.0 / 95.4 / 123 (37, 10) | 130.1 / 86.5 / 120 (37, 12) | 130.9 / 90.3 / 120 (36, 10) |

## Additional Quality runs

The original table retains each first valid run. Follow-ups used the same builds, loadouts, settings and starting positions. The longer fights repeat the site with the lowest 1% low on each map, plus the Buried jail where the single longest frame occurred. The final Farm run repeats the original duration.

At the jail the 30-second run recorded 127 shots and 27 kills. Its worst frame was 16.44 ms. The original 38.26 ms stall remains in the main results. At the Farm the longer launcher fight recorded another sub-60 1% low. Its 13 frames over budget occurred in clusters, both within and outside the 200 ms around a shot.

| Map and location | Seconds | Shots | Kills | Average FPS | 1% low | Slowest second | Worst frame (ms) |
|---|---:|---:|---:|---:|---:|---:|---:|
| TranZit · Farm | 30 | 13 | 18 | 107.6 | 59.2 | 89 | 25.2 |
| Die Rise · Rooftop | 30 | 163 | 8 | 125.9 | 72.9 | 98 | 16.9 |
| Buried · Jail window | 30 | 127 | 27 | 117.5 | 75.2 | 102 | 16.4 |
| Origins · Generator 1 | 30 | 143 | 32 | 120.1 | 73.6 | 94 | 16.7 |
| Buried · Upper floor | 30 | 41 | 21 | 119.6 | 80.5 | 100 | 14.3 |
| TranZit · Farm | 15 | 8 | 11 | 106.1 | 54.7 | 84 | 23.7 |

### Farm controls

Three additional 15-second runs kept the Farm starting point and DLSS Performance setting. They are excluded from the three-preset comparison.

| Quality setting | Weapon | Shots | Kills | Average FPS | 1% low | Slowest second |
|---|---|---:|---:|---:|---:|---:|
| Super Resolution | Dystopic Demolisher | 8 | 10 | 128.8 | 81.7 | 121 |
| Ray Reconstruction | SLDG HAMR | 121 | 12 | 111.3 | 59.3 | 92 |
| Super Resolution | SLDG HAMR | 121 | 11 | 129.9 | 82.8 | 118 |

The sub-60 1% low recurred with the HAMR. The Super Resolution trials used the renderer’s own denoising path. Differences in view and enemy movement prevent isolating a specific GPU pass from these two trials. The next investigation should compare GPU pass timings during the same camera turns on the Farm with Ray Reconstruction on and off.

## What changed during profiling

These measurements explain why the changes were made. The profiling runs use different builds and workloads from the release table.

- An earlier stationary release sweep recorded 14 frames over 100 ms on the five-stop TranZit route including warmup. The tower was rewriting its progression file without a side completing. Saving on completion removed this steady flow of writes. The original slowest second at the farm was 39 frames.
- In optimized staging builds, Die Rise lobby render preparation decreased from 8.38 to 2.20 ms. The tower dropped from 8.92 to 1.87 ms. The later build streams visible particle vertices in one buffer and reuses indices. Vulkan camera timestamps stayed close to 6 ms. These are whole-build measurements with matching fixed views.
- In separate moving Depot fights, main update time averaged 14.50 ms before isolating fixed geometry and 10.65 and 10.91 ms in the next build. The same three runs averaged 65.0, 87.6 and 85.6 FPS and recorded 14, 13 and 12 kills. The physics preparation interval dropped from 2.90 ms to 1.80 and 1.77 ms. The transform interval dropped from 3.03 ms to 1.97 and 1.96 ms. Both intervals include overlapping scheduled work.
- Hybrid rendering now updates poses without rebuilding rigid geometry, reduces spare ray instance slots, uploads bone matrices directly and reuses lighting samples across neighboring pixels. At the same internal resolution, Ray Reconstruction used 15 MiB of temporal history. The independent non-RR denoising path used 94 MiB. These figures cover the renderer’s internal history allocations only.

### Instrumented GPU samples

The following stationary Quality captures used an optimized profiling build with Vulkan camera timestamps. Each sample lasted approximately seven seconds at 3840 × 2160 with DLSS Performance and Ray Reconstruction. The GPU averages use 8,579 timestamp samples across 9,223 frames. The main CPU and render threads overlap. The GPU column measures camera work, so adding the columns does not give the frame time. Combat FPS above comes from the release runs.

| Map and location | Average / 1% low / slowest second | Main CPU (ms) | Render prep (ms) | Encode (ms) | GPU camera (ms) |
|---|---:|---:|---:|---:|---:|
| TranZit · Depot | 72.0 / 56.9 / 69 | 11.15 | 5.46 | 2.67 | 7.22 |
| TranZit · Diner | 79.8 / 58.3 / 72 | 10.41 | 4.30 | 2.38 | 6.65 |
| TranZit · Farm | 85.0 / 58.2 / 74 | 10.33 | 2.83 | 2.26 | 7.47 |
| TranZit · Town | 78.5 / 57.8 / 72 | 10.99 | 4.19 | 2.36 | 6.88 |
| TranZit · Power station | 79.0 / 58.2 / 69 | 10.99 | 3.75 | 2.57 | 6.74 |
| Die Rise · Lobby | 56.1 / 40.2 / 50 | 9.47 | 8.38 | 2.96 | 6.00 |
| Die Rise · Freight gap | 64.5 / 45.4 / 56 | 9.37 | 7.63 | 2.19 | 5.98 |
| Die Rise · Rooftop | 63.0 / 49.5 / 59 | 9.00 | 7.97 | 2.09 | 5.75 |
| Die Rise · Tower | 56.0 / 30.0 / 45 | 11.33 | 8.92 | 2.74 | 6.25 |
| Buried · Mineshaft | 95.2 / 67.3 / 89 | 7.08 | 3.74 | 2.26 | 5.71 |
| Buried · Overlook | 85.9 / 61.5 / 78 | 7.84 | 5.15 | 1.85 | 6.24 |
| Buried · Jail window | 74.3 / 54.3 / 69 | 9.23 | 6.12 | 2.37 | 6.07 |
| Buried · Upper floor | 61.5 / 50.1 / 59 | 10.21 | 7.67 | 2.96 | 6.36 |
| Origins · Generator 1 | 102.5 / 72.2 / 95 | 7.51 | 2.80 | 1.77 | 6.13 |
| Origins · Trench | 92.5 / 68.6 / 83 | 8.47 | 3.17 | 2.29 | 5.83 |
| Origins · No Man’s Land | 81.5 / 44.8 / 70 | 9.37 | 4.19 | 2.52 | 5.34 |
| Origins · Excavation | 81.1 / 49.9 / 64 | 9.22 | 4.18 | 2.58 | 5.63 |
