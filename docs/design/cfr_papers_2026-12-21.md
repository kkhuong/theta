# Two parallel-CFR papers, mapped onto Theta (design note, 2026-12-21)

Kevin asked for the ideas of two papers he likes ("GPU CFR as matrix operations" and "parallel CFR") wherever they
make Theta faster without losing accuracy. This note gives what each paper does, what Theta already does, and a ranked
list of experiments with the agent or branch each belongs to. It is a design note: no code changed, nothing queued.

**Short answer.** Neither paper's general method beats Theta's specialised kernels on poker. The matrix form (paper 1)
is close to what Theta's breadth-first GPU kernel already does, level by level. But it stores poker's (public node ×
hand) structure as a generic sparse matrix, and it cannot do Theta's O(n) showdown with card removal. Paper 2's CPU
pipeline reaches 3.3× on 5 threads; Theta's CPU kernel already parallelises at every node and uses the same O(n)
showdown and per-card blocker sums. Four ideas from the papers still carry over, and they are the experiments below:

- **batching** many small trees into one level-by-level pass (block-diagonal matrices), for leaf-net label spots;
- **dense matrix-matrix products** where Theta really has a dense matrix: exact bunching;
- **parallelising the trunk level by level** under the subtree kernel's units, for big flops;
- **overlapping host and GPU work across spots**.

## The papers (checked against the PDFs)

The search results gave inconsistent dates. These are taken from the papers themselves (arXiv stamps and title pages):

| | Paper 1 | Paper 1's predecessor | Paper 2 |
|---|---|---|---|
| Title | Parallelizing Counterfactual Regret Minimization | GPU-Accelerated Counterfactual Regret Minimization | Real-Time Parallel Counterfactual Regret Minimization |
| Authors | Juho Kim, Tuomas Sandholm (CMU) | Juho Kim (University of Toronto), single author | Boning Li, Longbo Huang (IIIS, Tsinghua) |
| arXiv | 2605.14277v1 [cs.AI], **14 May 2026** | 2408.14778v5 [cs.GT], v5 of **2 Dec 2024** (v1 August 2024) | 2605.19928v1 [cs.GT], stamped **19 May 2026**; the title page says **May 20, 2026** |
| Status | preprint | preprint | preprint |

Paper 1 does not cite 2408.14778, but it has the same first author and the same method (logic matrices, level graphs
after GraphBLAS, CSR sparse products, CuPy on an RTX 4090), so it is the successor. Paper 2 cites paper 1 and
criticises it: the GPU code is "much slower than the most advanced CFR implementation methods on single threaded CPU"
(PokerRL). The same Tsinghua authors also wrote GPU-CFR (static dataflow and CUDA graph replay), which the guide
already discusses and E5 dropped for Theta (`gpucfr2026`, §E5: tree overhead under 4 % of a 3-way turn solve).

### Paper 1: CFR as linear algebra (Kim and Sandholm 2026)

- **Sequence-form CFR as sparse linear algebra.** Each player's tree-form decision process gets 0/1 "logic matrices":
  A and B map sequences to nodes, and C sums over a decision's actions, so normalising regrets is
  `r+ ⊘ Cᵀ(C r+)`. The tree is split into one adjacency matrix L⁽ᵈ⁾ per depth. A top-down pass applies L⁽¹⁾…L⁽ᵏ⁾
  (reaches), and a bottom-up pass applies them in reverse (values). Every step is a CSR sparse matrix-vector product
  or an elementwise operation (Algorithm 2).
- **Complexity.** Work per iteration Θ(|P|), the same as serial sequence-form CFR. Depth Θ(k log B), with k the tree
  height and B the branching factor. Memory Θ(|P|).
- **Variants are one-line changes** to the regret update: CFR+ floors regrets, DCFR scales them by sign, and PCFR and
  PCFR+ observe a prediction first. Alternating updates just mean not interleaving the two players' calls.
