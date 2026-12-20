# Real-GPU measurement of the wgpu kernel: NVIDIA GeForce RTX 4090 (2026-12-20)

Made by `scripts/gpu-cloud/bench_gpu.sh` (the plan of results/gpu_xplat_2026-12-19/README.md) on a rented
container; machine, driver and Vulkan adapter in `machine.txt`, `raw/nvidia-smi.txt`, `raw/vulkaninfo.txt`.

**Ante structure**: none; every spot is postflop, no ante; the dead money is in the pot (1000 chips; river_polar 100).

Settings: `wgpu_bench SPOT ITERATIONS PAYOFF STORAGE`, release build with `--features gpu-wgpu`,
`WGPU_BACKEND=vulkan`; CPU = theta's fast DCFR kernel on all 20 vCPU (rayon) unless the label ends in
`cpu1` (one thread); GPU = `gpu_wgpu::WgpuSolver` (bounds-checked shader, best cut), first iteration excluded as
warm-up, build time (flattening + pipeline) reported separately; medians of 3 runs per side. `nb1`: one set of sweep
rows (`THETA_GPU_SUBTREE_NB=1`) instead of two. Spots: gpu_bench's (river = river_srp Kh7d2c5s9h, river_polar
KcQd7h4s2c, river_big, river_wide 1081 x 1081, turn Kh7d2c5s); icm = 50/30/20 with a third stack of 2000;
li = low_memory (DCFR+ last iterate, no sums). Raw output per run in `raw/<label>.txt`, all results in
`raw/results.jsonl`; the kernel's tests in `raw/tests.txt`; theta tune (if it ran) in `raw/tune.json`.

Not run: the unchecked-shader A/B (`create_shader_module_trusted` is not wired in yet: it is an `unsafe` call that
needs its unsafe-gate entry, a separate change).

```
theta GPU benchmark: NVIDIA GeForce RTX 4090, 20 vCPU, commit af6a3afa7857
postflop, no ante; dead money in the pot (1000 chips; river_polar 100). ms per iteration, medians of 3.
label                     iters     cpu_ms     gpu_ms  cpu/gpu  gain_cpu%  gain_gpu% note
river_polar_plain_f32      5000   0.000789   0.029013 0.027187   0.004600   0.004635 
river_polar_icm_f32        5000   0.000922   0.029249 0.031512   0.000209   0.000209 
river_polar_plain_li       5000   0.001087   0.028910 0.037587   0.743677   0.742236 
river_plain_f32            1000   0.045104   0.069563 0.648390   0.001600   0.001587 
river_icm_f32              1000   0.042580   0.069819 0.609870   0.000005   0.000005 
river_plain_li             1000   0.044880   0.071493 0.627756   0.006486   0.007066 
river_big_plain_f32         300   0.186216   0.204657 0.909893   0.041658   0.041657 
river_big_icm_f32           300   0.193553   0.204280 0.947491   0.000216   0.000200 
river_big_plain_li          300   0.205155   0.201711 1.017075   0.070770   0.049040 
river_wide_plain_f32        300   0.135674   0.126071 1.076172   0.031459   0.031459 
river_wide_icm_f32          300   0.132063   0.125456 1.052660   0.000086   0.000086 
river_wide_plain_li         300   0.144863   0.129082 1.122253   0.047538   0.047216 
turn_plain_f32              100   1.456058   1.293562 1.125619   0.385027   0.425589 
turn_icm_f32                100   1.512576   1.318658 1.147058   0.001265   0.001322 
turn_plain_li               100   1.532902   1.286389 1.191631   1.687485   2.135156 
river_polar_plain_f32_nb1   5000          -   0.029783        -          -   0.004635 
river_plain_f32_nb1        1000          -   0.067522        -          -   0.001587 
river_big_plain_f32_nb1     300          -   0.204042        -          -   0.041657 
river_wide_plain_f32_nb1    300          -   0.124168        -          -   0.031459 
turn_plain_f32_nb1          100          -   1.281887        -          -   0.425589 
river_plain_f32_cpu1       1000   0.042463          -        -   0.001600          - 
turn_plain_f32_cpu1         100  11.059017          -        -   0.385027          - 
kernel tests: exit 0 (3 ok, 0 failed)
```
