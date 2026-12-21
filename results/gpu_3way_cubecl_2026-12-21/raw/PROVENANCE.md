# Where the raw files come from

Machine: Runpod community pod, RTX 3090 (driver 580.95.05), AMD Ryzen 7 5800X with 6 threads available to the
container, Linux; 2026-12-21, from 10:00Z. `rtx3090/SHA256SUMS` was computed on the pod and checked after the copy.
Spots: `crates/theta-postflop/examples/gpu3_common/mod.rs`; chip EV, no ante.

| Files | Kernel | Code |
|---|---|---|
| `rtx3090/base_kernel/tests_*` | old: binary search per hand and card, 128 units a cube | the sources of 5d53485 (tests do not use its unchecked switch) |
| `rtx3090/raw/tests_*`, `bench_*` | tuned: rank table, chunked walk, 256 units | the sources of 23c524b before its upload change (set-up times are the old uploads') |
| `rtx3090/raw/final_tests_*`, `ab_final.txt` (`new`), `solve.txt` | tuned, new uploads, `df_mulf` | the commit that adds this file |
| `ab_tuning/ab1*` | old against rank table; `unchecked 1` = no bounds checks | old: 5d53485; rank table: uncommitted step on the way to 23c524b |
| `ab_tuning/ab2*` | rank table against rank table + chunks | uncommitted steps on the way to 23c524b |
| `mac/*` | CubeCL's native Metal runtime, M3 Pro, correctness only | old: 816b3c7; tuned: uncommitted step near 23c524b |

`tests_*_df1`: double-float sums (the default); `_df0`: compensated f32 (THETA_GPU3_DF=0). `tests_wgpu_*`: Vulkan. In
`rtx3090/raw/` the wgpu files say "ok" because the solver refuses that device and the tests are SKIPPED; the wgpu
kernel's own results, with its failures, are in `base_kernel/`.

Pods (estimates, rate x minutes): d9q6u8yxqz08n5 RTX 4090 21 min $0.119 and 6qhxhf1brngklx RTX 4090 3 min $0.017, both
ended early for slow networks, nothing measured; 7krwhqz1jh1ebq RTX 3090 at $0.22/h, still running at this commit.
