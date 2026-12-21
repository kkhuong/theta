# wgpu on Metal vs Theta's native Metal kernels, M3 Pro (2026-12-20, slot c)

Kevin's question: is the portable wgpu kernel (`gpu_wgpu`, WGSL through wgpu's Metal backend) as good as the native Metal
kernels on this Mac? His rule, decided beforehand: if there is no meaningful difference (speed within ~5 %, the same
answers), Theta moves to one wgpu kernel for every platform. If there is a difference, the Metal kernels stay and every
GPU feature is ported to wgpu as well.

## Verdict: DIFFERENCE. Keep the Metal kernels and port the GPU features to wgpu as well.

- **Speed.** Where Theta's router actually uses the GPU, wgpu on Metal is **1.3-2.7x slower** than the best native
  kernel:

  | class | wgpu / best Metal |
  |---|---|
  | rivers | 1.3-2.2x |
  | turns | 2.5-2.7x |
  | the small flop | 1.8-1.9x |

  The only exception is a tiny-range river (river_polar). There wgpu is 0.86-0.96x the breadth-first kernel, because
  its subtree walk has no per-card SIMD scan.
- **Bounds checks.** Turning them off (the `create_shader_module_trusted` prototype) gains 16-40 %. wgpu is still
  1.6-2.2x behind on turns and rivers.
- **Memory.** wgpu also carries a memory penalty that changes what fits. The small flop's peak footprint is **2.6 GB
  against 0.45 GB** (subtree) or 1.0 GB (breadth-first) for native Metal, against 0.55 GB on the CPU. Each sync of the
  sums (once per chunk of 10-50 iterations in the solve loop) costs **137 ms against 0.6 ms**.
- **Accuracy.** Once fast math is off (prototype), the answers are the same as native Metal and the CPU.
- **Feature gaps.** wgpu cannot run exact bunching or the compact (8-bit) storage at all.

**Ante structure:** none. Every spot is postflop, no ante, and the dead money is in the pot (1000 chips; river_polar 100).

## Settings

- **Machine and build.** Apple M3 Pro (11 CPU cores, 14-core GPU, Metal 4, 18 GB), macOS 26.5.1. Main at 356dbde, in
  slot c.
- **Binary.** `cargo build --release -p theta-postflop --features gpu,gpu-wgpu --example wgpu_vs_metal`. wgpu 31.0.1
  and naga 31.0.1, Metal backend. The shader is bounds-checked unless the variant says otherwise.
- **Spots** (the same games as gpu_bench and wgpu_bench):
  - river: river_srp Kh7d2c5s9h, BB defend vs BTN open, stack 2000, bets 33 / 75 % + all-in, cap 2.
  - river_polar: KcQd7h4s2c, KK,65s vs QQ, pot 100, stack 100.
  - river_big: 6 bet sizes, 2 raise sizes, cap 3.
  - river_wide: 1081 x 1081 combos.
  - turn: Kh7d2c5s.
  - flop: Kh7d2c, one 75 % bet per street, no raises, cap 1, stack 3500. This is the small flop of pf_perf and
    gpu_bench.
- **Payoffs.** plain = chip EV. icm = 50/30/20 with a third stack of 2000. exact = exact bunching of two folded
  players.
- **Storage.**
  - f32: DCFR with strategy sums.
  - li: low_memory, DCFR+ last iterate, no sums.
  - compact: li with 8-bit river rows.
- **Paths:**
  - cpu: Theta's fast DCFR kernel, 11 rayon threads.
  - metal_sub: `gpu_subtree::SubtreeSolver`, shared buffers.
  - metal_bf: `gpu::GpuSolver`, breadth-first.
  - wgpu: `gpu_wgpu::WgpuSolver`, as on main.
  - Three prototype variants from `raw/proto.patch` and `raw/wgpu-hal-math.patch`:
    - wgpu_safe: fast math off, `MTLMathMode::Safe`.
    - wgpu_unchk: no bounds checks.
    - wgpu_safe_unchk: both.
- **Protocol** (`run.sh`, run under `scripts/bench.sh lock --quiet` from 02:00 to 02:11; the machine was quiet,
  1-minute load under 3):
  - Each case runs 3 repeats.
  - Every run is a fresh process under `/usr/bin/time -l`, with the order of the paths rotated every repeat.
  - GPU paths: the solver is built twice. The first build is cold (the device, the compile, the upload). The second
    is warm, with the compiled kernel cached.
  - The first iteration is timed alone and excluded from the ms per iteration.
  - `sync_strategy_sums` (what the solve loop calls after each chunk) is timed 5 times and the median taken.
  - Then `finish`.
  - A second pass (`BUILDS=1`, one build, one run per path) gives the peak RSS and peak footprint.
