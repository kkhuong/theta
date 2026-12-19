# GPU (Metal) path for low_memory and compact solves (2026-12-18, slot a, branch theta-gpu-compact)

The first of the three engine items Kevin queued after the spike guard (docs/ROADMAP.md): give the last-iterate
modes, `low_memory` (f32 regrets, no strategy sums, DCFR+) and `storage: "compact"` (the same with the river's regrets
in 8 bits, `crate::fp8`), a GPU path, under the owner's rules: safety layer first (differential tests against the CPU
path, checked invariants), shared memory, ship only where measured faster, `auto` on the GPU only for those classes.

**Ante structure**: every spot here is postflop with no ante; the pot at the root is dead money (1000 chips in
`gpu_bench`, 100 in the agreement tests, 1000 in `theta tune`'s spots).

## What was built

- **theta-postflop `gpu`** (feature `gpu`, macOS): `GpuSolver` has a last-iterate mode, chosen from the game
  (`Game::is_last_iterate` / `is_compact`; the kernel options must be DCFR+ without pruning, anything else is refused
  with the reason). It has no strategy-sum buffer. A decision's regrets are either an f32 row (low_memory, and the
  compact storage's flop and turn) or an 8-bit row (the compact storage's river: two codes per 16-bit word, one f32
  scale per decision). New kernels in their own library, compiled with fast math off: `rm_li` (regret matching from
  either kind of row), `up_li` (values and the DCFR+ update of f32 rows: `max(R * alpha + (c - v), 0)`), `up8` (one
  threadgroup of 256 threads per 8-bit decision of a level: the node's values, then the row's new regrets encoded as
  `fp8::encode_words` does: the row's maximum, the scale, the seed from the row's own numbers, the per-hand guard,
  unbiased stochastic rounding, two codes per word; every thread writes only words whose old codes it read itself).
  `down` and the terminal kernels are the f32 path's.
