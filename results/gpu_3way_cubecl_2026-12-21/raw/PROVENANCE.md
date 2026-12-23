# Where the raw files come from

Machine: Runpod community pod, RTX 3090 (driver 580.95.05), AMD Ryzen 7 5800X with 6 threads available to the
container, Linux; 2026-12-21, from 10:00Z. `rtx3090/SHA256SUMS` was computed on the pod and checked after the copy.
Spots: `crates/theta-postflop/examples/gpu3_common/mod.rs`; chip EV, no ante.

| Files | Kernel | Code |
|---|---|---|
| `rtx3090/base_kernel/tests_*` | old: binary search per hand and card, 128 units a cube | the sources of 5d53485 (tests do not use its unchecked switch) |
| `rtx3090/raw/tests_*`, `bench_*` | tuned: rank table, chunked walk, 256 units | the sources of 23c524b before its upload change (set-up times are the old uploads') |
| `rtx3090/raw/final_tests_*`, `ab_final.txt` (`new`), `solve.txt` | tuned, new uploads, `df_mulf` | 21862a7 |
| `rtx3090/raw/contraction/canary_old_product.txt` | the product as `a * b` | f5039a2 with `job_logs/df_old_product.rs` as `gpu_df_cube.rs` |
| `rtx3090/raw/contraction/tests_fixed.txt`, `speed_turn.txt` (`fixed`; `oldprod` = 21862a7) | the product fix | f5039a2 |
| `ab_tuning/ab1*` | old against rank table; `unchecked 1` = no bounds checks | old: 5d53485; rank table: uncommitted step on the way to 23c524b |
| `ab_tuning/ab2*` | rank table against rank table + chunks | uncommitted steps on the way to 23c524b |
| `mac/*` | CubeCL's native Metal runtime, M3 Pro, correctness only | old: 816b3c7; tuned: uncommitted step near 23c524b |

`tests_*_df1`: double-float sums (the default); `_df0`: compensated f32 (THETA_GPU3_DF=0). `tests_wgpu_*`: Vulkan. In
`rtx3090/raw/` the wgpu files say "ok" because the solver refuses that device and the tests are SKIPPED; the wgpu
kernel's own results, with its failures, are in `base_kernel/`.

Machine record: `rtx3090/machine_full.txt`.

Pods: d9q6u8yxqz08n5 RTX 4090 21 min $0.119 and 6qhxhf1brngklx RTX 4090 3 min $0.017 (estimates, rate x minutes), both
ended early for slow networks, nothing measured; 7krwhqz1jh1ebq RTX 3090 86 min at $0.22/h, terminated 11:26Z: $0.315 at
the listed rate, $0.297 in Runpod's billing two hours later.

Second session, 2026-12-21 12:12-12:20Z, no results: 8t8bhych2svtw9 (RTX 3090) exited by itself before it was ready, log
lost; mdn05vll1y30f4 (RTX 3090) terminated before it was ready because work paused. About 4 min each; billing showed $0
for both at the time.