- **Files.**
  - `raw/runs.tsv`: every run's JSON line.
  - `summary.md`: every table, made by `snake summarize.py raw/runs.tsv`.
  - The example: `crates/theta-postflop/examples/wgpu_vs_metal.rs`.

## Speed: ms per iteration (medians of 3)

| case | CPU | Metal subtree | Metal breadth-first | wgpu | wgpu fast math off | wgpu unchecked | wgpu off + unchecked | **wgpu / best Metal** | off + unchecked / best Metal |
|---|---|---|---|---|---|---|---|---|---|
| river_polar plain f32 (5000 it) | 0.0012 | 0.1222 | 0.0548 | 0.0519 | 0.0534 | 0.0406 | 0.0435 | **0.95** | 0.79 |
| river_polar icm f32 | 0.0015 | 0.1191 | 0.0547 | 0.0523 | 0.0550 | 0.0415 | 0.0450 | **0.96** | 0.82 |
| river_polar plain li | 0.0018 | 0.1242 | 0.0570 | 0.0493 | 0.0512 | 0.0399 | 0.0423 | **0.86** | 0.74 |
| river plain f32 (1000 it) | 0.0616 | 0.0612 | 0.1114 | 0.1121 | 0.1153 | 0.0927 | 0.0961 | **1.83** | 1.57 |
| river icm f32 | 0.0615 | 0.0842 | 0.1100 | 0.1116 | 0.1148 | 0.0932 | 0.0958 | **1.33** | 1.14 |
| river plain li | 0.0652 | 0.0579 | 0.1114 | 0.1093 | 0.1116 | 0.0894 | 0.0927 | **1.89** | 1.60 |
| river_big plain f32 (300 it) | 0.2654 | 0.1428 | 0.1671 | 0.2863 | 0.2896 | 0.2386 | 0.2387 | **2.00** | 1.67 |
| river_big icm f32 | 0.2756 | 0.1427 | 0.1633 | 0.2860 | 0.2880 | 0.2348 | 0.2390 | **2.00** | 1.67 |
| river_big plain li | 0.2985 | 0.1333 | 0.1646 | 0.2803 | 0.2825 | 0.2279 | 0.2280 | **2.10** | 1.71 |
| river_wide plain f32 (300 it) | 0.2030 | 0.1509 | 0.2604 | 0.2257 | 0.2349 | 0.1418 | 0.1517 | **1.50** | 1.01 |
| river_wide icm f32 | 0.2029 | 0.1379 | 0.2608 | 0.2257 | 0.2344 | 0.1421 | 0.1506 | **1.64** | 1.09 |
| river_wide plain li | 0.2190 | 0.0994 | 0.2612 | 0.2171 | 0.2220 | 0.1358 | 0.1438 | **2.18** | 1.45 |
| turn plain f32 (200 it) | 2.2366 | 2.9908 | 3.7847 | 7.5658 | 7.6490 | 6.3698 | 6.4180 | **2.53** | 2.15 |
| turn icm f32 | 2.3919 | 3.0351 | 3.8224 | 7.6944 | 7.7581 | 6.4804 | 6.5343 | **2.54** | 2.15 |
| turn plain li | 2.3055 | 2.6768 | 3.6616 | 7.2554 | 7.4031 | 6.0037 | 6.1445 | **2.71** | 2.30 |
| flop plain f32 (20 it) | 55.89 | 130.62 | 96.96 | 174.94 | 179.59 | 154.17 | 147.10 | **1.80** | 1.52 |
| flop plain li | 55.07 | 123.82 | 93.00 | 173.73 | 175.21 | 135.99 | 139.80 | **1.87** | 1.50 |
| river compact | 0.0993 | 0.0927 | 0.1565 | refused | | | | - | - |
| turn compact | 3.1505 | 3.1194 | 3.8553 | refused | | | | - | - |
| flop compact | 70.64 | 153.05 | 95.56 | refused | | | | - | - |
| river exact bunching | 3.1058 | refused | 0.2575 | refused | | | | - | - |
| turn exact bunching | 104.91 | refused | 25.42 | refused | | | | - | - |

The refusals:
- compact: "the subtree kernel has f32 storage only (16-bit and compact storage run on the CPU)".
- exact bunching, on both subtree kernels: "the subtree kernel has no bunching yet". Only the Metal breadth-first
  kernel runs it, at 4.1-12x the CPU's speed: the GPU's biggest win on this Mac.

Two side observations. Neither changes the verdict.
- On this Mac the CPU is still faster than every GPU path, except exact bunching and some rivers where the native
  subtree kernel is ahead (results/gpu_subtree_2026-12-18; `auto` keeps those on the CPU).
