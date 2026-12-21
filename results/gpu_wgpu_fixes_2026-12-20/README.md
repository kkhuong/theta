# The three wgpu fixes: IEEE math on Metal, no bounds checks, chunked copies (M3 Pro, 2026-12-20)

What this measures: the small fixes that results/gpu_wgpu_vs_metal_2026-12-20 found for the portable wgpu kernel
(`gpu_wgpu`), each merged as its own branch. The big ports (exact bunching, flops, compact rows, both/batch) are on
hold until the CubeCL evaluation.

1. **theta-wgpu-fastmath.** wgpu-hal 31.0.1 is copied into `third_party/wgpu-hal`, with one block changed:
   `compile_msl_library` compiles Metal libraries with IEEE math (`MTLMathMode::Safe`). Cargo uses the copy through
   `[patch.crates-io]`. The change touches the Metal backend only. `THETA_WGPU_MATH=fast` gives the stock behaviour
   back. NOTICE and third_party/README.md list the copy. An upstream issue or PR is still to be filed.
2. **theta-wgpu-unchecked.** The shader is created with `create_shader_module_trusted` and no runtime checks, for
   any plan that passes `gpu_wgpu::shader_bounds`.
   - `shader_bounds` checks every table entry the WGSL computes an index from.
   - The unsafe-gate entry is gpu_wgpu.rs `Shared::pipeline`.
   - `THETA_WGPU_CHECKED=1` or the `checked-kernels` feature selects the checked shader.
   - New tests: `wgpu_unchecked_matches_checked` (the same bits) and `wgpu_shader_bounds_catch_bad_plans`.
3. **theta-wgpu-copies.**
   - Uploads go straight from the game's rows into wgpu's staging memory, in chunks of at most 32 MB, with no
     gathered `Vec`s and no byte copies.
   - Readbacks use two kept 16 MB staging buffers: the GPU copies the next chunk while the CPU scatters the current
     one, in parallel, into the rows.
   - `sync_strategy_sums` reads only the sums (in low_memory, only the regrets), as the breadth-first Metal kernel
     does.
   - New test: `wgpu_chunked_copies_keep_every_bit`.

**Ante structure:** none. Every spot is postflop, no ante, and the dead money is in the pot (1000 chips; river_polar 100).

## Settings

- **Machine.** Apple M3 Pro (11 CPU cores, 14-core GPU), macOS 26.5.1. wgpu 31.0.1 on its Metal backend.
- **Binaries.** `cargo build --release -p theta-postflop --features gpu,gpu-wgpu --example wgpu_vs_metal`:
  - BASE: main at 05fdc83, before the fixes;
  - NEW: theta-wgpu-copies at a1e58cf, with all three fixes.
- **Protocol.** `run.sh` under `scripts/bench.sh lock --quiet` (BENCH_ANYTIME=1), timings from 07:46 to 07:51.
  - The lock waited for a quiet machine (load under 3, no builds) before timing.
  - 3 repeats per case, each run a fresh process, the order rotated every repeat.
  - Then one single-build pass per case and variant gives the peak RSS and footprint (`/usr/bin/time -l`).
  - Spots and settings are the verdict's (see its README).
- **Variants.** Each isolates one fix through NEW's switches:
  - `base`: main.
  - `copies`: NEW with `THETA_WGPU_MATH=fast THETA_WGPU_CHECKED=1`, so only the copy changes are on.
  - `safe`: NEW with `THETA_WGPU_CHECKED=1`, so copies plus IEEE math.
  - `new`: NEW as shipped, with all three.
  - `cpu`, `metal_sub`, `metal_bf`: from BASE, for reference.
- **Files.** `raw/runs.tsv` holds every run. `summary.md` holds every table, made by
  `snake summarize.py raw/runs.tsv`.

## Results

| fix | measure | before | after |
|---|---|---|---|
| 1 IEEE math | low_memory turn Ks7d2c5h, 200 it, exploitability vs CPU 0.14520 (gpu_wgpu test) | 0.49336 | **0.14315** |
| 1 IEEE math | speed cost (`safe` / `copies`) | - | **+0.7 to +2.5 %** on turns and flops, +5 to +11 % on rivers |
| 2 unchecked | speed (`new` / `safe`) | 1 | **0.70-0.86** (14-30 % faster; river_wide 30 %, turns 16-17 %, flops 18-20 %) |
| 2 unchecked | bits | - | identical to the checked shader (every case's gain and EV the same; `wgpu_unchecked_matches_checked`) |
| 3 copies | small flop f32, sums sync | 136.9 ms | **11.6 ms** |
| 3 copies | small flop low_memory, sync | 67.9 ms | **11.6 ms** |
| 3 copies | turn f32 / li, sync | 4.15 / 2.08 ms | **0.59 / 0.63 ms** |
| 3 copies | small flop f32, peak footprint (RSS) | 2603 MB (2020) | **1344 MB (763)** |
| 3 copies | small flop low_memory, peak footprint (RSS) | 1830 MB (1274) | **847 MB (515)** |
| 3 copies | turn f32, peak footprint | 223 MB | **187 MB** |
| all three | ms per iteration (`new` / `base`) | 1 | **0.68-0.91** |

- **Accuracy.** `base` and `copies` give the same gains and EVs, and so do `safe` and `new`: the copy changes and
  the unchecked shader keep every bit. IEEE math moves the f32 sums within noise (turn 0.1137 to 0.1104, CPU
  0.1056). The last-iterate runs wander as on the native kernels: the turn's li lands at 0.196 against the native
  0.188 / 0.201, and the flop's at 7.27 against 6.84 / 7.34, with the CPU at 0.173 and 7.36.
- **Fast math on rivers.** Its cost on the rivers (+5-11 %) sits on runs of 0.05-0.3 ms per iteration. The verdict
  measured 1-4 % there, so part of this is noise.
- **Sync.** The remaining 11.6 ms on the flop are about 145 MB copied twice (GPU to staging, then staging to the
  rows). Native Metal needs 0.5 ms (shared buffers) or 4.2 ms (breadth-first).
- **Memory.** The flop's footprint is still 3x the native subtree kernel's (450 MB). What remains is structural:
  the GPU's own copy of the rows (wgpu cannot wrap host memory), plus about 100 MB of wgpu/naga overhead.

### Against native Metal after the fixes (`new` / best native)

river_polar 0.92, river 1.21, river li 1.52, river_big 2.25, river_wide 1.43, turn 3.16-3.42, flop 2.93-3.04.

The breadth-first Metal kernel measured much faster on this main than in the verdict's run at 356dbde: turn 2.03 ms
against 3.78, flop 50 ms against 97. Other merges since 356dbde must have sped it up. So the wgpu-to-native ratios
grew even though wgpu itself got 9-32 % faster. The one-kernel question stays where the verdict left it. The
remaining gap is subgroup sweeps and node records in workgroup memory, both of which wait for the CubeCL evaluation.

## Not done here

- Filing the wgpu issue for a math-mode option (noted in third_party/README.md).
- Mapping the primary buffers on unified-memory adapters (`Features::MAPPABLE_PRIMARY_BUFFERS`), which would drop
  the staging copy and its 11.6 ms sync on Apple GPUs. It is a bigger change.
