Raw output of the rented-machine runs (RTX 4090, Runpod secure cloud, 2026-12-24).

| folder | code | machine | what counts |
|---|---|---|---|
| `run1` | the first kernel: one launch per round, no skipping, every batch on the device | EPYC 75F3, quota of 15 cores | micro (ICM, thresholds), whole trees; its Vulkan rows show the f32 averaging error |
| `run2` | compacted lists, guarded averages, batches from 640 hands on | EPYC 7K62, quota of 10 cores | CPU and CUDA rows, batch sizes. **Every `vulkan_*` file and row is a CPU run**: the pod had no working Vulkan driver, the solver fell back and said so (`failed:` in the device lines), the script did not stop. `fgs_bench` now does |
| `run3` | the final kernel | the same pod, Vulkan working | everything: the numbers of the README |
| `run4` | run 3 with uploads in 16 MB pieces | the same pod | micro, ft9 depth 2 (stopped after it): no gain, the change was dropped |
| `run5` | the final code; also 3, 4 and 7 players | Ryzen 9 7950X, 13 threads | whole trees at the depths automatic depth gives; batch limits (`f64`: 832 hands, `half`: 416, `all`: 1) |

`*.dump.gz`: every end equity of the tree (`FGS_BENCH_DUMP`); `gaps.txt` compares them with the CPU's. `cpu_profile.*`: section 1.
`study_skips.rs`: the test that counted searches whose inputs did not change (it went into `fgs/gpu/tests.rs`).