- The best native kernel is the one the router picks: breadth-first for river_polar and flops, subtree for the rest.
  The ratios above are against the best of the two.

## Accuracy: mean exploitability (% of the pot) and OOP EV after the same iterations

Every path matches the CPU in DCFR with sums (f32 and ICM): exploitability within f32 noise, EVs to 0.03 chips of
1000. The last-iterate (li) runs wander for every GPU path, the native ones included, because a last iterate magnifies
the order of the f32 sums:

| case | metal_sub | metal_bf | wgpu (fast math off) |
|---|---|---|---|
| turn li, CPU 0.1727 | 0.1877 | 0.1974 | 0.1960 |
| flop li, CPU 7.365 | 6.835 | 6.719 | 7.266 |

wgpu with fast math off sits inside the native kernels' spread. See summary.md for every case.

### Fast math: the cause of the low_memory turn drift, and the fix

wgpu-hal 31 builds every Metal library in `compile_msl_library` with default `MTLCompileOptions`, so fast math is on.
wgpu has no setting to change it. Theta's native kernels call `setFastMathEnabled(false)`.

Prototype: a copy of wgpu-hal with a `THETA_WGPU_MATH` switch (`raw/wgpu-hal-math.patch`, used through
`[patch.crates-io]`). It was tested on the test that showed the drift, `gpu_wgpu::tests::wgpu_low_memory_matches_the_cpu_kernel`:
the turn Ks7d2c5h, low_memory, 200 iterations, pot 100, stack 150.

| wgpu Metal math mode | turn exploitability | CPU | river (Ks7d2c5h9s) vs CPU 0.21859 |
|---|---|---|---|
| default (fast) | **0.49336** | 0.14520 | 0.21858 |
| `MTLMathMode::Safe`, or `setFastMathEnabled(false)` (the same bits) | **0.14315** | 0.14520 | 0.21860 |
| `MTLMathMode::Relaxed` | 0.20639 | 0.14520 | 0.21858 |

For reference, lavapipe gives 0.159 on the same turn (results/gpu_xplat_2026-12-19). Relaxed mode keeps IEEE
inf/NaN handling but still drifts, so the cause is fast math's reassociation and approximate operations, not NaN
handling.

**The fix costs 1-4 % speed** (the "fast math off" column against wgpu) and gives the same answers as native Metal.
Two ways to ship it:
1. **A one-line wgpu-hal change** exposing the math mode, sent upstream and carried meanwhile as a
   `[patch.crates-io]` on a vendored copy.
2. **Without patching wgpu:** naga's MSL output passed through `create_shader_module_passthrough` (MSL), with
   `#pragma METAL fp math_mode(safe)` at the top. This one is not verified here: the offline Metal toolchain is not
   installed, and wiring the passthrough's bindings is a bigger change.

Option 1 is the small, contained one.

## Overheads

| case | path | 1st iteration ms | sync per chunk ms | GPU bytes | peak RSS MB | peak footprint MB |
|---|---|---|---|---|---|---|
| river | Metal subtree | 2.2 | 0.000 | 60 KB | 21 | 71 |
| river | wgpu | 2.6 | 0.39 | 212 KB | 39 | 168 |
| turn f32 | Metal subtree | 5.1 | 0.017 | 1.8 MB | 34 | 73 |
| turn f32 | wgpu | 9.3 | 4.16 | 20.9 MB | 127 | 222 |
| turn li | Metal subtree | 9.5 | 0.015 | 1.8 MB | 33 | 74 |
| turn li | wgpu | 8.1 | 1.97 | 11.4 MB | 109 | 194 |
| flop f32 | CPU | - | - | - | 552 | 547 |
| flop f32 | Metal subtree | 108 | 0.58 | 73 MB | 459 | 450 |
| flop f32 | Metal breadth-first | 135 | 4.4 | 844 MB | 973 | 992 |
| flop f32 | wgpu | 202 | **137** | 544 MB | 2019 | **2602** |
| flop li | Metal subtree | 102 | 0.51 | 73 MB | 459 | 449 |
| flop li | wgpu | 150 | **67** | 290 MB | 1273 | **1830** |

- **Copies.** The native kernels wrap the game's own rows in shared-storage buffers, so a sync is free. wgpu cannot wrap
  host memory. It holds its own copy of the regrets and sums, and every `sync_strategy_sums` copies both back through
  a staging buffer and then scatters them into the game.
  - The solve loop syncs after every chunk of 10-50 iterations. That adds 137 / (10-50) ms to each 175 ms flop
    iteration, which is 1.6-8 %, and 1-5 % on the turn.
  - Nothing is copied per iteration apart from a small parameter write.
