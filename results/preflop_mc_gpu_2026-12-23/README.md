# Preflop Monte Carlo on the GPU (class `preflop.mc`), 2026-12-23

Owner, 2026-12-23: "We want GPU everywhere. Start with preflop Monte Carlo now. Make sure it works on Metal and
CubeCL." Branch `theta-preflop-mc-gpu`, from `theta-preflop-autogpu`. Scheduled cloud run (no Mac, 4-core Linux box,
Mesa lavapipe; a Runpod pod for the real NVIDIA numbers). This file is written design first and then filled in;
the sections "Results" and below say what was measured where. Status lines at the end say what is done and what is not.

## 1. Design (written before the code)

### 1.1 What the CPU engine does (theta-preflop `mc.rs`)

One *deal* (`McSolver::iterate`): hole cards for every seat and a five-card board are dealt from one xoshiro256**
stream (rejection sampling on used cards); the tree is walked once (`walk_all`) down a sampled line, and at every
decision on that line each *other* action is valued by `walk_one` (the acting player tries every action at their own
later decisions, other players follow their strategy; "pruned" sampling follows only one action with probability
`1 / (2 + own decisions so far)`). Every decision visited by `walk_all`, and every own decision of a non-pruned
`walk_one`, ends with `Store::update`: the bucket's (= hand class's) regrets get `t * (ev_a - ev)`, the strategy sums
get `t * strategy`, where `t` is the node's visit count (linear weighting). Those updates are f64 atomic adds into the
shared store, from all threads, in whatever order the threads interleave (`run_parallel`: "the result depends on how the
threads interleave"). Showdowns read `End::equity[outcome * seats + seat]`, a table the tree builder filled with the
payoff model's value (chip EV, ICM, bounties, rake, antes, all folded into the table, so the kernel needs none of it);
`outcome` is who beats whom among the players still in, from 7-card strengths. The default call values a showdown over
8 boards (`runouts`), the dealt one and 7 extra boards from a second generator that keep the cards seen so far.

Observations that make a GPU path possible:

1. **Within one deal, a node is updated at most once** (the subtrees visited by the walk are disjoint), and the regrets
   a deal reads are almost never ones it has just updated. So a deal can be walked against a *frozen* regret snapshot
   and its updates applied afterwards: the only change from the CPU engine is that the deals of one batch do not see
   each other's updates (the CPU's threads already see each other's late and in random order).
2. `reach` in `walk_one` is always 0 (it starts at 0 and is only ever copied), so the preflop store (`BucketSums`) takes
   no node sums; an update is `(node, class, kind, strategy, action values)`.
3. Everything a deal needs besides the snapshot is static per tree: the tree arrays, the end tables, the 1326 combos,
   and the 7-card evaluator's 512 KB table (so dealing, evaluating and walking all run on the device).

### 1.2 The GPU design

**Per batch** (a *batch* is a few thousand to ~65k deals): the host snapshots the regrets of every decision node as f32
(`Snapshot`: `regrets[node_off + class * n + a]`, and per node the exploration probability `1/sqrt(visits+10000)`), the
kernel runs **one thread per deal**: its own counter-based RNG stream, deals, walks the tree with an explicit stack
(no recursion on a GPU), and appends one *log entry* per update (`node, deal, class | kind, w[0..n], value[0..n]`) to a
log with an integer atomic counter; it also writes the deal's per-seat EV. No float atomics anywhere.
**The host then sorts the entries by `(node, deal)`, a total order (a node is updated at most once per deal), and applies
them with the CPU's own `Store::update` (f64, the same code, the same linear-weight visit counts), nodes in parallel
with rayon (a node's entries are applied in deal order by one thread).** So the result for a given seed is
bit-for-bit reproducible whatever the GPU's scheduling, and the f64 sums (regrets, strategy sums, visit counts) are the
CPU engine's, not a double-float imitation: the kernel only produces *samples* (f32 strategies' weights and action
values), which the CPU engine itself only ever treats as noisy estimates. The kernel's arithmetic is chosen so that
the decisions (which action is sampled, which cards are dealt) depend only on integer operations, f32 additions and
comparisons, and one multiplication by a power of two or by a single f32: no fused multiply-add, no division, no sqrt
on those paths. Then the safe Rust twin, Metal and CubeCL give the **same log** (checked bit for bit in the tests).

**Same seed vs the CPU.** The CPU stream (xoshiro, sequential across all deals of a thread, with data-dependent draws)
cannot be reproduced by independent threads; the GPU deal stream is a different (counter-based, `lowbias32`) generator,
one stream per deal. So GPU and CPU runs are two *samples* of the same estimator, not the same sample: the bar is
"within the CPU's own run-to-run spread" (section 3), measured on 3-, 6- and 9-handed spots, chip EV and ICM, BB ante
1 bb and 0.125 bb, "from the stack" and "on top". The fixed-seed bit-for-bit comparison is GPU backends vs the safe
twin (same deal stream by construction), and the twin vs the CPU engine's `Store::update` on identical inputs
(the apply step is shared code).

**Batch size and staleness.** The first batches are small (1024) and grow with the deals already done (`done / 32`, at most
`THETA_MC_GPU_BATCH`, default 16,384), so the regrets a batch reads are never more than ~3 % of the history stale: at the start
(all strategies uniform) many threads would otherwise play a stale uniform strategy. Measured, not assumed: with `done / 8` and
32,768 the 3-handed raise tree's strategies sat 0.26-0.27 from the CPU's against the CPU's own 0.21-0.23 spread; with batches of
1,024 or 4,096 they were inside it (`explore_batch_caps`, kept as an ignored test). No new tuning knob (the goldens list the
knobs): an environment variable.

**Backends move arrays and run the kernel; one host plan.** `mc_gpu::Plan` (static) / `Snapshot` (per batch) /
`Launch` / `BatchOut` are shared; `Backend::run` is the only per-backend function. Three implementations: the
safe Rust twin `reference` (any machine, CI), CubeCL (`gpu-cubecl`, CUDA / Vulkan / DX12 through theta-postflop's
`theta_runtime::cubecl_device::device`, one `#[cube]` kernel), native Metal (`gpu`, macOS, `mc.metal`, never run off a Mac in this
session). Macs use native Metal over CubeCL (`THETA_GPU_KERNEL=cubecl` forces CubeCL there, as for postflop).

**Safety layer.** `Plan::check` validates every index the kernel can read (child ids, offsets, end tables, order
lists, action counts, stack depth, sizes against u32) before any launch; `Snapshot::check` the snapshot's lengths;
launch faults (stack overflow, dealing that cannot find a free card, log overflow) come back as flags and are an
error, never a result: a batch that overflowed the log is rerun with a bigger log (nothing was applied from it).
No new `unsafe` (CubeCL buffers go through the existing `CubeBuf`, which moved to theta-runtime with the device choice; Metal through
theta-runtime's existing submit helpers).

**Refusals and fallbacks** exactly like `preflop.nash`: HRC/Pio compatibility modes (they promise HRC's bits), node
locks / frequency targets, postflop trees (decisions after the flop), subtree (postflop) calculations, equity
realization, an abstraction other than the 169 classes, more than 16 runouts, trees past the kernel's stack, no device,
a build without a kernel: the CPU runs, with a note. The decision goes through `theta_runtime::device` and the tuned
file: `theta tune` measures `preflop.mc` classes CPU vs GPU; no tuning file or an unmeasured class stays on the CPU
(`AUTO_MAY_CHOOSE_GPU` is as for `preflop.nash`; no default changes).

### 1.3 GTOpen's ideas (1.61, 1.63, 1.64)

`theta/vendor/` is not present in this cloud checkout (the clones are Mac-side), so GTOpen could not be read. What the
task text lists as its ideas is taken as the brief, and each has a Theta-way counterpart here, written from scratch:
packed sample tables → the static `Plan` arrays (nodes, kids, ends, equities, combos in flat u32/f32 words, uploaded
once) and the per-batch snapshot; equal ranges built once → the 1326-combo class table, built once; big games in parts
→ batches (the log is bounded and regrown, the batch size adapts); one piece or parts by the game's size → the batch
size by deals done and tree size. No code was copied; no NOTICE entry.


### 1.4 Deviations from the design as first written (found while building)

- **The device plumbing moved to theta-runtime.** The first version of the CubeCL backend used theta-postflop's device choice
  and `CubeBuf`; `scripts/check-arch.sh` forbids an engine depending on another engine, so `device()`, `pick_adapter`,
  `DeviceInfo` and `CubeBuf` (with its one unsafe call) moved to `theta_runtime::cubecl_device` (feature `cubecl`) and
  theta-postflop re-exports them: no behaviour change, the unsafe-gate entry follows the file.
- **GTOpen was not read** (no `vendor/` in the cloud checkout), see 1.3.
- **Batches are `done / 32`, not `done / 8`** (above).
- **Denormal regrets are zero for the kernel.** A GPU may flush an f32 denormal to zero and the twin must not differ: the
  snapshot writes `|r| < f32::MIN_POSITIVE` as 0. Found as a one-in-a-thousand log mismatch on lavapipe.
- **`strength` of a flush needs the CPU evaluator's hash, not the rank mask**: the evaluator compresses a suit's rank bits to
  bit `4r mod 13`; the twin does the same (`strength7_is_the_cpu_evaluator`: 600,000 random seven-card sets, every category).

## 2. What exists

| piece | where | tested against |
|---|---|---|
| host plan, snapshot, checks, canonical order, device decision | `theta-preflop/src/mc_gpu.rs` | damaged plans are refused (`the_plan_of_every_spot_checks_and_a_damaged_one_does_not`) |
| the kernel's solver side: plan from the tree, snapshot, apply, `use_gpu`, `sample_deals`, `choose_device`, fallback | `theta-preflop/src/mc/gpu.rs` | the whole-run tests below |
| safe Rust twin (the kernel's spec) | `mc_gpu/reference.rs` | CPU evaluator (600 k sets), the CPU engine's spread, determinism |
| CubeCL kernel | `mc_gpu/cubecl_backend.rs` | the twin, entry for entry and bit for bit |
| Metal kernel `mc.metal` + host | `mc_gpu/mc.metal`, `mc_gpu/metal.rs` | the twin **as C++ on any machine** (`metal_shim/`); the Metal host was only type-checked (aarch64-apple-darwin) |
| CubeCL device and buffers (moved) | `theta-runtime/src/cubecl_device.rs` | upload round trip, adapter rule |
| `theta tune`'s `preflop.mc` classes | `theta-api/src/tune/preflop_mc.rs` | `spots_are_what_the_notes_say`-style checks of the existing tune tests; measured on a machine with a device |
| the `monte_carlo` engine's `device` argument and `run` block | `theta-api/src/nash/montecarlo.rs`, `nash.rs` | `tests/preflop_gpu.rs::monte_carlo_device` |
| accuracy spots and measures, the bench | `mc_gpu/accuracy.rs`, `examples/mc_gpu_bench.rs` | |
| pod script and bundle | `scripts/gpu-cloud/bench_mc_gpu.sh`, `make_bundle.sh`, `runpod.sh --bundle` | one pod (section 6) |

**Refusals** (`McSolver::gpu_refusal`, `mc_gpu::refusal`; since the review checked before every sampling, and a call with `rng_state`
or a strict `solve_branch` too, section 7): HRC mode, a subtree (postflop) calculation, equity realization, an
abstraction other than the 169 classes, more than 16 runouts or 10 seats, a decision after the flop, node locks or frequency
targets, a store other than the preflop one, more than 16 actions at a decision, a tree deeper than 64 nodes (`Plan::check`), no device,
a build without a kernel. `gpu` falls back to the CPU with the reason in `run.device_note` / `device_warning`; `gpu_only` is an error;
a failure mid-run (a launch that errors or a fault flag) goes on on the CPU from that batch when not strict.

## 3. Results (what was run where)

**Code under test.** The tests and timings on the pod ran the code of commit 0959d5ea (the kernel, the twin and the apply step
as of the first complete version); everything after it is the device plumbing's move to theta-runtime, the deterministic CPU
yardstick of the spread tests, the parallel sort of the log (`canonical`) and docs. The lavapipe numbers below are from the
code before the parallel sort (the sort is not re-measured on any GPU: say so where it matters).

### 3.1 Correctness: the kernels against the safe twin

| where | run | result |
|---|---|---|
| this box (Linux, 4 cores), CubeCL on Mesa lavapipe | `cargo test -p theta-preflop --features gpu-cubecl --lib mc_gpu` (`THETA_GPU_TEST=1`) | 12 passed, 0 failed: the log equals the twin's entry for entry and the EVs bit for bit (every spot, runouts 1 and 8, every sampling mode), a full log is a fault, every launch of whole runs equals the twin's, hands after runs equal the twin's |
| NVIDIA L4, CubeCL **CUDA** | same tests, `THETA_CUBECL_RUNTIME=cuda` | **12 passed, 0 failed** (raw/ in `results/gpu_cloud_2026-12-23_preflop_mc_nvidia_l4/tests_cuda_summary.txt`) |
| NVIDIA L4, CubeCL **wgpu / Vulkan** (driver 595.112.13) | same tests, `THETA_CUBECL_RUNTIME=wgpu` | 11 passed, 1 failed: the 4 kernel-vs-twin tests passed; the failure is the twin's statistical spread test (no GPU in it), which in that commit compared with CPU runs on 2 threads (nondeterministic) and failed once (EV gap 1.18e-3 against a CPU spread of 0.96e-3). It was made deterministic afterwards (CPU runs on one thread) and passes on this box |
| `mc.metal` compiled as C++ against the twin (any machine with a C++ compiler) | `the_metal_source_run_as_cpp_is_the_twin` | passes: the Metal source's logic is the twin's, bit for bit, on 7 spots, runouts 1 and 8, and through a whole run (checked backend) |
| the Metal host (`metal.rs`) | `cargo check --target aarch64-apple-darwin --features gpu` on a stub crate with the real `objc2-metal` | compiles, clippy clean; **never run** |

Both CubeCL backends (CUDA and Vulkan on the L4) therefore give the twin's log, and the twin's results are the same on every
machine: a seed gives the same hand on lavapipe, CUDA and Vulkan.

### 3.2 Accuracy against the CPU engine

Method (`mc_gpu_bench`, `mc_gpu::accuracy`): for each spot, 6 CPU runs (`run_parallel`, other seeds and threads) and one device run
of the same number of deals, all with 8 runouts per showdown (the API default). **EV gap**: the largest difference of a seat's EV
(the running mean of the sampled equity), relative to the largest EV of the hand. **Strategy gap**: over the busiest decisions
(updated at least 1/20 as often as the root), the class-weighted total variation distance of the average strategies, the largest
over decisions. "CPU pairs" is the same measure between two CPU runs. **Within** = the device's mean gap to the CPU runs is at
most the largest gap between two CPU runs (the owner's bar: within the CPU's own seed spread). Stacks 10-15 bb (12 bb on the raise trees), blinds 0.5 / 1 bb; "on top" = the ante added to every stack, "from the stacks" = taken out of it;
push/fold trees except the `raise` ones (the general tree; the 6-handed raise trees allow 3 players per pot).

NVIDIA L4, CubeCL CUDA (6 CPU runs per spot, 15 CPU threads):

| spot | ante | deals | EV gap device-CPU (mean of runs) | EV gap CPU pairs (mean / max) | strategy gap device-CPU | strategy gap CPU pairs (mean / max) | within |
|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 200000 | 9.74e-4 | 8.70e-4 / 1.54e-3 | 0.101 | 0.099 / 0.115 | yes |
| icm3_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 200000 | 3.21e-4 | 1.39e-4 / 3.05e-4 | 0.109 | 0.115 / 0.137 | NO |
| chip3_raise_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 6.38e-4 | 4.83e-4 / 9.26e-4 | 0.228 | 0.230 / 0.256 | yes |
| chip3_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 200000 | 1.07e-3 | 1.11e-3 / 1.97e-3 | 0.102 | 0.103 / 0.122 | yes |
| icm3_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 2.87e-4 | 1.17e-4 / 1.67e-4 | 0.068 | 0.070 / 0.087 | NO |
| chip6_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 300000 | 9.38e-4 | 9.32e-4 / 1.57e-3 | 0.105 | 0.104 / 0.124 | yes |
| icm6_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 300000 | 4.99e-4 | 4.29e-4 / 7.58e-4 | 0.147 | 0.149 / 0.165 | yes |
| chip6_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 300000 | 1.30e-3 | 1.15e-3 / 1.94e-3 | 0.112 | 0.131 / 0.147 | yes |
| chip6_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 600000 | 7.79e-4 | 7.09e-4 / 1.19e-3 | 0.232 | 0.247 / 0.265 | yes |
| icm6_raise_reg0125 | ante 0.125 bb from every seat, from the stacks | 600000 | 5.74e-4 | 4.36e-4 / 8.00e-4 | 0.332 | 0.333 / 0.355 | yes |
| chip9_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 400000 | 1.03e-3 | 1.36e-3 / 2.03e-3 | 0.129 | 0.133 / 0.145 | yes |
| icm9_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 4.57e-4 | 5.38e-4 / 8.69e-4 | 0.144 | 0.153 / 0.181 | yes |
| chip9_push_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 1.45e-3 | 1.57e-3 / 2.44e-3 | 0.131 | 0.138 / 0.154 | yes |
| icm9_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 400000 | 4.26e-4 | 3.98e-4 / 5.57e-4 | 0.165 | 0.154 / 0.168 | yes |

**12 of 14 spots within the CPU's spread on both measures; every strategy gap is within.** The two 3-handed ICM spots are marginally
outside on EVs (3.2e-4 against a largest CPU-pair gap of 3.1e-4; 2.9e-4 against 1.7e-4): the ICM EVs of three seats vary little from
run to run (CPU pair mean 1.4e-4, 1.2e-4), and the device's batches (regrets frozen over a batch) shift the running mean by about
2e-4 of the largest EV. Checked on `icm3_raise_bba1` with the twin and 8 CPU runs: batch cap 16,384 (the default) 3.08e-4 against a CPU max
of 3.23e-4 (inside), batch cap 1,024 1.87e-4 against 6.18e-4 (clearly inside) (`raw/icm3_raise_twin_batch_caps.txt`): the gap is the batch
staleness, a smaller cap closes it and costs speed. Not hidden: by the letter of the bar two spots miss on one measure.

Mesa lavapipe on this box (CubeCL Vulkan, 6 CPU runs, 4 CPU threads; the same code):

| spot | ante | deals | EV gap device-CPU (mean of runs) | EV gap CPU pairs (mean / max) | strategy gap device-CPU | strategy gap CPU pairs (mean / max) | within |
|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 200000 | 1.74e-3 | 1.36e-3 / 2.20e-3 | 0.095 | 0.100 / 0.124 | yes |
| icm3_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 200000 | 2.77e-4 | 1.76e-4 / 3.55e-4 | 0.112 | 0.113 / 0.127 | yes |
| chip3_raise_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 8.18e-4 | 8.01e-4 / 1.56e-3 | 0.228 | 0.220 / 0.255 | yes |
| chip3_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 200000 | 8.17e-4 | 7.18e-4 / 1.25e-3 | 0.097 | 0.096 / 0.107 | yes |
| icm3_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 2.72e-4 | 1.48e-4 / 2.41e-4 | 0.074 | 0.067 / 0.078 | NO |
| chip6_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 300000 | 7.54e-4 | 1.15e-3 / 1.60e-3 | 0.103 | 0.108 / 0.124 | yes |
| icm6_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 300000 | 5.66e-4 | 5.31e-4 / 8.92e-4 | 0.158 | 0.162 / 0.177 | yes |
| chip6_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 300000 | 1.28e-3 | 1.33e-3 / 2.44e-3 | 0.102 | 0.109 / 0.136 | yes |
| chip6_raise_bba1 | ante 1 bb BB ante posted first, from the stacks | 600000 | 6.47e-4 | 8.16e-4 / 1.24e-3 | 0.219 | 0.229 / 0.248 | yes |
| icm6_raise_reg0125 | ante 0.125 bb from every seat, from the stacks | 600000 | 5.89e-4 | 4.51e-4 / 7.49e-4 | 0.251 | 0.205 / 0.320 | yes |
| chip9_push_reg0125 | ante 0.125 bb from every seat, from the stacks | 400000 | 9.49e-4 | 1.13e-3 / 1.74e-3 | 0.137 | 0.138 / 0.162 | yes |
| icm9_push_bba1 | ante 1 bb BB ante posted first, from the stacks | 400000 | 3.46e-4 | 4.16e-4 / 6.73e-4 | 0.144 | 0.144 / 0.164 | yes |
| chip9_push_bba1_top | ante 1 bb BB ante posted first, on top of the stacks | 400000 | 9.96e-4 | 1.09e-3 / 1.52e-3 | 0.132 | 0.124 / 0.145 | yes |
| icm9_push_reg0125_top | ante 0.125 bb from every seat, on top of the stacks | 400000 | 4.08e-4 | 4.96e-4 / 7.89e-4 | 0.155 | 0.144 / 0.162 | yes |

(13 of 14 within; `icm3_raise_bba1` EV 2.72e-4 against 2.41e-4.) With 8 single-thread CPU runs and 3 device runs per spot
(`explore_spread_statistics`, ignored test) the mean device-to-CPU gap is within 15 % of the mean CPU-to-CPU gap on every spot, EV and
strategy: e.g. `chip3_push_bba1` EV 1.34e-3 vs 1.16e-3, strategy 0.093 vs 0.102; `icm6_push_reg0125` 6.5e-4 vs 6.9e-4, 0.159 vs 0.157;
`chip9_push_reg0125` 1.39e-3 vs 1.17e-3, 0.138 vs 0.140.

**Same seed vs the CPU**: not bit-comparable by construction (different random stream and batching, section 1.2); the same-seed
equality that holds is device vs twin (above) and the apply step's use of the CPU's own `Store::update`.

### 3.3 Speed

2,000,000 deals per run, first device run (kernel compile) not timed, 8 runouts, medians not taken (one run per cell: indicative,
the machines are shared). "seconds" are in the device run: building the snapshot / on the device (launch, wait, read back) / sorting and
applying the log on the CPU (all 15 threads).

**NVIDIA L4 (a 128-core AMD EPYC 7702 host, 15 CPU threads available to the pod), CubeCL CUDA:**

| spot | nodes | decisions | CPU 1 thread | CPU 15 threads | device | device vs 1 thread | device vs 15 threads | batches (entries) | seconds: snapshot / device / apply |
|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 0.906 Mdeals/s | 4.527 Mdeals/s | 2.248 Mdeals/s | 2.48x | 0.50x | 213 (5702553) | 0.02 / 0.23 / 0.64 |
| icm3_push_reg0125 | 13 | 6 | 0.955 Mdeals/s | 4.455 Mdeals/s | 2.585 Mdeals/s | 2.71x | 0.58x | 213 (5742496) | 0.02 / 0.22 / 0.54 |
| chip3_raise_bba1_top | 61 | 24 | 0.628 Mdeals/s | 3.485 Mdeals/s | 1.309 Mdeals/s | 2.09x | 0.38x | 213 (7041886) | 0.02 / 0.40 / 1.10 |
| chip3_push_reg0125_top | 13 | 6 | 0.992 Mdeals/s | 4.549 Mdeals/s | 2.248 Mdeals/s | 2.27x | 0.49x | 213 (5523884) | 0.02 / 0.22 / 0.65 |
| icm3_raise_bba1 | 49 | 20 | 0.698 Mdeals/s | 3.904 Mdeals/s | 1.688 Mdeals/s | 2.42x | 0.43x | 213 (6330188) | 0.02 / 0.31 / 0.85 |
| chip6_push_bba1 | 125 | 62 | 0.375 Mdeals/s | 2.096 Mdeals/s | 1.452 Mdeals/s | 3.88x | 0.69x | 213 (11881555) | 0.03 / 0.51 / 0.84 |
| icm6_push_reg0125 | 125 | 62 | 0.417 Mdeals/s | 2.241 Mdeals/s | 1.548 Mdeals/s | 3.71x | 0.69x | 213 (11889661) | 0.02 / 0.48 / 0.79 |
| chip6_push_reg0125_top | 125 | 62 | 0.390 Mdeals/s | 2.193 Mdeals/s | 1.504 Mdeals/s | 3.86x | 0.69x | 213 (11840000) | 0.02 / 0.51 / 0.80 |
| chip6_raise_bba1 | 483 | 214 | 0.268 Mdeals/s | 1.745 Mdeals/s | 0.700 Mdeals/s | 2.61x | 0.40x | 213 (13431983) | 0.04 / 0.91 / 1.91 |
| icm6_raise_reg0125 | 471 | 211 | 0.278 Mdeals/s | 1.783 Mdeals/s | 0.716 Mdeals/s | 2.58x | 0.40x | 213 (12859277) | 0.04 / 0.85 / 1.90 |
| chip9_push_reg0125 | 1021 | 510 | 0.206 Mdeals/s | 1.318 Mdeals/s | 0.690 Mdeals/s | 3.35x | 0.52x | 213 (17932417) | 0.05 / 0.94 / 1.90 |
| icm9_push_bba1 | 1021 | 510 | 0.232 Mdeals/s | 1.368 Mdeals/s | 0.859 Mdeals/s | 3.70x | 0.63x | 213 (17944916) | 0.05 / 0.85 / 1.43 |
| chip9_push_bba1_top | 1021 | 510 | 0.211 Mdeals/s | 1.300 Mdeals/s | 0.694 Mdeals/s | 3.28x | 0.53x | 213 (17915162) | 0.05 / 0.93 / 1.90 |
| icm9_push_reg0125_top | 1021 | 510 | 0.230 Mdeals/s | 1.343 Mdeals/s | 0.863 Mdeals/s | 3.75x | 0.64x | 213 (17949774) | 0.05 / 0.87 / 1.39 |

**The same L4 through CubeCL's wgpu runtime (Vulkan):**

| spot | nodes | decisions | CPU 1 thread | CPU 15 threads | device | device vs 1 thread | device vs 15 threads | batches (entries) | seconds: snapshot / device / apply |
|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 0.906 Mdeals/s | 4.518 Mdeals/s | 1.494 Mdeals/s | 1.65x | 0.33x | 213 (5702553) | 0.02 / 0.62 / 0.70 |
| icm3_push_reg0125 | 13 | 6 | 0.945 Mdeals/s | 4.492 Mdeals/s | 1.318 Mdeals/s | 1.40x | 0.29x | 213 (5742496) | 0.02 / 0.80 / 0.70 |
| chip3_raise_bba1_top | 61 | 24 | 0.624 Mdeals/s | 3.519 Mdeals/s | 1.010 Mdeals/s | 1.62x | 0.29x | 213 (7041886) | 0.02 / 1.01 / 0.94 |
| chip3_push_reg0125_top | 13 | 6 | 0.990 Mdeals/s | 4.578 Mdeals/s | 1.427 Mdeals/s | 1.44x | 0.31x | 213 (5523884) | 0.02 / 0.72 / 0.66 |
| icm3_raise_bba1 | 49 | 20 | 0.698 Mdeals/s | 3.747 Mdeals/s | 1.170 Mdeals/s | 1.68x | 0.31x | 213 (6330188) | 0.03 / 0.87 / 0.81 |
| chip6_push_bba1 | 125 | 62 | 0.373 Mdeals/s | 2.148 Mdeals/s | 0.695 Mdeals/s | 1.86x | 0.32x | 213 (11881555) | 0.03 / 1.49 / 1.36 |
| icm6_push_reg0125 | 125 | 62 | 0.418 Mdeals/s | 2.229 Mdeals/s | 0.731 Mdeals/s | 1.75x | 0.33x | 213 (11889661) | 0.03 / 1.35 / 1.36 |
| chip6_push_reg0125_top | 125 | 62 | 0.388 Mdeals/s | 2.177 Mdeals/s | 0.712 Mdeals/s | 1.84x | 0.33x | 213 (11840000) | 0.03 / 1.45 / 1.33 |
| chip6_raise_bba1 | 483 | 214 | 0.268 Mdeals/s | 1.715 Mdeals/s | 0.469 Mdeals/s | 1.75x | 0.27x | 213 (13431983) | 0.05 / 2.23 / 1.99 |
| icm6_raise_reg0125 | 471 | 211 | 0.279 Mdeals/s | 1.766 Mdeals/s | 0.464 Mdeals/s | 1.66x | 0.26x | 213 (12859277) | 0.05 / 2.08 / 2.18 |
| chip9_push_reg0125 | 1021 | 510 | 0.204 Mdeals/s | 1.273 Mdeals/s | 0.383 Mdeals/s | 1.87x | 0.30x | 213 (17932417) | 0.07 / 2.64 / 2.52 |
| icm9_push_bba1 | 1021 | 510 | 0.232 Mdeals/s | 1.344 Mdeals/s | 0.440 Mdeals/s | 1.90x | 0.33x | 213 (17944916) | 0.07 / 2.21 / 2.27 |
| chip9_push_bba1_top | 1021 | 510 | 0.212 Mdeals/s | 1.284 Mdeals/s | 0.393 Mdeals/s | 1.86x | 0.31x | 213 (17915162) | 0.07 / 2.57 / 2.46 |
| icm9_push_reg0125_top | 1021 | 510 | 0.232 Mdeals/s | 1.357 Mdeals/s | 0.435 Mdeals/s | 1.88x | 0.32x | 213 (17949774) | 0.07 / 2.22 / 2.32 |

**Mesa lavapipe (a software GPU on this 4-core box, 400,000 deals; the CPU columns ran beside other work):**

| spot | nodes | decisions | CPU 1 thread | CPU 4 threads | device | device vs 1 thread | device vs 4 threads | batches (entries) | seconds: snapshot / device / apply |
|---|---|---|---|---|---|---|---|---|---|
| chip3_push_bba1 | 13 | 6 | 1.130 Mdeals/s | 1.863 Mdeals/s | 0.228 Mdeals/s | 0.20x | 0.12x | 114 (1139826) | 0.01 / 1.64 / 0.10 |
| icm3_push_reg0125 | 13 | 6 | 1.244 Mdeals/s | 1.782 Mdeals/s | 0.234 Mdeals/s | 0.19x | 0.13x | 114 (1145737) | 0.01 / 1.60 / 0.10 |
| chip3_raise_bba1_top | 61 | 24 | 0.799 Mdeals/s | 1.273 Mdeals/s | 0.156 Mdeals/s | 0.20x | 0.12x | 114 (1413341) | 0.02 / 2.40 / 0.14 |
| chip6_push_bba1 | 125 | 62 | 0.377 Mdeals/s | 0.677 Mdeals/s | 0.096 Mdeals/s | 0.25x | 0.14x | 114 (2377516) | 0.02 / 3.92 / 0.23 |
| icm6_push_reg0125 | 125 | 62 | 0.538 Mdeals/s | 0.725 Mdeals/s | 0.120 Mdeals/s | 0.22x | 0.17x | 114 (2374895) | 0.02 / 3.10 / 0.20 |
| chip9_push_reg0125 | 1021 | 510 | 0.151 Mdeals/s | 0.361 Mdeals/s | 0.063 Mdeals/s | 0.42x | 0.18x | 114 (3588037) | 0.07 / 5.91 / 0.34 |
| icm9_push_bba1 | 1021 | 510 | 0.225 Mdeals/s | 0.472 Mdeals/s | 0.071 Mdeals/s | 0.31x | 0.15x | 114 (3586049) | 0.11 / 5.15 / 0.39 |

Reading: on the L4 the GPU path (CUDA) is **2.1-3.9x faster than one CPU thread** and **0.38-0.69x of 15 CPU threads**, the Vulkan path 1.4-1.9x
and 0.26-0.33x; it does not beat the whole CPU on this pod. Where the time goes (CUDA): the kernel is 0.2-0.9 s of 2 M deals (2.1-9.1 Mdeals/s: about 1.3-2.0x
the 15-thread CPU by itself) but sorting and applying the log on the CPU takes 0.5-1.9 s, more than the kernel. The apply step is
sequential per decision (a node's updates depend on its visit counter and random draws), so 3-handed trees with 6 decisions use 6 of
15 threads; the sort was one thread (parallelised afterwards, not re-measured here). CubeCL's CUDA runtime is 2.4-2.9x faster
than its Vulkan path on the same card (kernel time). On lavapipe (the CPU pretending to be a GPU) the device is 0.2-0.4x of one CPU thread,
as software must be. **Under the owner's rule (the GPU is chosen only where measured faster) `theta tune` keeps `preflop.mc` on the CPU on
a machine like this pod**; a machine with few CPU threads beside a GPU, or the Mac, may differ and is for `theta tune` to measure. What
would change the picture, in order of effort: the parallel sort (done), applying the log on the device (the kernel is already 1.3-2.0x
the 15-thread CPU), overlapping the apply of one batch with the kernel of the next (one more batch of staleness).

## 4. Metal and CI

- **Metal kernel**: written (`mc.metal`, the third spelling of the twin) and its host (`metal.rs`, shared plan, same suite as CubeCL).
  What was checked here: the source's logic as C++ against the twin (bit for bit); the Rust host compiles for `aarch64-apple-darwin`
  against the real `objc2-metal` and passes clippy with the repo's unsafe lints; the unsafe gate has its entry (10 sites, `scripts/check_unsafe.py` clean).
  What could not be: Apple's compiler accepting the MSL (`newLibraryWithSource`), a launch, timings. **Metal is not claimed to work.**
- **Does GitHub's macOS arm64 runner expose a Metal device?** Read: `ci.yml` runs the suite on `macos-15` (arm64) without the `gpu` feature,
  `setup.yml` has a `macos-dry-run` job named a dry run, `gpu.yml` has only an Intel-mac tune job described as "a virtual machine:
  Apple's paravirtual Metal device or none". Nothing in the repo records a Metal run on a hosted runner, so it is **not known**.
  The public CI lives on the mirror (github.com/kkhuong/theta; `scripts/ci-branch.sh` pushes `ci/*` / `gpu/*` branches there), which
  this session's GitHub access (scoped to the monorepo, which has no workflows) cannot reach, so no `ci/preflop-mc-gpu` branch was pushed
  and there is **no CI run id**. What was done instead: `gpu.yml` has two new jobs, `preflop-mc` (CubeCL on lavapipe, runs the kernel
  tests on Linux) and `preflop-mc-metal` (macos-15: prints the runner's display info, runs `cargo test --features gpu ... mc_gpu`;
  since the review a runner without a device fails the job instead of skipping, section 7). The first
  `scripts/ci-branch.sh <ref> --prefix gpu` after the merge answers the question.
- **For the owner's Mac (M3 Pro)**, from the checkout of branch `theta-preflop-mc-gpu`:

```
# correctness: the Metal kernel against the twin and the CPU (about 5 minutes; THETA_GPU_TEST=1 makes a missing device a failure)
THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-preflop --features gpu --lib mc_gpu -- --nocapture --test-threads 1

# accuracy and speed on the 14 spots (the same tables as above), saved next to this file
cargo run --release -p theta-preflop --features gpu --example mc_gpu_bench -- --spots all --seeds 6 --time-deals 2000000 \
  | tee results/preflop_mc_gpu_2026-12-23/raw/mac_m3pro_metal_bench.md

# the same kernel through CubeCL's Metal runtime (the proxy for the Linux path):
THETA_GPU_KERNEL=cubecl cargo run --release -p theta-preflop --features gpu,gpu-cubecl-metal --example mc_gpu_bench -- --spots small

# the tuned picks: theta tune measures the preflop.mc classes (6-max chip EV, 6-handed ICM; --thorough adds 3-handed raise, 9-handed ICM)
cargo build --release -p theta-cli --features gpu && THETA_TUNING_FILE=/tmp/tuning.json target/release/theta --json tune --thorough | jq '.knobs.device.classes | with_entries(select(.key | startswith("preflop.mc")))'
```

## 5. Pods and cost

| pod | machine | what | cost |
|---|---|---|---|
| wqn3wde3u5x381 | RTX 4090, community, $0.34/h | the container never started (empty log, exec 502 for 17 min); terminated | $0.119 (21 min) |
| buh487ftr3y1pn | L4, secure, $0.69/h | healthy; the bundle push failed (jq argument too long); terminated by the launcher | $0.023 |
| bblqmv651ye596 | L4 | healthy; the bundle push failed (exec timeout limit is 25 s); terminated | $0.023 |
| iphb2cflvvy4y0 | L4, secure | **the run**: build 6 min, tests 2 x ~3 min, bench 2 x ~8 min; results fetched; terminated | $0.345 (30 min) |

Planned worst case before launch: $0.51-1.04 per pod; **total about $0.51**, against the $5 limit. `runpod.sh status` showed no
`theta-bench` pod of this session afterwards (others' pods were running during the session: not touched). The account's balance
was $163.9 (prepaid) and the budget guard's `spent $16.18 of $30` at the start (`results/gpu_cloud/ledger.tsv` has the rows).
The shared tooling changed: `runpod.sh` has `--bundle FILE` (a tarball sent through the exec API, for a tree the public mirror lacks
and a cloud session cannot read) and `bundle POD`, `logs` works on Linux (the key as curl's config on stdin), `make_bundle.sh` builds the
slice (theta-runtime, -cards, -payout, -postflop, -preflop, 2.1 MB); `bench_mc_gpu.sh` is the in-pod job. A first attempt with the code of the
mirror was impossible: the sandbox's GitHub policy refuses the mirror (`--code` got a 403).

## 6. Done, tested where, and left

**Done**: the safe twin; the host plan with checks; the CubeCL kernel; the Metal kernel and host; the apply step on the CPU engine's own store;
`McSolver::use_gpu` / `sample_deals` / `choose_device` with refusals, the CPU fallback and `gpu_only`; the `monte_carlo` engine's `device`
argument and `run` block; `theta tune` measures `preflop.mc` classes (the class has `+tree=pushfold|raise`); `device: auto` follows
the tuning file (no file, or an unmeasured class: the CPU; nothing changed by default; no golden touched); docs (USAGE, ROADMAP,
`operations.md` regenerated); the unsafe gate (Metal host: 11 sites since the review; `CubeBuf` moved with its entry); `scripts/pre-ci.sh` arch group clean.

**Tested where**: twin + CPU engine: here (Linux x86_64). CubeCL: lavapipe here; NVIDIA L4 on CUDA (all pass) and Vulkan (kernel tests pass).
Metal: the source as C++ here; the host only compiled; the first run is the owner's Mac or the CI's macOS job.

**Left**: (1) run the Mac command and `theta tune` there; (2) speed: apply the log on the device or overlap it with the next launch (section 3.3);
(3) node locks, frequency targets, postflop trees and subtree calculations, realization, HRC mode stay on the CPU; branches
(`solve_branch`) still sample on the CPU (`add_branch` and live sessions: section 7); (4) the 3-handed ICM EVs sit at the edge of the CPU's spread
at the default batch size (3.2); (5) (done since, section 7) merging `origin/main` was attempted and **not done**: main has diverged from the base branch
`theta-preflop-autogpu` in `nash.rs`, `nash_gpu.rs`, `nash_gpu/tests.rs` and `bunching.rs` (conflicts in files this work does not touch:
main carries the earlier preflop-GPU line with the bunching refusal, the base the auto-pick line); my files merge without conflict, the
four conflicts are the owner's merge of the two preflop-GPU lines; (6) `origin/theta-live-mc-flake` does not exist (only
`theta-mc-seed-fix`, not read); (7) `scripts/check-docs.sh` needs a release `theta` binary and was not run (`operations.md` was regenerated with the fast-test one and
`pre-ci.sh`'s ops check passes); (8) `cargo fmt` over the whole workspace is not clean in files this work did not write (pre-existing); the new files are rustfmt-clean.

## 7. After the review (2026-12-23, branch `theta-preflop-mc-gpu-fixes`)

An independent review of the branch found the following; each was reproduced by a failing test first, then fixed. The branch also
merges main's line of the preflop GPU work (`theta-zero-reach-cubecl-fix`), so point (5) of section 6 is done. Every spot
in the tests posts a BB ante of 1 bb first, from the stack, unless its name says otherwise.

| finding | now | tests |
|---|---|---|
| Node locks were ignored on the GPU, under `gpu_only` too: the device was chosen before the locks were set, and never checked again | `McSolver::sample_deals` checks `gpu_refusal` before every sampling; deals after a lock run on the CPU and `run` says how many ran where; `gpu_only` is an error | `path_tests::a_lock_after_the_choice_ends_the_gpu_part`; `preflop_mc_gpu`: `nodelocks_are_never_ignored`, `a_step_that_locks_ends_the_gpu_part` |
| A changed tree (`add_branch`, prune) kept the old plan: a panic, or deals on the old tree | the plan is compared with the tree before every sampling and built again when it changed | `a_changed_tree_gets_a_new_plan`, `an_unchanged_tree_keeps_its_plan`; `a_changed_tree_stays_on_the_device` |
| A GPU build without a device made `gpu` and a tuned `auto` fail | the error of starting the GPU goes back into `device::decide` as a refusal | `a_missing_device_is_a_refusal_not_a_failure` |
| `target_ci`, watched jobs and live runs dealt on the CPU and reported the GPU | their chunks go through `sample_deals`; a `solve_branch` is the CPU's and says so, or an error under `gpu_only` | `chunks_go_to_the_device_too`, `a_branch_solve_is_the_cpus_and_says_so` |
| A launch that did nothing counted as good | the EVs start as `gpu_fault::UNWRITTEN`; `mc_gpu::check_out` wants every EV written and finite, a root update of every deal and every log entry valid before anything is applied | `a_broken_launch_is_never_a_result` (13 kinds), `a_failure_mid_run_is_said_or_an_error`, `a_dropped_launch_is_no_result` (device), `metal_a_dropped_launch_is_no_result` |
| The CI's macOS job could not fail | `pipefail`; `THETA_GPU_TEST=1`, so a missing device fails; the log must name the kernel's device | the job itself, not run yet |
| Enumerated engine after the merge: bunched two-way ends with three-way updates made `use_gpu` fail | a refusal inside the decision (`nash::Solver::gpu_refusal`; results/preflop_gpu_2026-12-23) | `bunched_ends_with_three_way_updates_are_refused_by_the_decision` |
| Gaps in the kernel tests: check-continues flags and three-way action ties were reached by no spot | a spot for the branches, below | `the_spots_cover_the_check_flags_and_the_tie`, `the_even_blinds_spot_has_no_bias`; the mutants below |
| `rng_state` was ignored on the GPU | refused: it repeats a CPU run | `rng_state_is_the_cpus` |
| Later calls counted the warm-up twice and used too large batches | the deals are counted once | `batches_grow_with_the_deals_counted_once` |
| CubeCL's `prepare` could panic past the guard; the twin dropped a dealing fault on extra boards | inside `no_panic`; the fault is kept | `an_extra_board_that_cannot_be_dealt_raises_the_flag` |

**The spot for the kernel's branches**, `bounty3_raise_even_blinds_bba1` (`accuracy::even_blinds_spot`): 3-handed at 8 bb, ICM 50 / 30 / 20
with a bounty of 20 on every player, small blind = big blind, one limp allowed. The extra walk of one deal in a hundred follows a *fold* beside a
free check; without bounties that fold ends the hand and the walk cannot be seen, so a chip EV version of the spot let two of the
mutants live. Now seven of seven mutants of `mc.metal` (the flag, the action and the rate of the extra walk, the tie of three actions) are caught by the
C++ run of the source (`raw/mc_metal_mutants.txt`). It is in every test that holds a kernel to the twin (`accuracy::kernel_spots`), not in
`accuracy::spots`, so the 14 spots of section 3 and `the_twin_is_within_the_cpu_run_to_run_spread` are what they were. **Said
plainly:** the chip EV version missed that test's bar with its one GPU seed (EV gap 1.04e-3 against a largest CPU-pair gap of 9.4e-4).
Over 24 CPU runs and 16 twin runs per batch cap (256 to 16,384) every seat's mean agreed within 2 standard errors, so it was the seed, not a bias. The
spot has a test of its own on the means of 12 and 12 runs (four standard errors): 56.292 / 54.809 / 48.899 on the CPU, 56.296 / 54.808 /
48.896 on the twin, standard error of the difference 0.006 to 0.008.

`mc_gpu::inject_backend` lets a test put the safe twin in the device's place, so the paths around the kernel are tested in every
build.

**Host-side mutants** (2026-12-24): nine fixes were taken out one at a time (the plan checked before every sampling, a missing device as a
refusal, `check_out`, the deals counted once, the twin's dealing flag, the bunched-ends refusal, the chunks through `sample_deals`, the
refusals of `solve_branch` and `rng_state`); the tests in the table catch all nine. On lavapipe (`THETA_CUBECL_RUNTIME=wgpu`,
`THETA_GPU_TEST=1`) the five device tests and theta-api's `preflop_gpu` pass, and `preflop_gpu` also passes with `THETA_GPU_ADAPTER=nonexistent`.

**Session and file.** `load` has no `device` argument; `THETA_DEVICE` or the tuning file decides, and a session's run is what the
same `load` does to the working file (`a_gpu_device_falls_back_or_is_refused_by_the_session_and_the_file_alike`).

**For whoever merges second with `theta-cloud-small-fixes-1223`.** That branch adds, in `theta-api/src/nash/live/mc_tests.rs`, the test
`a_gpu_device_is_refused_by_the_session_and_the_file_alike`: it expects `gpu`, `gpu_only` and `both` to be errors ("the monte_carlo
engine runs on the CPU"), which was true before this feature. Drop that test and the sentence "the only device the Monte
Carlo engine has", keep this branch's replacement (named above), and keep that branch's `device: "cpu"` in
`random_runs_equal_the_working_file`: with a device, separate GPU runs need not use the same batches as one run.

**Owed on a Mac** (nothing here ran on Metal): the commands of section 4, now with `metal_a_dropped_launch_is_no_result`, the
bounty spot and `cargo test -p theta-api --features gpu --test preflop_gpu`. NVIDIA and the speed with `check_out`: section 8.

## 8. Second review (2026-12-24, of c0a206048)

By a separate session that did not write the work. It read the diff against main, wrote its own tests and ran the kernels on an NVIDIA L4
(CUDA) and on lavapipe. The eleven fixes of section 7 hold. Found and fixed here (the first with a test that failed before; the second was read in the
code, its test holds the new limits):

| finding | now | tests |
|---|---|---|
| **Deals repeated.** One 32-bit word was the whole state that told deals apart, so there were 2^32 deals in all: 4.2 million deals repeated 1,974 of them, 100 million repeat about 1.2 million (computed), and past 4 billion there is nothing new | the counter of a deal's stream starts anywhere too: 64 bits per deal, in the twin, CubeCL and Metal alike, at no cost. **A seed gives other deals than before** | `no_deal_repeats_in_a_long_run` |
| `THETA_MC_GPU_BATCH` past 2^32 was cut to its low 32 bits; a log past 2^32 words would have wrapped around in the kernel | the batch is at most one launch's groups (4,194,240 deals), the log at most what a 32-bit index reaches; the plan refuses tables past 32-bit offsets | `a_launch_fits_in_32_bits` |

**The kernel's sampling against the CPU's, with a stated power** (`the_kernel_samples_what_the_cpu_samples`). Regrets are frozen, so batches and
run-to-run spread play no part: 393,216 deals of the CPU engine's own walk and as many of the twin on the same regrets, and the
means of every seat's EV and, per decision, hand group and action, of the updates, strategies and regret gains. All of them must agree within 5
standard errors. Nine spots (section 7's, and `chip3_raise_100bb_bba1`: 3-handed, 100 bb, BB ante 1 bb posted first, from the stacks), the raise trees also on a
fresh hand. A bias of a seat's EV of 0.08 % (3-handed ICM) to 0.5 % (9-handed chip EV) of the largest EV would show with 90 % power
(0.7 % on the fresh 12 bb raise tree). The farthest of 23,900 means was 4.0 standard errors away. Nothing smaller is claimed.

**Planted errors**: 15 in `mc.metal` (run as C++), 9 in the twin (`raw/planted_errors_2026-12-24.txt`). One of the 24 changes nothing. Four lived at first and
showed gaps in the tests, now closed: a write past the log (guard words behind it), the fold beside a free check, the 1 % walk and the count of
own decisions (a fresh hand, rare decisions, a decision's total).

**NVIDIA L4, CUDA** (5 CPU threads of an EPYC 9254 by the container's quota; `results/gpu_cloud_2026-12-24_preflop_mc_nvidia_l4`, an earlier run in `.._run1`):
all 23 kernel and path tests pass, and so does theta-api's `monte_carlo_device` (the `nash` operation, `gpu` and `gpu_only`). All 14 spots
are within the CPU's spread on both measures, in both runs (section 3.2 had 12 of 14 with one seed). 100 million deals of
`chip6_push_bba1`, 2 device runs against 3 CPU runs: EV gap 5.9e-5 (CPU pairs 5.6e-5, at most 6.2e-5); strategy gap 0.010 (CPU pairs 0.009, at most
0.010): just past the largest CPU pair, with three pairs to compare with.

Speed with `check_out`, 8 runouts, medians of 3, the device against 5 CPU threads (in brackets against one thread):

| spot | 2,000,000 deals | the same in chunks of 25,000 | 400,000 deals |
|---|---|---|---|
| chip3_push_bba1 | 1.23x (2.44x) | 1.01x | 0.66x |
| icm3_push_reg0125 | 1.24x (2.31x) | 1.10x | 0.70x |
| chip3_raise_bba1_top | 1.36x (3.03x) | 0.99x | 0.75x |
| chip6_push_bba1 | 1.36x (3.04x) | 1.62x | 0.98x |
| icm6_push_reg0125 | 1.22x (2.67x) | 1.24x | 0.94x |
| chip9_push_reg0125 | 1.18x (3.10x) | 1.32x | 0.90x |
| icm9_push_bba1 | 1.15x (2.88x) | 1.08x | 0.88x |

- The run before it, on the same kind of machine, gave 0.85x to 1.39x for 2,000,000 deals: differences of 10 to 20 % are the machine's noise.
- Beside 5 threads the GPU wins long runs by a little; beside the 15 threads of section 3.3 the CPU won everywhere. Numbers of threads between
  were not measured.
- Checking and sorting the log takes about half of the apply step (0.17 to 0.60 s of 2,000,000 deals). The two were not timed apart.
- The kernel's first launch in a process costs about 0.45 s more (compile, upload).
- With one runout the device does as well or better (1.06x to 2.15x against 5 threads), so the class needs no runouts in its key.

**`auto`**: `AUTO_MAY_CHOOSE_GPU` is as it was. `theta tune` times 400,000 deals, the length at which the device looks worst (small first batches), and
asks for 5 % or twice the noise: on this machine its rule gives the CPU for every spot in the last column, although long runs would gain. The error is on the safe
side; a longer timing would find those gains. `theta tune` itself was not run on the pod (the rule was applied to the table by hand). A
class picked for the GPU also takes short calls, which pay the first launch.

**Reported, not fixed here**: the CPU engine's `McSolver::run_seed` counts the deals of the first decision and the solver's own twice, so on the CPU a hand
sampled twice in one call, saved, read back and sampled again with the same seed deals the second sampling's hands again. It is so on main; the fix changes the
CPU's later deals (goldens). The GPU path counts them once (`a_hand_that_goes_on_deals_new_hands`).

**For `theta-fgs-gpu`** (built on e2c9e5b5c): merge this branch into it before it lands. It must take this branch's `mc_gpu/reference.rs`,
`cubecl_backend.rs` and `mc.metal` together (the stream changed in all three; a mix fails the twin tests), and `make_bundle.sh` conflicts: keep the crate
list and `--api` of this branch and add its files.

**Checks run**: the whole CPU workspace suite, doctests included, at the first fix (2,016 tests passed; the two signal tests that fail when the suite runs from
a background shell, where SIGINT is ignored, pass in the foreground); theta-preflop, theta-api (golden_api with it) and theta-cli again on the last code; the
CubeCL builds of theta-preflop, theta-api, theta-cli and theta-server; on lavapipe the five device tests and theta-api's `preflop_gpu`, `preflop_mc_gpu`,
`device_env_strict`. theta-api's `device` has one failure there, `a_gpu_left_unused_is_loud`, a postflop test that wants a warning which a software GPU never gives;
that code and test are main's. `pre-ci.sh` with clippy, check-docs, both scans. A trial merge after the ten branches ready on 2026-12-24 conflicts in `runpod.sh` (keep both
changes of the variable line and this branch's `logs_raw`) and in the `ops_json` golden (record it again); resolved so, it type-checks.

**Metal, first run** (2026-12-24, Apple M3 Pro, commit 7910343a2, whose engine code is the last one; logs on `theta-mac-checks-1224`,
`results/mac_checks_2026-12-23/raw/03_preflop_mc_gpu.log`): the five device tests pass, so the native Metal kernel gives the twin's log bit for bit on
every spot, the deep one included, and a dropped launch is no result. Of all `mc_gpu` tests 23 passed and one failed: the Metal source as C++ did not
compile there (`metal_shim` defines `thread` away before Apple's `<vector>` names std::thread). Fixed by the Mac session (standard headers first); it passes on the Mac and
here. **Still owed on a Mac**: the enumerated engine's `nash_gpu` tests on this branch, theta-api's `preflop_gpu` with `--features gpu`, `mc_gpu_bench` (accuracy and speed), `theta tune --thorough`.

Pods: $0.265, $0.023 (stopped to add measurements) and $0.322 (`results/gpu_cloud/ledger.tsv`).

## 9. Third review (2026-12-24, of 9d05dc454: the commits after c0a206048)

By a separate session that wrote none of the work (session_01NocKKMhQE4YpMa8DuawhYj coordinates; the author of section 8 is
session_01NocKKMAZbRQMLyJVLE3QXm). No fault found in the kernels, the bounds or the Mac test harness; one in the host's seed after a reset (below), missed at
first and found while reviewing `theta-mc-seed-count`. The review's own commits (a test's comment, that fix and its test) have not been read by anyone else.

**Deals repeated after a reset, fixed.** `run_gpu_partial` took the larger of the first decision's count and the solver's own. A reset within a call (deals, nodelocks,
`reset: all`, as many deals again) clears the first only, and a file has the first only, so after `save` and `load` the next run got the seed of the run after the reset: 3 of 9 launches had an old key. The seed
now counts the first decision, and right after a reset the solver's count apart from it. Only runs after such a reset deal other hands than before. Test: `path_tests::a_reset_and_a_file_do_not_bring_a_launchs_key_back`.

**The deal streams.** A count written from the kernels' formulas in C++, sharing no code with the branch:

- 134,217,728 deals (8,192 launches of 16,384, random 64-bit keys): no state repeats, of the deals or of the extra boards, and no two
  streams overlap within 200 words. The old 32-bit state repeats 2,074,046 times in as many deals.
- Keys chosen to be bad: only when the key's two halves differ by exactly the kernel's constant 0xA511E9B3 does a launch fall back to 32 bits. The keys
  come from the engine's 64-bit generator, so that is one launch in 4 billion.
- Bias, 16.8 million deals: the first combo, 20 card draws, one deal against the next, a deal against the same deal of the next launch, two draws of one deal, the
  dealt against the extra board, the 32 bits of a word. All within chance (the first combo gave 2.4 standard deviations, and 0.07 over 12 further sets of keys).
- The three kernels: the hands of 9,000 deals under three keys, worked out from the formula outside the kernels, are the hands in the log of
  the twin, of `mc.metal` run as C++ and of CubeCL on lavapipe.

**The bounds.** On lavapipe launches of 262,144 and 1,048,576 deals give the twin's log and EVs bit for bit. 4,194,240 deals (the new limit) and a log of
2^32 words are errors there (the software device refuses the buffer), never a wrong result, and the next launch is good again; 4,194,241 deals are refused before the
launch. A launch at the limit has not run on a real GPU. The default batch (16,384) is far below all of this.

**Planted errors**, the review's own (`raw/planted_errors_review3_2026-12-24.txt`): all 14 that change a deal are caught.

**Corrected**: `estimator_tests::BAR` said chance passes 5 standard errors in less than one run in a hundred with "a few thousand" quantities. There are 23,919:
at most one in seventy. The seeds are fixed, so the test does not flicker.

**Noted, not changed**: `THETA_MC_GPU_BATCH` changes which regrets a deal sees, so a seed's result, and is not in the solve cache's key. An answer from the cache
then differs by sampling noise from a run with the variable set.

**Checks**: merged with `theta-cache-key-device` onto main 5b176dfe8 (no conflicts), the whole CPU workspace suite passes (220 test programs, `golden_api`
included, from the foreground); again with the reset fix and `theta-mc-seed-count` in the merge: 221 programs, 1,797 tests passed, none failed. On lavapipe the five device tests, theta-api's `preflop_mc_gpu`, `preflop_gpu` and `device_env_strict` pass. All targets type-check without
warnings for Windows and macOS (default features); with `gpu,gpu-cubecl` on macOS and `gpu-cubecl` on Windows and Linux (theta-preflop, theta-api, theta-study)
the only warnings are main's, in theta-postflop's `gpu_cubecl.rs`. The bundle script packs with and without `--api` (not built on a pod). Clippy has nothing on the changed
lines, in the CPU and the CubeCL build; rustfmt, check-docs and both scans are clean. **Not run**: `check-arch.sh`, public CI, NVIDIA, Metal.

**Still owed on a Mac**: what section 8 lists, unchanged.