- **Numbers.** RTX 4090, Ryzen 9 3900X, CuPy, f64, against OpenSpiel's C++ CFR on 7 games (Table 1):

  | Game | Nodes | GPU vs OpenSpiel C++ |
  |---|---|---|
  | Kuhn poker | 58 | 360× slower |
  | Leduc poker | 9.4k | 1.9× slower |
  | Liar's dice | 290k | 1.5× faster |
  | Small battleship | 2.3M | 210× faster |
  | Large battleship | 52M | 4,100× faster |

  The GPU's iteration time is almost flat from Kuhn to large battleship: 14.3 ms on Kuhn, 19-39 ms on the others. That
  is CuPy's overhead per operation. The text gives the peak speedup over OpenSpiel's Python and C++ code as both
  18,889× / 3,413× (introduction) and 2.7×10⁴ / 4.1×10³ (Section 4). Appendix D notes that iterates diverge between
  implementations, because regret matching is numerically sensitive and the zero-vector thresholds differ. On medium
  battleship even OpenSpiel's own two implementations peak 3× apart.
- **The predecessor (Kim 2024)** applies the same matrices to the classical game tree, for vanilla CFR only. Its peak
  speedups are 401× over OpenSpiel's Python code and 203.6× over its C++ code (battleship, 2.5M nodes). The GPU is
  85× slower on tiny games. f32 is up to about 2× faster than f64 at scale. Building the matrices takes up to
  6,737 s, and pruning is hard because CSR matrices are expensive to update.

### Paper 2: a CPU-GPU pipeline for real-time HUNL (Li and Huang 2026)

- **Seven stages per iteration**, each parallel by information-set chain and/or by node with OpenMP:
  1. forward profile;
  2. reach aggregation into total, per-card and per-hand sums (O(1) blocker corrections);
  3. opponent reach by inclusion-exclusion;
  4. showdown by a rank-sorted O(n) sweep;
  5. batched GPU neural-net leaf evaluation (LibTorch), one forward pass for all depth-limited leaves;
  6. backward values;
  7. regret update, the only stage that changes with the CFR variant.

  Stages 3-4 (CPU) and 5 (GPU) have no data dependency, so they run at the same time. It is exact: "numerically
  identical results to a serial CFR implementation".
- **Pruning and abstraction.** EVPA pruning (a neural-net ensemble bounds action values, and dominated actions are
  removed before CFR starts) is on in every experiment. Abstraction is lossless (suit isomorphism) by default; lossy
  buckets are optional.
- **Numbers.** DGX Spark (GB10), 5 threads and 1 GPU. HUNL, depth-limited to the end of each street, SPR 64, 3 raise
  sizes (853 public nodes, 2,006,256 infosets, 1.08 billion histories), DCFR:

  | Street | 5 threads + GPU, ms per iteration | 1 thread, ms per iteration | Speedup |
  |---|---|---|---|
  | Preflop | 3.48 | 8.11 | 2.3× |
  | Flop | 54.47 | 181.1 | 3.3× |
  | Turn | 52.09 | 173.5 | 3.3× |
  | River | 47.04 | 160.0 | 3.4× |

  On the flop the stages take (ms) 8.9 / 8.3 / 14.2 / 0 / 11.5 (GPU, hidden) / 16.9 / 5.3. On the river the showdown
  takes 10.2 ms and there is no GPU stage. 50 preflop buckets save another 3.0×. On a 93-node river subgame with
  pruning and abstraction off, it reaches about 7× lower exploitability than PokerRL in the same wall time (DCFR and
  PCFR+).

## What Theta already does