- **Shared memory** (Kevin's rule): the f32 regret arena and the 8-bit word arena are wrapped in place
  (`newBufferWithBytesNoCopy`, as the f32 path's regret and sum arenas), so the GPU's updates are the game's. The one
  copy the layout forces: each 8-bit row's scale lives in its node's body (`tree::Packed::regret_scale`, scattered
  over the node arena), so the GPU keeps the scales in a buffer of one f32 per node and writes them into the nodes
  after each chunk (`sync_strategy_sums`; one f32 per river decision). A tree too small for a 16 KB page, or whose
  rows were replaced piecemeal, gets copies instead (`is_shared()`; `new_with_copies` forces that).
- **The CPU's zero-reach rule on the GPU** (found by the differential test): the CPU walk returns at a node no
  opponent hand reaches, so the traverser's decisions below it are neither updated nor discounted that iteration; the
  GPU updated (discounted) them. `down` now stamps each node the opponent reaches (`alive`, a per-pass stamp, no
  reset), and `up` / `up_li` / `up8` skip a decision whose parent was not stamped. This also changes the existing f32
  (DCFR) GPU path, which had the same difference, towards the CPU's answer (its tests and timings unchanged within
  noise: turn 3.93 vs 3.97 ms per iteration).
- **theta-study**: `postflop_solve` with `low_memory` or `storage: "compact"` may run on the GPU (`device`). The GPU
  needs the full tree (an isomorphic one is not built) and its working rows; the memory check uses the full tree in
  that storage plus `theta_postflop::estimate::gpu_working_bytes` (checked against `GpuSolver::bytes`: 1.2x over, an
  upper bound). After each chunk the game is parked as after the CPU's (`park_last_iterate`), so every reader sees
  the same state. 16-bit storage, another `cfr_variant` or `prune` stay on the CPU with `run.device_note`.
- **auto** (`device: "auto"`): the tuned device table has classes of their own for these modes
  (`street/size/feature-lowmem`, `-compact`; `theta tune` measures river and turn, chip EV and exact bunching); a
  class not measured follows the built-in rule, the same as f32's: the GPU only with exact bunching.
- **The spike guard** is unchanged: it reads the same checks from the same loop (`spots::run_solver_with` calls
  `gpu_iterate` where it calls `fast_iterate`), so a GPU run is checked at the same iterations
  (`tests/gpu.rs::low_memory_and_compact_on_the_gpu_agree_with_the_cpu` asserts the check lists are equal) and
  flags `accuracy_warning` the same way.

## Safety layer: differential tests and invariants

`cargo test --release -p theta-postflop --features gpu --lib gpu` (output: `agreement.txt`):

| test | what | result |
|---|---|---|
| `gpu_encoder_matches_the_cpu_bit_for_bit` | the GPU's 8-bit encoder (`enc8_rows`, the `encode_row` of `up8`) against `fp8::encode_words` on 163 rows (1-1326 hands, 1-6 actions, values over 40 binades, zeros, ties, an infinite row): codes and scale | bit for bit, 182,320 codes |
| `gpu_low_memory_matches_the_cpu_kernel` | low_memory, 200 iterations, river and turn: invariants (every regret >= 0 and finite), exploitability, EVs, action frequencies | below |
| `gpu_compact_matches_the_cpu_kernel` | compact, 200 iterations, river and turn: invariants (regrets >= 0, scales >= 0 and finite), exploitability, EVs, action frequencies | below |
| `gpu_last_iterate_shared_matches_copies_bit_for_bit` | both storages: the GPU over the game's own arenas vs over copies, with a park between chunks | bit for bit |
| `gpu_working_bytes_bound_the_solver` | the memory estimate against `GpuSolver::bytes` | 1.2x, an upper bound |
| `gpu_refuses_other_kernel_options` | pcfr+, pruning, linear: refused with the reason | |
| theta-api `tests/gpu.rs` (7) | `postflop_solve` low_memory and compact on device gpu vs cpu (values, exploitability, the guard's checks), auto and the fallbacks | pass |

Agreement after 200 iterations (pot 100; action frequencies: each action's share of the actor's range at the root
and the three decisions one action below it, weighted by reach times matchups, as
results/compact_accuracy_2026-12-18 measures them):

| spot | storage | exploitability CPU / GPU (chips) | OOP EV CPU / GPU | action frequencies GPU vs CPU | the reference |
|---|---|---|---|---|---|
| river Ks7d2c5h9s | low_memory | 0.09081 / 0.09081 | 46.79889 / 46.79889 | 0.0000 points | |
| turn Ks7d2c5h | low_memory | 0.12328 / 0.13418 | 43.93939 / 43.93951 | 0.059 points | CPU compact vs CPU low_memory: 0.022 |
| river | compact | 0.09174 / 0.12294 | 46.79864 / 46.79851 | 0.301 points | CPU vs CPU with other rounding: 0.299 points, 0.09614 |
| turn | compact | 0.15045 / 0.15459 | 43.93936 / 43.93953 | 0.018 points | CPU vs CPU with other rounding: 0.017 points, 0.15743 |

**Tolerances and why** (in the tests' doc comments):
- **EVs**: each answer is an epsilon-equilibrium of a zero-sum game, so each player's EV is within the answer's
  exploitability (both players' gains summed) of the game's value: |EV_gpu - EV_cpu| <= E_gpu + E_cpu, whatever the
  rounding. This holds for every spot above with a wide margin (differences 1e-4 chips against E = 0.1-0.3).
- **low_memory**: the GPU and the CPU differ only in rounding (the GPU's showdown sums are f32, the CPU's f64 in
  another order), but regret matching is discontinuous at zero regret. On the turn spot at iteration 1, A9s facing a
  river bet values fold and call exactly the same in exact arithmetic; the CPU's f64 sums keep that tie, the GPU's
  f32 sums break it by one ulp, and the hand plays a pure fold instead of 50/50 at iteration 2. From there the two
  last iterates take different paths. This is not instability of the CPU: a CPU run whose inputs differ by rounding
  only (OOP's range weights times 1 + 2^-20, the same game scaled) stays within 0.01 points. Bar: exploitability
  within 25 % plus 0.02 % of the pot; action frequencies within twice the CPU's own compact-vs-low_memory difference
  on the same spot plus 1 point (the 8-bit storage is a perturbation the product already treats as the same answer).
- **compact**: the 8-bit rows round stochastically from a hash of the row's numbers, so any difference in an input
  draws other random bits and two runs take different, equally unbiased roundings from then on. The encoder itself is
  the CPU's bit for bit. Bar: the CPU against itself with other random bits (inputs differing by rounding only): the
  GPU differs from the CPU by no more than twice that plus a floor (exploitability 25 % and 0.02 % of the pot, 1 point
  of action frequency). Measured: the GPU differs from the CPU as much as the CPU differs from itself (0.301 vs 0.299
  points, 0.018 vs 0.017).

`unsafe`: no new kind of site. gpu.rs already holds the Metal calls and shared-buffer views, which have no safe form.
The new sites are the views of `copy_back_li` (a length-checked row view per buffer, the scale buffer's view) and the
encoder test's, each with its `SAFETY` note, listed in `safety/unsafe_sites.toml` (gpu.rs: 19 sites, the new
differential tests named). Miri cannot run Metal (tests marked ignore with the reason); `scripts/unsafe-checks.sh` runs
the module's AddressSanitizer tests. Clippy's `undocumented_unsafe_blocks` and `multiple_unsafe_ops_per_block`, denied
in gpu.rs, pass.

## Measurements

**Machine**: M3 Pro (5 P + 6 E cores, 14-core GPU), 18 GB, macOS; other agents' processes running (load 2.5-3 at the
start), swap 7.7-7.8 GB in use and not growing (`per_iteration/swap.log`). **Build**: release, `--features gpu`, this
branch. Timings under `scripts/bench.sh lock --quiet` in the night window (05:19-05:42).

### Per iteration (`gpu_bench`, medians of 5 processes per case)

`results/gpu_compact_2026-12-18/bench.sh GPU_BENCH OUT 5` then `summary.sn OUT`. `gpu_bench`'s spots (no ante, pot
1000): BB defend vs BTN open ranges (`examples/gpu_bench.rs`); river Kh7d2c5s9h and turn Kh7d2c5s: stack 2000, bets
33 % and 75 % and all-in every street, no raises, cap 2; flop Kh7d2c: stack 3500, one 75 % bet per street, no raises,
cap 1. icm: 50/30/20 with a third stack of 2000; exact: exact bunching of two folded players (U8 and U7 opens of an
8-max 20bb table, roughly). CPU: theta's fast kernel on 11 threads (`Game::iterate`; low_memory and compact through
`iterate_with`, DCFR+); GPU: `GpuSolver::iterate` after one warm-up iteration. Both on the full tree (these boards
have no suit isomorphism). The answer columns are the first run's after the same iterations.

| tree | payoff | storage | iterations | CPU ms/it | GPU ms/it | GPU speed-up |
|---|---|---|---|---|---|---|
| river | chip EV | f32 (DCFR, sums) | 1000 | 0.060 | 0.130 | 0.46x |
| river | chip EV | low_memory | 1000 | 0.070 | 0.130 | 0.54x |
| river | chip EV | compact | 1000 | 0.100 | 0.160 | 0.62x |
| turn | chip EV | f32 | 100 | 2.190 | 3.930 | 0.56x |
| turn | chip EV | low_memory | 100 | 2.440 | 3.790 | 0.64x |
| turn | chip EV | compact | 100 | 3.850 | 3.950 | 0.97x |
| flop | chip EV | f32 | 20 | 53.49 | 96.75 | 0.55x |
| flop | chip EV | low_memory | 20 | 59.11 | 92.97 | 0.64x |
| flop | chip EV | compact | 20 | 79.36 | 94.56 | 0.84x |
| river | exact bunching | f32 | 100 | 3.550 | 0.400 | 8.87x |
| river | exact bunching | low_memory | 100 | 3.570 | 0.480 | **7.44x** |
| river | exact bunching | compact | 100 | 3.640 | 0.480 | **7.58x** |
| turn | exact bunching | f32 | 12 | 104.5 | 22.25 | 4.70x |
| turn | exact bunching | low_memory | 12 | 109.2 | 22.00 | **4.96x** |
| turn | exact bunching | compact | 12 | 104.7 | 22.35 | **4.69x** |
| river | ICM | f32 | 400 | 0.070 | 0.170 | 0.41x |
| river | ICM | low_memory | 400 | 0.070 | 0.120 | 0.58x |
| river | ICM | compact | 400 | 0.110 | 0.160 | 0.69x |
| turn | ICM | f32 | 60 | 2.430 | 3.880 | 0.63x |
| turn | ICM | low_memory | 60 | 2.520 | 3.740 | 0.67x |
| turn | ICM | compact | 60 | 3.360 | 3.960 | 0.85x |

Full table with the answers: `per_iteration/summary.md`; every run: `per_iteration/runs.txt` (`gpu_bench` prints 2
decimals, so the river's chip EV rows are coarse). The GPU's 8-bit rows cost 4 % over its f32 rows (turn 3.95 vs
3.79 ms); the CPU's cost 34-58 % (turn 3.85 vs 2.44, flop 79 vs 59), which is why compact comes closest.

**Peak memory**, the small flop alone on each side (`ONLY=cpu|gpu`, `/usr/bin/time -l`, `per_iteration/memory.txt`):

| storage | CPU peak RSS | GPU peak RSS |
|---|---|---|
| f32 | 600 MB | 991 MB |
| low_memory | 336 MB | 1014 MB |
| compact | 150 MB | 1008 MB |

The GPU's working rows (current strategy 4 bytes per entry, a value row per node, reach rows: 825 MB here) dwarf the
compact storage's 1 byte per river entry: **on the GPU the compact storage saves no memory**. It only gives the GPU
the same answer as the CPU's compact solve. For a tree that needs compact to fit at all, the GPU path does not fit
either (the memory check then keeps the CPU, with the reason in `run.device_note`).

### End to end (`theta tune`, default profile, `tune_device_classes.json`)

`postflop_solve` on device cpu vs gpu, `theta tune`'s spots (river Kh7d2c5s9h / turn Kh7d2c5s, BB defend vs BTN open,
pot 1000, stack 2000, bets 33 / 75 % (+ all-in on turn and river), raises all-in, cap 2; exact bunching 8-max depth
20bb), medians of 3, whole solves (tree build, bunching tables and the CPU's exploitability check included); the GPU
must agree and be 3 % faster:

| class | CPU ms | GPU ms | GPU speed-up | chosen |
|---|---|---|---|---|
| river/small/chipev-lowmem (80 it) | 13.0 | 30.5 | 0.43x | cpu |
| river/small/exact-lowmem (80 it) | 78.3 | 43.4 | 1.81x | **gpu** |
| river/small/chipev-compact (80 it) | 13.8 | 23.4 | 0.59x | cpu |
| river/small/exact-compact (80 it) | 119.1 | 61.5 | 1.94x | **gpu** |
| turn/small/chipev-lowmem (60 it) | 312.8 | 311.9 | 1.00x | cpu (under the 3 % margin) |
| turn/small/exact-lowmem (10 it) | 1798.4 | 958.4 | 1.88x | **gpu** |
| turn/small/chipev-compact (60 it) | 250.6 | 300.0 | 0.84x | cpu |
| turn/small/exact-compact (10 it) | 1773.8 | 1061.0 | 1.67x | **gpu** |

(The f32 classes in the same run: river and turn chip EV and ICM on the CPU, 0.41-0.76x; exact bunching on the GPU,
2.0x and 1.8x.) Every class agreed. The bar for the last-iterate classes: game values within the sum of the two
exploitabilities plus 0.2 % of the pot (the epsilon-equilibrium bound, the real check), exploitability within 0.2 % of
the pot plus half the larger (f32: a tenth). A last iterate swings about 2x at a fixed early iteration between
equally correct runs: in a first version the quick profile ran the river's exact-bunching compact class for 40
iterations, CPU 2.3 % and GPU 1.2 % of the pot, values 0.26 chips apart inside a bound of 38, and refused the GPU on
the 25 % bar; the class now runs 80 iterations in every profile, as the default profile's did. The table is this machine's; the built-in rule (no tuning file) gives the same
choices.

## Where the GPU's time goes (why chip EV is not faster)

Flop low_memory on the GPU, 93 ms per iteration, by switching kernel groups off (a throwaway build): terminal
values about 60 ms, `down` (reach rows) 16 ms, `up` 12 ms, regret matching and fixed costs 5 ms. The breadth-first
design streams every node's reach row and value row through memory once per pass: gigabytes per iteration on a flop.
The CPU's depth-first walk keeps a subtree's rows in its caches. The 8-bit rows are not the problem (4 %). Beating the
CPU on chip EV needs another design, **subtree-major**: a river subtree per threadgroup, its reach and value rows kept
on chip, the terminal sweep fused in. That would also bound the GPU's memory by a batch instead of the whole tree,
which is what compact needs. Not attempted here: it is a new engine, not a tuning of this one. Smaller wins measured
or estimated: precomputed merge positions in `term_tg` instead of the per-hand binary searches (perhaps 20 % of the
terminal time) would not flip any chip EV class (flop 0.64x -> ~0.75x).

## Not done, and why

- **Flop with exact bunching**: not measured. The GPU (and the CPU) hold a pair-weight matrix per river board, about
  4 GB for the small flop: over what this shared 18 GB machine had free (swap already 7.7 GB). The river and turn
  classes measured 4.7-7.6x per iteration; a flop is the same kernel over more boards.
- **Medium and large flops** in compact: not measured, for the memory reason above. Chip EV is slower on the small
  flop (0.84x), and the GPU's working rows grow with the tree, so the CPU stays the choice; `theta tune --thorough`
  measures flop/medium/chipev when memory allows.
- **Agreement closer than rounding allows**: the GPU's f32 terminal sums could be made compensated (two-float), so
  exact ties survive as on the CPU. That costs terminal speed and the last iterate would still diverge at the next
  near-tie. Not done; the tolerances above are the CPU's own noise.
