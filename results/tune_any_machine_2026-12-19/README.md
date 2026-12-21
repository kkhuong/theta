# theta tune finds the fastest path on any machine (2026-12-19, slot c)

Decided 2026-12-19: theta tune must reliably find the fastest path on any machine (Apple silicon, Intel Mac, Linux and
Windows with NVIDIA / AMD / Intel GPUs, CPU-only), because "never slower" off this Mac rests entirely on it. Code:
`crates/theta-api/src/tune/device.rs` (module documentation), `crates/theta-runtime/src/tuning.rs` (classes, fallback,
fingerprint), `crates/theta-study/src/spots/device.rs` (the choice in a solve, the GPU's identity). Usage: docs/USAGE.md
§15, "The device: the fastest path on any machine".

**Ante structure**: none; every spot starts postflop (the pot dead money at the root).

## What was built, point by point

1. **Candidates**: `cpu`; `gpu` (Metal: the subtree kernel where it takes the tree, else the breadth-first one, as
   the engine routes it; elsewhere the wgpu kernel on the adapter wgpu picks); `both` at the GPU's share 0.3 and 0.5
   (slot a's measured best shares). A software GPU (lavapipe / llvmpipe / SwiftShader, WARP / Basic Render, Apple's
   paravirtual device) is never measured. **Not yet**: forcing the breadth-first kernel where the subtree one runs
   (needs an override in slot a's `gpu_kernel`), and one candidate per wgpu adapter (the default adapter only).
2. **Time to the target**: a whole `postflop_solve` to 0.3 % of the pot (0.5 % with exact bunching or the quick
   profile; 1 % for the quick profile's turn), build, copies and checks included; a path that misses the target within
   its cap is not eligible. Discrete GPUs' PCIe copies are inside each run's wall time.
3. **Statistics**: warm-up + at least 3 interleaved runs per path; medians; noise = half the spread over the median;
   a non-CPU path needs agreement and a win of max(5 %, 2 x the larger noise); ties go to the CPU.
4. **Memory**: paths over the calibration's room are not run; each path's estimate and the process's peak RSS after
   its runs are recorded (a peak, not each path's own: the runs share one process). A discrete card's own memory is
   checked by its kernel, which refuses a tree that does not fit (then the path is skipped with the reason).
5. **Classes**: street / size / chip EV, payoffs (ICM, bounties) or exact bunching / f32, lowmem, compact (16-bit:
   CPU only). An unmeasured class takes a measured *smaller* class of the same street and feature, else the CPU.
6. **Fingerprint**: CPU model, cores, memory, OS, arch, theta version, the knob registry, and now the build's GPU
   features and `gpu_adapter` (Metal device and macOS version; wgpu adapter, backend, driver). Tuning file format 2.
   A stale file is measured again before the next solve; a solve that still finds it stale says so in `device_note`.
7. **Quiet machine**: load and (macOS) `pmset -g therm` read before each class; busy or throttled marks the class and
   the file (`confidence: low`), and `device_note` says so. Our timings run under `scripts/bench.sh lock --quiet`.
8. **Validation**: the default and thorough profiles end with a holdout (other boards and ranges of measured classes:
   Qh9c4d2s7h wide, As8d5c3h, Jc8s5d3h2c exact, Td6h3c2s ICM; thorough adds the 9s8s4d flop), every path on each,
   `device_holdout` with each spot's regret. CI (`.github/workflows/gpu.yml`): tune --quick end to end on lavapipe
   (Linux) and WARP (Windows) and on an Intel Mac runner, asserting every choice is the CPU.
9. **Modes**: quick (first use), default ("quick mode": a few minutes), thorough (full mode, with the flop). The table
   prints each class's choice, its margin, and every path's median and noise.

## Indicative (busy day, load about 10, quick profile; NOT the decision table)

`quick_busy_day.txt` (before the quick turn spot was made one-size). On a busy machine every class says low
confidence. River chip EV and ICM: the CPU (9-11 ms to 0.5 % of the pot; the GPU 22-27 ms, both 40-44 ms: the split's
fixed costs dominate a river this small). Exact bunching: the GPU, river +55 % (268 vs 121 ms), turn +58 % (10.3 vs
4.3 s).

## The table on this Mac (M3 Pro, 11 cores, 14-core GPU, Metal; night window)

`theta tune` (default profile) under `scripts/bench.sh lock --quiet` (quiet at 23:37, load 2.11), binary of
theta-device-both-wire 13863da (`--features gpu`), its own tuning file. Full text `default_quiet_night.txt`, the
document `../device_both_2026-12-19/raw/tune2/tuning.json`. Times are whole solves to the target (0.3 % of the pot;
0.5 % with exact bunching), medians of 3 after a warm-up, ± the noise. Later classes say low confidence: other agents'
work raised the load during the run (the rule widens the margin to twice the noise, so a noisy path cannot win).

| class | choice | margin | cpu | gpu | both 0.3 | both 0.5 |
|---|---|---|---|---|---|---|
| river/small/chipev | cpu | 0 | 9.7 ms | 17.3 | 37.8 | 38.7 |
| river/small/payoffs | cpu | 0 | 13.5 | 31.3 | 55.9 | 55.6 |
| river/small/exact | gpu | +58.8 % | 317.6 | 130.8 | refused | refused |
| turn/small/chipev | cpu | 0 | 294.0 | 541.6 | 338.0 ±61 % | 373.0 ±50 % |
| turn/small/payoffs | cpu | 0 | 397.2 | 542.3 | 382.7 ±24 % | 493.6 ±36 % |
| turn/small/exact | gpu | +62.4 % | 11482 | 4314 | refused | refused |
| river/small/chipev-lowmem | cpu | 0 | 12.8 | 29.0 | 44.2 | 53.3 |
| river/small/exact-lowmem | gpu | +58.5 % | 262.2 | 108.9 | | |
| turn/small/chipev-lowmem | cpu | 0 | 451.7 | 582.0 | 417.0 ±53 % | 413.0 ±90 % |
| turn/small/exact-lowmem | gpu | +59.4 % | 13867 | 5629 | | |
| river/small/chipev-compact | cpu | 0 | 13.9 | 22.2 | 44.8 | 39.0 |
| river/small/exact-compact | gpu | +65.8 % | 319.5 | 109.3 | | |
| turn/small/chipev-compact | cpu | 0 | 613.6 | 815.9 | 530.4 ±39 % | 782.1 ±47 % |
| turn/small/exact-compact | gpu | +59.2 % | 13823 | 5635 | | |

batch.device: flop **cpu** (the 4-flop report 20.24 s alone, 19.90 s with a GPU worker: 1.7 %, under the 5 % margin).

**Holdout regret** (other spots, every path on each): max **4.8 %**, mean **2.0 %**.

| holdout spot | class | table's choice | fastest | regret |
|---|---|---|---|---|
| Qh9c4d2s7h (wider OOP range) | river/small/chipev | cpu | cpu | 0.0 % |
| As8d5c3h | turn/small/chipev | cpu | both 0.3 | 3.2 % |
| Jc8s5d3h2c | river/small/exact | gpu | gpu | 0.0 % |
| Td6h3c2s (ICM) | turn/small/payoffs | cpu | both 0.3 | 4.8 % |

Reading: exact bunching belongs on the GPU (2.3-3x, every storage); chip EV and ICM on the CPU for rivers (the GPU
1.8-2.5x slower, both 4x: fixed costs); on turns both's median is sometimes a few percent ahead but its runs swing
±24-90 %, so it never clears the noise margin, and the holdout's regret from keeping the CPU stays under the 5 %
margin. Earlier, busier runs (`../device_both_2026-12-19/raw/tune`, `tune_thorough`) gave the same choices.

## Real NVIDIA data (RTX 4090, results/gpu_cloud_2026-12-20_nvidia_geforce_rtx_4090)

Per iteration the wgpu kernel was 1.4-2.6x the container's 17 CPU threads on river_srp, river_big, river_wide and the
turn, 0.07-0.09x on the tiny river_polar: the picture a per-class race is for. That run's `theta tune` lost the GPU
("no GPU adapter") after many probes in one process; fixed here (the probe runs once per process). A re-run with this
branch measures the classes there.

## Overhead

- The hardware probe (`gpu_hardware`, `gpu_unused_reason`) runs only when the GPU is unusable, once per process
  (macOS `ioreg` about 32 ms; Linux `nvidia-smi` / `lspci` / `/sys` reads); `theta tune --show` takes 0.28 s warm.
- A solve's cost record (`observe`): one small JSON file rewritten per theta-kernel solve of 10+ iterations, only with
  a valid tuning file (well under a millisecond against solves of tens of milliseconds and up).
- The background calibration never blocks a solve: it starts a detached low-priority process that waits for a quiet
  machine; until it has saved, auto keeps postflop on the CPU.