| Technique | Paper | In Theta? | Where |
|---|---|---|---|
| Level-by-level GPU passes (one dispatch per depth, reaches down, values up) | 1 (L⁽ᵈ⁾ products) | **Yes.** Every node's row is one dispatch's threads, which is the level graph applied to a (node × hand) matrix | `gpu.rs` (breadth-first kernel); 3-way draft `theta-gpu-3way` |
| Whole subtrees per threadgroup, trunk on top (Cepheus-style trunk and subtrees) | 1 (related work) | **Yes**, subtree-major units plus a top tree | `gpu_subtree.rs`, `subtree_plan.rs` |
| Variant only in the update stage (CFR+, DCFR, PCFR+, …) | 1 and 2 | **Yes**, and measured: none beats DCFR on real spots (guide §E2) | `kernel.rs`, `variants.rs` |
| Alternating updates | 1 | **Yes** (2 passes heads-up, 3 for 3-way) | `solver.rs`, `multiway` |
| f32 on the GPU, f64 sums on the CPU | 1 (f32 vs f64) | **Yes**; terminal sums stay f64 on the CPU | guide §"The fast kernel" |
| Per-card and per-hand reach sums for O(1) card removal | 2 (stage 2-3) | **Yes**: 52 per-card sums and the same-combo term | `fast.rs`, `sweep.rs`; GPU `term_ps` |
| Rank-sorted O(n) showdown | 2 (stage 4) | **Yes** (sentinels, 4 fold banks); prefix sums on the GPU | `fast.rs`; `gpu.rs` `term_ps`; subtree sweep |
| Parallel by node on the CPU | 2 | **Yes**: rayon split at every node before the river, per-thread scratch | `fast.rs` |
| Lossless abstraction | 2 | **Yes**: suit isomorphism, also on the GPU | guide §"Suit isomorphism" |
| CPU and GPU at the same time | 2 (stages 3-4 beside 5) | **Partly**: `device: both` splits one solve's units between CPU and GPU (1.10-1.34× in low_memory / compact); a GPU worker for flop reports | `gpu_split.rs`; guide §"CPU and GPU on one solve" |
| Batched neural-net leaf evaluation on the GPU | 2 (stage 5) | **No, and not needed today**: Theta's leaf nets value a preflop end from range features, outside the CFR loop, on the CPU; Play's flop leaves use a discount model | `theta-preflop/src/realize/leafnet.rs`, `theta-play/src/tree.rs` |
| Pruning before CFR (EVPA) | 2 | **Rejected for study**: Theta's regret-based pruning is an option only, because it converges more slowly below 0.1 % of the pot | guide §"Rejected or optional" |
| Dense matrix-vector product per terminal | 1 (2024, dense and sparse) | **Yes, only for exact bunching**: `term_bx`, one thread per (terminal, hand) looping over the opponent's hands | `gpu.rs` `term_bx` |
| Many independent trees in one pass (block-diagonal) | 1 (implied by the form; "repeated games" in §5) | **No**: one spot per GPU solve | planned: batched label spots (roadmap, "Faster leaf-net data" item 2) |

### Why the general matrix form loses on poker (with the reasons)

1. **Poker's structure is a product.** A hold'em sequence-form decision point is (public node, private hand). Theta
   stores a public tree of rows: one row per (decision, action), over the 1,326 or fewer hands. The level matrix is
   therefore `L_public ⊗ I_hands`. Theta uses one thread per hand and a node table about 1,000× smaller than a CSR
   matrix with one entry per (node, hand) edge. Generic CSR would load an index for every value and give up
   contiguous rows, Theta's arena layout and the GPU's coalesced reads.
2. **The showdown is the work, and its matrix is dense.** In paper 1's form, a showdown's utility is a sparse product
   with the hand-vs-hand payoff matrix: about 1,326² ≈ 1.76M entries per terminal, minus blockers. Theta's sweep is
   O(n) plus 52 per-card corrections: about 1,000× fewer operations. Paper 2 also falls back on the sorted sweep
   (stage 4). On the CPU the 3-way showdown is 22,619 of about 23,600 profile samples (guide §E5). Making the tree
   walk faster cannot move that.
3. **Overhead.** Paper 1's GPU never goes below 14 ms per iteration. Theta's Metal kernels run a river iteration in
   0.06-0.15 ms, with many iterations encoded in one command buffer.
4. **Throughput is comparable, so there is nothing to catch up.** Paper 1's large battleship: 52M scalar nodes in
   22 ms on a 4090 (about 2.4G nodes/s, f64). Theta's breadth-first kernel on the small flop: 191,844 nodes × about
   800 hands in about 90 ms on the M3 Pro's 14-core GPU (about 1.7G (node, hand) entries/s, f32). The GPU is several
   times weaker, and Theta's kernel also does card removal. On the CPU, paper 2's flop is roughly 8M (decision,
   action, hand) entries in 54 ms on 5 cores. Theta's K72r is 550M entries in 0.49 s on 11 cores, about 3× per core.
   Trees, hardware and precision differ, so read these as orders of magnitude.

So the matrix form is worth taking where Theta's structure really is a matrix: a batch of independent trees, a dense
bunching weight matrix, and a trunk walked by too few threads.

## Experiments, ranked

Ranked by expected gain × probability ÷ cost, for what Kevin needs this week: leaf-net data and the 3-way GPU work.
Every experiment is judged by ARCHITECTURE principle 8 (bit-identical where possible, else the iterative-solver
quality bar) and keeps the stopping rule: **no early stopping and no less frequent accuracy checks**.

### 1. Batched label spots: a "forest" pass in block-diagonal form → batched GPU agent

