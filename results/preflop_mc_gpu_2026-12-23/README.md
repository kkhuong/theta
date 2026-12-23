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

**Batch size and staleness.** The first batches are small (1024) and grow with the deals already done
(`done / 8`, at most `mc.gpu_batch`, default 32768), so regrets are never more than ~12 % of history stale: at the start
(all strategies uniform) many threads would otherwise play a stale uniform strategy.

**Backends move arrays and run the kernel; one host plan.** `mc_gpu::Plan` (static) / `Snapshot` (per batch) /
`Launch` / `BatchOut` are shared; `Backend::run` is the only per-backend function. Three implementations: the
safe Rust twin `reference` (any machine, CI), CubeCL (`gpu-cubecl`, CUDA / Vulkan / DX12 through theta-postflop's
`gpu_cubecl::device`, one `#[cube]` kernel), native Metal (`gpu`, macOS, `mc.metal`, never run off a Mac in this
session). Macs use native Metal over CubeCL (`THETA_GPU_KERNEL=cubecl` forces CubeCL there, as for postflop).

**Safety layer.** `Plan::check` validates every index the kernel can read (child ids, offsets, end tables, order
lists, action counts, stack depth, sizes against u32) before any launch; `Snapshot::check` the snapshot's lengths;
launch faults (stack overflow, dealing that cannot find a free card, log overflow) come back as flags and are an
error, never a result: a batch that overflowed the log is rerun with a bigger log (nothing was applied from it).
No new `unsafe` (CubeCL buffers go through theta-postflop's existing `CubeBuf`, made `pub`; Metal through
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

(The rest of this file is filled in as the work is done.)
