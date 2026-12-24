# FGS on the GPU (class `preflop.fgs`, 2026-12-24)

FGS's threshold solver runs on the GPU as an option (`device: gpu`); `auto` follows the tuning file and is the CPU without one.
Code: theta-preflop `fgs::gpu`, one CubeCL source (CUDA, Vulkan, DX12) and `fgs.metal`. How it works:
docs/reference/solver.md, "FGS on the GPU". Branch `theta-fgs-gpu`, built on `theta-preflop-mc-gpu-fixes` (e2c9e5b5: the shared
CubeCL device); it merges after that branch.

**Every hand here**: ICM payouts, blinds 1000/2000, a BB ante of 1bb posted first, from the stack, no other ante, push/fold tree.
ft9: 9 players, 9.5-25bb, prizes 50/32/22/16/12.5/10/8/6.5/5. ft6: 6 players, 12.5-25bb, the first six prizes. ft6ko: ft6 with
knockouts of 4. ft8nl: 8 players, the next blind level (1250/2500, ante 2500) from depth 2. `examples/fgs_bench.rs` has them.

## Verdict

@@VERDICT@@

## Whole trees

@@WHOLE@@

## 1. Where the CPU's time goes

`raw/cpu_profile.txt` (patch: `raw/cpu_profile.patch`), 4 cores of an Intel Xeon at 2.1 GHz, seconds of CPU time.

| tree | future hands per depth | thresholds | ICM | the rest of the end states | total |
|---|---|---|---|---|---|
| ft6 depth 1 | 115 | 0.34 (90 %) | 0.01 | 0.03 | 0.37 |
| ft9 depth 1 | 417 | 3.80 (83 %) | 0.31 (7 %) | 0.45 | 4.56 |
| ft6 depth 2 | 115, 2,802 | 5.21 (86 %) | 0.17 (3 %) | 0.70 | 6.09 |
| ft9 depth 2 | 417, 24,868 | 139.4 (77 %) | 15.8 (9 %) | 26.8 | 182.3 |
| ft6 depth 3 | 115, 2,802, 53,417 | 95.0 (84 %) | 3.3 (3 %) | 15.0 | 113.7 |

9 players to depth 3 was not run (hours on this machine). ICM is a small part, so E20b's question (is a double-float ICM state faster
than 2.5 us?) no longer decides whether FGS belongs on a GPU; the threshold searches do. Moving only them bounds the gain of a
whole solve at about 4x (ft9 depth 2) to 6x (ft6 depth 3) with the CPU's part unchanged.

## 2. Microbenchmarks

`raw/run1` (RTX 4090, EPYC 75F3), `raw/run3`, `raw/run4` (RTX 4090, EPYC 7K62). One CPU core each.

**ICM** (`theta_payout::equity::icm`'s recursion, 300,000 states of 9 players): 1.75 us per state on a core; CUDA f64 0.060 us in the
kernel, 0.32 us with the transfers and the first launch's compile; double-float 0.069 / 0.17 us. Largest gap 1.7e-12 (prizes of
206). E20b's bar (2.5 us) is passed, but FGS keeps ICM on the CPU: see "Left".