**Idea (paper 1's form, paper 2's overlap).** Put B label spots side by side. Each depth's dispatch covers that
depth's nodes in every spot: the level matrices are block-diagonal (`L⁽ᵈ⁾ = diag(L⁽ᵈ⁾_1 … L⁽ᵈ⁾_B)`), and each tree
keeps its own shape, so spots with different SPRs and all-in cut-offs can share a batch. The breadth-first kernel
already works in this form. What changes:

- a per-node spot index;
- per-spot hand counts (`n0` / `n1` move from `Params` to a small per-spot table);
- per-spot DCFR factors (spots start at different iterations);
- rows at each spot's own offsets.

**Do these first (step 0 and a cheap version).**

- **Step 0 (already on the roadmap): time split and process scaling.** Profile one label spot with `GPU_PROFILE=1`
  (`theta-gpu-speed`). Measure how much of the GPU time falls in levels with fewer than about 20-30k (node, hand)
  threads (flop-street levels: a few nodes × about 1,000 hands), and how much is host time: tree build, the check-down
  game, and the exploitability check every 20 iterations, which runs on the CPU while the GPU waits. Then run 2 and 3
  GPU worker processes at once. If 2 processes give about 2× the spots per hour, the GPU is underused and batching
  pays. If not, the forest's ceiling is low: say so and stop.
