# theta tune finds the fastest path on any machine (2026-12-19, slot c)

Kevin 2026-12-19: theta tune must reliably find the fastest path on any machine (Apple silicon, Intel Mac, Linux and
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

## Quiet-machine table and holdout regret

Pending: the night window, `results/device_both_2026-12-19/night.sh` (`raw/tune`, `raw/tune_thorough`), copied here.
