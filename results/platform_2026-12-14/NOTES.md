# Platform measurements, 2026-12-14 (M3 Pro, macOS, busy machine: load average 29-42 from other streams)

## System libm vs pinned libm (fdlibm) for exp / exp_m1
`expbench_main.rs` (own crate, release, codegen-units 1, libm =0.2.16): 4096 arguments in [-12.3, -0.001]
(the DE-ICM range), 2000 passes, 3 rounds.
- Apple libm `f64::exp` + `exp_m1`: 92-138 ms; `libm::exp` + `libm::expm1`: 331-392 ms (2.8-4.3x slower).
- Last-bit differences: exp 375/4096 (9.2%), expm1 111/4096 (2.7%) arguments.
So DE-ICM (`theta-core/src/mtt_de.rs`, system `exp`/`exp_m1`) gives different last bits on macOS and on Linux/Windows,
and pinning it to the `libm` crate would cost speed. Not changed; options in docs/PLATFORMS.md.

## Postflop result vs thread count
`postflop_threads_det.upi.tmpl` (Kh7d2c, small ranges, 1 size per street, cap 1, 4 iterations), target/release/theta-upi
built 02:54: `set_threads` 1, 4, 11, 11 again -> byte-identical output (EVs, exploitability, root strategy to 9 digits).
Wall time 50 s / 63 s / 50 s / 53 s: no speedup from threads on this spot (machine oversubscribed, but also: most time
in `eval::river_live_order` / `eval::eval` / sorting per visit, `sample` of the 1-thread run).
