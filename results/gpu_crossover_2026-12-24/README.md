# Where `auto` should take the GPU (2026-12-24)

Measured on `theta-gpu-speed-1224` 297a005a (reviewed, READY; main with the faster x86 CPU code of `theta-cpu-speed-1223` in it), CubeCL on
CUDA. **No default is changed here**; this is a proposal with its numbers.

**Ante structure**: none. Every spot is postflop with the dead money in the pot (3-way 9 or 12, 2-way 1000, river_polar 100). Chip EV, f32.

## The proposal

**3-way on CUDA: `auto_min_decisions("cubecl-cuda")` from 10,000 to 600** (`gpu_multiway_route.rs`). 2-way: nothing to set, `auto` follows
`theta tune` on each machine; it must be run again, since both the CPU and the GPU changed.

- With kernels compiled, every tree measured from 579 decisions up was faster on the GPU, on both machines, at both lengths: 1.3 to 5.1x
  against the most CPU threads run, 2.4 to 9.3x against 4 threads of the 7950X.
- At 65 and 116 decisions it depends on the hands: 877 or more hands win (1.4 to 5.6x), 208 hands lose on the fast desktop CPU (0.61x). The
  stake is under 0.1 s a solve on the desktop. Nothing was measured between 116 and 579, so the proposal does not go there.
- **The price: the first 3-way GPU solve of a process compiles kernels**, about 0.9 to 1.2 s on the 4090's host and 1.9 to 2.2 s on the small card's.
  A one-off short solve near the floor therefore gets slower; from the second solve on it is faster:

  | first solve of a process | CPU, s | GPU with compile, s |
  |---|---|---|
  | turn, 588 decisions, 300 iterations: 4090, 7950X | 1.40 | 1.20 |
  | turn, 579 decisions, 300 iterations: 4090, 7950X | 0.88 | 1.14 |
  | turn, 579 decisions, 50 iterations: 4090, 7950X | 0.15 | 0.96 |
  | turn, 579 decisions, 50 iterations: RTX 2000 Ada, EPYC 7502 | 0.43 | 2.26 |
  | turn, 3,468 decisions, 300 iterations: 4090, 7950X | 3.21 | 1.61 |
  | turn, 3,468 decisions, 300 iterations: RTX 2000 Ada, EPYC 7502 | 8.72 | 4.74 |

- **If one-off command-line solves matter more than sessions**: 3,000 instead of 600. It still loses the first solve on short or narrow
  runs, and gives up 2 to 5x on 600 to 3,000 decisions in a running Theta. Keeping compiled kernels on disk would remove the choice.

## 3-way: 12 to 10,410 decisions

Whole solves of 300 iterations (turn: 100), warm, CPU time over GPU time. "Before" is not in this table: the old GPU code was not run on these
hosts (per iteration on a 4090 it was 3.6x slower on rivers, 1.6x and 1.3x on turns; `results/gpu_speed_2026-12-24`).

| spot | decisions | hands | 4090, 7950X, 8 threads: CPU ms, GPU ms | | 4090, 4 threads | RTX 2000 Ada, EPYC 7502, 6 threads: CPU ms, GPU ms | |
|---|---|---|---|---|---|---|---|
| river_jam | 12 | 877 | 107, 119 | 0.90x | 0.90x | 427, 143 | 2.99x |
| river_narrow | 65 | 208 | 62, 102 | **0.61x** | **0.61x** | 247, 194 | 1.27x |
| river | 65 | 877 | 188, 131 | 1.43x | 2.22x | 793, 180 | 4.41x |
| river_wide | 65 | 2,098 | 503, 257 | 1.96x | 2.96x | 2049, 366 | 5.59x |
| river_mid | 116 | 877 | 223, 136 | 1.64x | 2.37x | 733, 237 | 3.10x |
| turn_check | 579 | 756 | 878, 216 | 4.06x | 7.23x | 2257, 593 | 3.81x |
| turn_jam | 588 | 756 | 1399, 277 | 5.05x | 8.65x | 3578, 820 | 4.36x |
| river_big | 687 | 877 | 764, 277 | 2.75x | 4.93x | 2146, 656 | 3.27x |
| turn_river | 1,011 | 756 | 1251, 308 | 4.07x | 7.13x | 3141, 1059 | 2.97x |
| turn_narrow | 3,468 | 213 | 811, 234 | 3.46x | 6.41x | 2275, 792 | 2.87x |
| turn_mid | 3,468 | 756 | 3213, 649 | 4.95x | 9.25x | 8717, 2545 | 3.43x |
| turn | 10,410 | 756 | 3308, 852 | 3.88x | 7.15x | 8473, 3104 | 2.73x |

Both devices reach about the same accuracy; the last column of [summary.md](summary.md) has it for every row, with spreads and the 50-iteration runs.

## 2-way: whole solves to 0.3 % of the pot

| spot | 4090, 7950X, 8 threads: CPU ms, GPU ms | | RTX 2000 Ada, EPYC 7502, 6 threads: CPU ms, GPU ms | |
|---|---|---|---|---|
| river_polar | 0.1, 4.5 | 0.03x | 0.7, 6.2 | 0.11x |
| river | 2.7, 6.0 | 0.45x | 11.5, 9.0 | 1.28x |
| river_wide | 7.9, 13.8 | 0.57x | 21.6, 19.2 | 1.13x |
| river_big | 14.2, 11.8 | 1.20x | 28.0, 19.0 | 1.48x |
| turn | 182, 84 | **2.17x** | 503, 281 | **1.79x** |
| turn_big | 1994, 732 | **2.72x** | 5071, 3228 | **1.57x** |
| flop | 3534, 1254 | **2.82x** | 8224, 4856 | **1.69x** |

- Turns and flops: the GPU, on both machines. Small rivers depend on the machine, which is why measuring each one is right.
- `theta tune` puts all these rivers in one class (small), though they run from 0.45x to 1.20x on one machine. The stake is a few
  milliseconds a solve; it adds up only in runs of thousands of rivers.
- turn_big took the GPU 275 iterations and the CPU 225 (the rounding spread seen before); that is in the times.

## Machines and method

- RTX 4090, driver 595.112.13, Ryzen 9 7950X, container quota 13.6 CPUs: 8 and 4 threads. RTX 2000 Ada, same driver, EPYC 7502, quota 6.8: 6 threads.
  Threads were kept inside the quota, as a throttled CPU would flatter the GPU. A 7950X with all 16 cores free would do better than this.
- 3-way: `RACE=N gpu3_cubecl_bench`, 5 runs a device in turn, set-up and write-back in the GPU's time, no exploitability checks in
  either. 2-way: `gpu_profile SPOT solve cpusolve`, checks included. Tables: `python3 summary.py`.
- The small card's 4-thread repeat was cut short and is only partly in the raw data.

## Not measured

3-way flops against the new CPU code (they were 2.9 to 4.6x before it, and are above either floor), 3-way ICM and bounties, 16-bit, other
storages, Vulkan, Metal, AMD, Intel. `auto` stays on the CPU for 3-way on backends other than CUDA.

**Cost**: $0.22 of Runpod ($0.163 and $0.056, ledger estimates).