**Threshold step** (50 rounds, distinct hands with stacks of 6-25bb; `cores` = how many of that machine's cores the card equals):

@@MICRO@@

The batch decides: a round costs the card about the same for 128 hands as for 1,000. A real solve sends a batch only from 64 hands
per CPU thread on (`MIN_HANDS_PER_THREAD`), which is where the card overtook the CPU here.

## 3. Precision

| device, format | end equities against the CPU's | whole trees |
|---|---|---|
| CUDA, f64 | **the same bits, every one** | ft6 depths 1-3, ft9 depths 1-2, ft6ko, ft8nl |
| CUDA, double-float | within 4.6e-13 | the same, but ft6ko, ft8nl |
| Vulkan (NVIDIA), f64 | within 1.4e-14 (Vulkan may round a division differently) | all |
| Vulkan (NVIDIA), double-float | within 4.4e-13 | all |
| Mesa lavapipe, f64 | the same bits | small trees (tests) |
| `fgs.metal` compiled as C++ | within 6.2e-13 | small trees (tests) |

Principle 8 asks for FGS results within 4 decimals and the same thresholds: a gap this small means that no threshold differed by the
end of a hand's rounds (one that does shows as 1e-4 or more). Whole Nash solves read only these end equities; `tests/fgs_gpu.rs` checks
that a solve on the device gives the CPU's strategies and EVs to the bit where the device has IEEE f64.

Three things had to be right:
- **The f32 averages.** The thresholds are averaged in f32 and rounded. NVIDIA's Vulkan driver fused one of the products into the sum;
  an average at a half then rounded the other way, and a few end equities were off by up to 4.3e-3, by the same amount in f64 and
  double-float (run 1). Each product and the sum now go through `fixed` (below) in every format; run 3 has no such gap.
- **Double-float on WGSL devices.** `fixed` passes a number through an exclusive-or with a zero that is only known at run time. WGSL has no
  way to forbid algebraic simplification, and drivers turn `(a + b) - a` into `b`; `fma` need not be fused either, so
  products use Dekker's splitting. This makes double-float work on lavapipe and on NVIDIA's Vulkan driver, where theta's postflop
  double-float is refused today ("wgpu loses the low part", gpu_df_cube.rs): the same trick may lift that refusal.
- **No contraction on CUDA**: products are `fma(a, b, 0)`, as in the postflop kernels.

## 4. What was tried

- One launch per round, every search every round (run 1). A CPU count (`raw/study_skips.rs`) of the searches whose thresholds and
  window had not changed since the round before: 20-26 % of the work at 50 rounds, 60-69 % at 200. Skipping them only pays when
  neighbouring threads all have work, hence the compacted lists. Threshold step, 9 players: 128 hands 1.66 to 1.09 ms per hand;
  2,048 hands unchanged at 0.22 (different CPUs behind the same card, and half of that is the transfer).
- Batches of 128 MB to 1 GB of end equities: no difference in the whole solve (ft9 depth 2, 6.2 to 6.3 s; 256 MB kept).
- Double-float instead of f64 on CUDA: a little faster in the kernel, no faster in the whole solve; f64 kept for the CPU's bits.
@@UPLOAD@@

## 5. Coverage

Checked against the CPU on whole trees (`trees_match_the_cpu`, 2 to 6 players here, up to 9 on the pods): depths 1 to 3; 3-way pots followed one hand or further; blinds that are all-in;
a dead small blind; busted players; knockout and progressive bounties; a next blind level; regular and BB antes; the moving button; a splash
pot. All of them change only the end equities, which the CPU works out. Node locks belong to the solved hand and do not reach the
simulated ones on any device. Refused with the reason in the answer: HRC's mode (it stays on the CPU), `THETA_FGS=classic`, a
build without a kernel, no device, `both`. Failures (an error before or after a batch, results never written, too few results): the CPU
values what is left and `run.fgs.gpu_failure` says so; `gpu_only` makes it an error (`a_failing_device_leaves_the_rest_to_the_cpu`).

## 6. Owed on a Mac

Metal has not run. Checked without a Mac: the shader compiled as C++ against the CPU, the host code type-checked for macOS. gpu.yml's
`preflop-mc-metal` job now runs the FGS tests too, on GitHub's macOS runner (not run yet: it needs a public CI run). On the M3 Pro:

    THETA_GPU_TEST=1 cargo test --release -p theta-preflop --features gpu --lib -- fgs::gpu --nocapture --test-threads 1
    cargo build --release -p theta-preflop --features gpu --example fgs_bench
    for s in "ft9 2" "ft6 3" "ft6 2"; do
      target/release/examples/fgs_bench $s 3
      THETA_FGS_DEVICE=gpu FGS_BENCH_MIN_HANDS=704 target/release/examples/fgs_bench $s 3
    done
    cargo build --release -p theta-cli --features gpu && target/release/theta tune --thorough --no-save

`fgs_bench` stops with an error if the device failed, and its checksums must agree to 11 digits. Expect the Mac's GPU to be close to its CPU or slower:
double-float costs 10 to 20 operations each, and the memory is the CPU's own. `auto` then stays on the CPU by itself.

## 7. Left

- The CPU's end states are now what a deep solve waits for: about half of their time outside ICM is memory allocation
  (callgrind, ft6 depth 1). Less of it would speed up the CPU path too.
- ICM of the end states on the device: 9 % of ft9 depth 2's CPU time, 37 % of the part that stays on the CPU.
- `min_hands` is a rule from one kind of card, not a measurement of the machine; `theta tune` measures the class with the rule in place.
- Postflop payoffs, spots and hand reviews that use FGS simulate on the CPU (they have no preflop device argument).

## Cost and raw data

@@COST@@