- **Memory.** wgpu's flop peaks at 4-6x the native footprint:
  - the GPU copy of the rows;
  - the staging buffers and `Vec` copies of each readback;
  - at build time, the gathered rows plus their byte copy plus wgpu's upload staging.
  - On top of that, about 100 MB of fixed overhead from wgpu and naga, visible on every small river.
  - Part of it can be fixed (chunked or mapped staging, no intermediate `Vec`s). Two copies of the rows are structural
    while wgpu has no way to wrap host memory. On 18 GB that is the difference between a flop that fits and one that
    does not.
- **Compile time and first solve.**
  - With the OS shader cache warm, the cold build (device + compile + upload) is 20-25 ms for both on rivers and
    turns, and 0.3-0.4 s for wgpu against 0.12 s (breadth-first) or 0.7 s (subtree) on the flop.
  - The first-ever compile of a shader (the smoke runs) took 0.18-0.53 s for native Metal and 0.4-1.0 s for wgpu.
  - Warm builds are similar: wgpu 0.1-8 ms against 0.5-5 ms on rivers and turns. On the flop the native subtree
    kernel's build is about 0.7 s, the slowest of the three.
  - The first iteration is similar on every path: 2-3 ms on rivers, 5-10 ms on the turn.

## Why wgpu is slower, and what is fixable

1. **Bounds checks.** wgpu's default checked shader clamps every buffer index. Dropping them is worth 16-40 %. This is
   fixable now: `create_shader_module_trusted`, behind the unsafe gate with differential tests. It is the largest
   single item.
2. **No subgroup operations.** The native kernel's terminal sweep uses `simd_prefix_exclusive_sum`, `simd_sum` and
   `simd_shuffle`. The WGSL kernel runs serial chunked prefix sums with extra barriers, chosen so the bits stay
   identical across vendors. This is the main remaining gap on turns, which spend most of their time in showdown
   sweeps: still 2.15-2.3x after the bounds-check fix.
   - Partly fixable: wgpu exposes `Features::SUBGROUP` on Metal, Vulkan and DX12, so a subgroup sweep can be built
     where the adapter has subgroups, keeping the serial one as the fallback and the reference.
   - The cost is cross-vendor bit identity, which would then hold only per subgroup size.
3. **Node records in device memory.** The native kernel caches node records and coefficients in threadgroup memory;
   WGSL reads them from device memory, because of WGSL's uniformity rules and FXC. This could be revisited on
   Metal/Vulkan-only builds.
4. **Copies and memory.** See Overheads. Partly fixable (chunked staging, no intermediate copies), but not down to zero.
5. **Fast math.** This one is an accuracy issue, not speed. It has a small fix (above), at a cost of 1-4 % speed.

Where wgpu wins: on a tiny range (river_polar, about 10 hands), wgpu's subtree walk beats the native subtree kernel
2.3x and the native breadth-first kernel 4-16 %, because the native kernel's 32-thread threadgroup scans the 52 card
segments one by one. The same `PARTS` split could be brought back to the Metal subtree kernel.

## Next: the wgpu ports, in priority order

The Metal kernels stay the macOS default. wgpu gets every GPU feature, so Linux and Windows have it too:

1. **Fast math off on Metal.** A one-line wgpu-hal option, upstreamed and patched meanwhile. Then the low_memory turn
   bar can be checked on wgpu's Metal backend again.
2. **The unchecked shader** (`create_shader_module_trusted`, an unsafe-gate entry with differential tests): 16-40 %
   everywhere.
3. **A subgroup terminal sweep** where `Features::SUBGROUP` exists, with the serial sweep as fallback and reference.
4. **Cut the host copies:** chunked, mapped staging and no intermediate `Vec`s on upload and readback. Sync only the
   sums the reader needs.
5. **Exact bunching.** The biggest GPU win measured: 4-12x the CPU on Metal breadth-first. Port it to the shared
   `subtree_plan` once, so both subtree kernels (Metal and wgpu) get it.
6. **Flops.** A breadth-first-style top tree or a parallel top walk. The top tree of the subtree walk is serial on both
   kernels; the native breadth-first kernel is the router's flop choice.
7. **Compact 8-bit rows** in wgpu (`rows8`: the Metal subtree kernel has them since 2026-12-19).
8. **Small ranges:** wgpu already handles them better than Metal subtree; nothing to port. The Metal subtree kernel
   could take wgpu's `PARTS` split instead.
9. **The both/batch worker** (`gpu_split`) over wgpu.

Revisit one-kernel Theta when items 2-4 have brought wgpu on Metal within ~5 % of the native subtree kernel. The
cheapest re-check is this folder's `run.sh`.