- **Two spots in flight per GPU worker (paper 2's overlap at spot level).** The worker keeps two solves. While the
  CPU checks spot A's exploitability or builds spot C, the GPU iterates spot B. Each spot's arithmetic and stopping
  points are unchanged, so labels are **bit-identical** to today's GPU worker. This is a small change in
  `leafnet_data` / `realize::FlopDevice`, with no kernel work, and it makes the GPU worker's host side take less than
  one core (the throughput criterion in the 3-way design note).

**Expected gain.** It depends on step 0. The deep turn and river levels (49 × 48 runouts × hands) already fill the
GPU, so the kernel alone probably gives 1.1-1.5× per GPU worker on the Mac. The pipeline hides the CPU-side checks
and builds. On a rented RTX 4090 (CubeCL CUDA, 128 SMs) a single label spot cannot fill the GPU at the shallow
levels, so batching there is likely worth more (2× or more). Measure it in the CubeCL port, with the cost shown
first.

**Cost.** The two-in-flight version: about half a day. A Metal forest on the breadth-first kernel: 1-2 days. CubeCL:
1 day after that.

**Accuracy risk: none new.** Each thread does exactly what it does in a single-spot run, and nothing reduces across
spots, so a forest of B spots must give **the same bits** as B single-spot breadth-first runs (that is the test).
Against the CPU, today's GPU label bar holds: `realize::tests::gpu_flop_solve_matches_the_cpu`, and in
`results/gpu_speed_2026-12-20/leafnet`, worst 1.61 % of the pot at range level against a 2 % bar. Each spot keeps its
own check every 20 iterations and its own 2 % / 60-iteration stop.

### 2. Exact bunching terminals as matrix-matrix products → GPU parity agent (Metal; CubeCL on `theta-gpu-cubecl-storage`)

**Idea (paper 1's dense and sparse operations, used where Theta's matrix really is dense).** `term_bx` computes, for
each terminal, `Σ_g W_board[h,g] · x_g` (fold) or the same sum masked by strength (showdown), where W is the
1,326 × 1,326 bunching weight matrix of that terminal's board, or n₀ × n₁ after range trimming. That is a
matrix-vector product per terminal: W is streamed from memory once per terminal, so the kernel is memory-bound. The
terminals of a river subtree share one board, about 21 of them on river_srp's menu. Stacking their opponent rows into
X turns them into one `W · X` product, which reads W once for all of them. Showdowns: sort the opponent columns by
strength, and the win and lose masses become row prefixes. Tiles below the diagonal are plain matrix products (Metal
`simdgroup_matrix` 8×8 f32 tiles, or CubeCL's matrix-multiply primitives); only diagonal tiles need the mask. The
terminal phase runs once per pass after the down pass, so grouping terminals by board needs no change to the level
order.

**Expected gain.** 2-4× on bunching terminals: up to k× less memory traffic for W, with k the terminals per board.
Bunching solves are already 4.7-8.3× faster on the GPU than on the CPU, and they are the MTT case where folded
players' cards matter. This does not help chip-EV trees, whose O(n) sweep is already far below a matrix product.

**Cost.** 1-1.5 days on Metal, about 1 day on CubeCL (which has no bunching yet: refused on CubeCL).

**Accuracy risk: low, quality bar.** The summation order changes, so results are not bit-identical to `term_bx`.
Keep a fixed tile order so the result is deterministic. Check every terminal against the CPU's f64
`bunching::exact_terminal` with random reaches (within 1e-6 of the largest value, as the 3-way plan does), then whole
solves against the CPU through `gpu_check` (exploitability no worse, EVs within the class bar). `term_bx` stays
behind a switch as the reference.

### 3. A level-by-level trunk under the subtree kernel, for big flops → GPU speed agent (`theta-gpu-speed`, after its router merge)

**Idea (paper 1's related work: "our technique can be augmented to Cepheus").** The subtree kernel walks the top tree
with one threadgroup. On flops that is over 1,000 serial nodes, which makes the kernel 0.63-0.67× the breadth-first
kernel, so flops go breadth-first. The breadth-first kernel needs about 16× the working memory, though: a small flop
peaks at 1.03 GB of working rows, and the memory check sends big flops back to the subtree kernel. Hybrid: the units
stay subtree-major, and the top tree runs level by level, one dispatch per top level over all its nodes × hands. That
is the breadth-first kernel restricted to the trunk, reading each unit root's value row as a leaf.

**Step 0.** Measure the top walk's share of a subtree-kernel flop iteration (per-phase GPU timestamps, as `gpu_bench`'s
profile). The gain is bounded by that share.

**Expected gain.** If the top walk is most of the 0.63× gap, flops on the subtree kernel reach breadth-first speed or
better, with about 16× less working memory. That matters most for big flops on the 18 GB Mac and for `device: both`,
which already runs the subtree kernel's units.

**Cost.** About 1.5 days, Metal first. The plan already has the top table (`subtree_plan::GNode`: parent, depth,
children).

**Accuracy risk: low.** A top node does the same per-hand arithmetic in the same child order, so aim for **the same
bits** as the serial top walk. Test the same bits on turns, where both versions run, and the quality bar on flops.

### 4. The 3-way GPU kernel: what the papers change → the 3-way agents (Metal `theta-gpu-3way`, CubeCL `theta-gpu-3way-cubecl`)

- **Keep the plan.** The breadth-first-first plan in `docs/design/gpu_multiway_2026-12-21.md` (on `theta-gpu-3way`)
  is already paper 1's level form with three reach rows. Paper 1 suggests a dense tensor product for multiplayer
  payoffs. For three-way hold'em showdowns that is an n³ tensor against the planned segmented prefix sums (O(n) per
  hand plus a gather), so **do not** follow the paper there.
- **Precision.** Paper 1's Appendix D shows that iterates of correct implementations drift apart because regret
  matching is sensitive and zero thresholds differ. This supports the plan as written: TwoSum (double-float)
  accumulators behind a flag, a zero snap set from the accumulator's noise floor (not 1e-12), and the quality bar
  rather than bits.
- **One dispatch per terminal kind per pass.** All terminals of a kind across every level go in one dispatch after
  the down pass, as heads-up `term_ps` does. Launches then do not grow with tree depth. This matters for the label
  tree (flop b33, turn and river check or all-in), whose levels are narrow.
- **Later:** once the kernel passes, 3-way label spots can use experiment 1's forest unchanged (block-diagonal works
  for any player count). The two-in-flight pipeline applies at once to a 3-way GPU worker.

Gain: no new speed claim. These keep the 3-way agents away from the paper's slow general paths. Cost: none beyond the
plan. Risk: as the plan says.

### 5. Fewer dispatches in the breadth-first kernel → GPU speed agent

**Idea (paper 1's depth bound, Θ(k log B)).** On `theta-gpu-speed` the profile of a turn has the level passes taking
about 70 % (reaches 0.64, values 0.95, terminals 0.59 ms per iteration). The narrow levels near the root are
launch-bound. Two changes:

- fold consecutive levels whose total (node × hand) count is under one dispatch's worth into one dispatch (a thread
  walks its hand through those levels in order);
- keep the fused `up_rm` (already A/B'd there).

**Gain:** 5-10 % on turns and label flops (estimate: about 2 passes × 3 kinds × depth dispatches at 1-2 µs each).
**Cost:** half a day. **Risk:** none: the same operations in the same order give **the same bits** (test as
`fused_regret_matching_gives_the_same_bits`).

### 6. Simultaneous updates on the GPU → theta speed queue (after phase 2; already listed there)

**Idea.** The matrix form handles both players in one pass naturally: one down pass with both reach rows, which the
breadth-first kernel already carries, then one up pass that computes both players' values and shares each terminal's
sorted layout. That halves the passes per iteration. **But** alternating updates usually need far fewer iterations
(Burch, Moravčík and Schmid 2019), and Theta's stop is a target, not a fixed number of iterations, so the
time-to-target can easily get worse. Measure time to 0.3 % of the pot on river_srp, turn_srp and the label flop.
**Risk:** a different algorithm, judged by the quality bar and exploitability at the stop, with no early stopping.
**Expected:** a likely wash; low priority.

### 7. Dependency-driven top walk in `device: both` → device-both owner (`gpu_split.rs`)

**Idea (paper 2's overlap).** Today the CPU walks the top tree after both sides finish their units. It could start
each top subtree as soon as its units are done. **Gain:** small: the top tree is short on turns and fast on 11
threads on flops. **Risk:** the same bits if the walk order per node is kept. Only if a profile shows the tail matters.

## Not worth doing for Theta (and why)

- **Rewriting the engine as generic sparse linear algebra** (paper 1, paper 1's predecessor): loses the
  `public ⊗ hands` structure and the O(n) showdown (above), and carries a large overhead floor. Theta's kernels are
  already level-synchronous where that pays.
- **EVPA pruning** (paper 2): it removes actions on the basis of a neural net's value bounds before solving, so a
  wrong bound silently changes the answer. Theta's study answers must hold their exploitability bar, and even Theta's
  exact regret-based pruning converges more slowly below 0.1 % of the pot. At most, Play could use it one day.
- **Lossy buckets** (paper 2's 3.0× from 50 preflop buckets): Theta solves exact ranges. Its lossless abstraction
  (suit isomorphism) is already on, on the CPU and the GPU.
- **A GPU neural-net stage inside the CFR loop** (paper 2 stage 5): Theta has no per-iteration, reach-conditioned
  value net. If the multiway leaf value net in the guide's "Next" is ever reach-conditioned, paper 2's design is the
  template: one batched forward pass per iteration for every leaf, overlapped with the CPU showdowns.
- **More CFR variants** (both papers list CFR+, DCFR, PCFR, PCFR+): Theta has all of them and more. E2 measured them,
  and DCFR stays the default.

## Who owns what

| # | Experiment | Owner (branch / agent) | First step |
|---|---|---|---|
| 1 | Two spots in flight, then a block-diagonal forest pass for label spots | batched GPU agent (roadmap "Faster leaf-net data" item 2); CubeCL port on Runpod later | step 0: per-level profile + 2-3 GPU processes |
| 2 | Bunching terminals as `W · X` matrix products | GPU parity agent (`theta-gpu-parity`; CubeCL on `theta-gpu-cubecl-storage`) | a per-terminal test against `bunching::exact_terminal` |
| 3 | Level-by-level trunk under the subtree kernel | GPU speed agent (`theta-gpu-speed`, after its merge) | step 0: the top walk's share on a flop |
| 4 | 3-way: keep sweeps, TwoSum, one terminal dispatch per kind; forest later | 3-way agents (`theta-gpu-3way`, `theta-gpu-3way-cubecl`) | none new |
| 5 | Fold narrow levels into fewer dispatches | GPU speed agent | A/B with the same-bits test |
| 6 | Simultaneous updates on the GPU | theta speed queue (after phase 2) | time to target on 3 spots |
| 7 | Dependency-driven top walk in `device: both` | device-both owner | only if a profile shows the tail |

Sources: the three PDFs (arXiv 2605.14277v1, 2408.14778v5, 2605.19928v1), read in full; the guide
(`docs/guide/theta_solver.tex`: the postflop kernel, GPU kernels, E2, E5); `docs/PLATFORMS.md` (GPU, CubeCL);
`crates/theta-postflop/src/gpu.rs`, `gpu_subtree.rs`, `subtree_plan.rs`, `gpu_kernel.rs`, `gpu_cubecl.rs`;
`theta-gpu-speed`'s `results/gpu_speed_2026-12-20` (router, per-phase profile, leaf-net GPU labels);
`theta-gpu-3way`'s design note. Postflop timings quoted from Theta are pot 1000 chips, **no ante** (the pot is dead
money); the leaf-net label spots post a **BB ante of 1bb from the stack** (pot 10bb at the flop).
