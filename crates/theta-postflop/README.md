# theta-postflop

theta's exact postflop engine (no card abstraction) for 2 and 3 players: flop, turn or river roots, Pio-style bet
trees, chip EV or any per-terminal payoff (ICM, bounties, ...), rake, live-game bet caps. The 2-way mode is `Game`
(this README); the 3-player mode (2 to 4 players, side pots, any hand-end valuation) is `multiway` (section "3-player
mode" below and [docs/reference/multiway.md](../../docs/reference/multiway.md)). The 2-way solver is the fast
DCFR (`Game::iterate`, `src/fast.rs`), theta's own solve loop (used by `theta-check` and the theta API; structure
after postflop-solver, Wataru Inariba, AGPL-3.0-or-later, credited in the file header); `iterate_reference` is the
original f64 DCFR walk it is tested against.

PioSOLVER compatibility is not in this crate (refactor phase 3, 2026-12-16): the UPI commands, `.cfr` files and
PioSOLVER's own walks (`v4_small`, `v4_large`, `pio_cfr`, `original_pio`, hiros-rs's reproductions) are
[theta-pio](../theta-pio/README.md), on top of this crate. They read the tree through the public node types, the
decision rows (action-major, Pio's layout) and this crate's f64 terminal values (`solver::{fold_values,
showdown_values, deal, add, both_values, Rake}`); the node types hold no Pio fields.

## Building a game

```rust
let mut cfg = TreeConfig { board: parse_board("Kh7d2c")?, pot: 1000.0, eff_stack: 3500.0, cap: 2, ..Default::default() };
for p in 0..2 { for st in 0..3 { cfg.sizes[p][st] = StreetSizes { bet: vec![33.0, 75.0], allin: true, ..Default::default() }; } }
// Isomorphic build (turn / river cards of interchangeable suits built once); Game::new builds the full tree.
let mut g = Game::with_options(cfg, [&Range::parse(oop)?, &Range::parse(ip)?], BuildOptions::default())?;
while g.exploitability_fast().0 > 0.003 * g.cfg.pot { for _ in 0..10 { g.iterate(); } }
```

Money model: `pot` is dead money at the root, `invested[p]` what each player put in since the root; a chip-EV payoff
is the change of the player's stack, so the two payoffs of a terminal sum to the pot (minus rake).

Tree options (`TreeConfig`): per player and street `StreetSizes` (street_sizes.rs, the same for any number of players) (bets as % of pot, raises as % of the pot after
calling, donk sizes, all-in; raises by raise level: `raise` is level 1 and every level when `reraise` is empty,
`reraise[k]` level k + 2, the last one repeating; `raise_sizes(level)`, `set_raise_level`; docs/reference/solver.md
"Postflop trees: raise sizes by raise level"), `allin_commit` (per street: a bet or raise putting in at least that
share of the stack behind becomes all-in, GTO Wizard's all-in threshold; 0 = off), `runout` (`RunoutSizes`: menus by
runout card and line, GTO Wizard's per-runout sizes; empty = `sizes` everywhere; docs/reference/solver.md "Postflop
trees: menus by runout and line"), `cap` (bets + raises per street), `allin_threshold`, `caps` (below) and
`chip_unit` (bet totals are rounded to multiples of it; default 1 = whole chips as Pio; 0.01 for exact sizes in small
pots, e.g. 75 % of 10 = 7.5; a fractional size's path token has two decimals, `b7.50`).

## Threads and determinism

All walks use rayon's current pool (all cores by default; `ThreadPoolBuilder::install` or `RAYON_NUM_THREADS` to
limit). Every parallel split writes per-child results and sums them in child order, so every solver (fast DCFR,
`iterate_reference`, `ev` / `exploitability` / `player_results`, and theta-pio's Pio walks) gives the same bits on any
thread count (test `results_do_not_depend_on_the_thread_count`; the Pio walks' twin is in theta-pio). DCFR discounts
use `t * sqrt(t)` and `x * x` instead of `powf`, so they are identical on every platform.

## The fast DCFR

- Discounted CFR (Brown & Sandholm 2019): positive regrets x `t^1.5 / (t^1.5 + 1)`, negative x 0.5, strategy sum x
  `((t-1)/t)^2` plus the current strategy weighted by the player's own reach. OOP is updated, then IP, each
  iteration (alternating updates). Same algorithm as `iterate_reference` (tests: `fast_iterations_track_the_reference`).
- Counterfactual values are f32; terminal sums, chance sums and exploitability totals are f64.
- Showdown: per river board a strength-sorted list of `ShowItem {strength, index, cards}` with sentinels at both
  ends; one ascending sweep over the opponent's hands gives, per hand, the reach it beats, ties and loses to, with card
  removal through 52 per-card sums. Fold: one pass, its sums in four banks (hand `j` into bank `j % 4`, so hands that
  share a card do not wait on each other: 30 % faster). Zero-reach opponent hands are skipped; a subtree where the
  opponent's reach is all zero is not walked. At the traverser's own decision a fold child and a call (showdown) child
  see the same opponent reach, so one sweep gives both rows. Every terminal sum and the payoff arithmetic stay in f64
  until the final value (rounding the win / tie sums to f32 first lost the difference of nearly equal masses: GTOpen
  PR #219's cases, tests `fold_keeps_a_tiny_compatible_mass`, `showdown_keeps_tiny_and_balanced_masses`).
  Terminals were 67 % of the K72r solve's CPU time; these changes took it 15 % lower (`results/pf_perf_2026-12-15`).
- River subtrees are walked in phases (`src/river.rs`, 2026-12-23): every decision's strategy and reaches on the way down,
  then the subtree's terminals, then values and updates on the way up. A river has one showdown table, so its showdowns
  (and its folds) are swept four at a time (on arm64 eight, when at least six wait), one per SIMD lane (`src/lanes.rs`), each lane with the single sweep's sums in
  its order: the same bits (`river::tests`). DCFR, the variants without predictions or pruning and the best responses
  take it; bunching weights and `set_split_below(6)` go node by node, and so does a subtree of more than 256 action rows
  until its children are smaller (the scratch stays at a few MB per thread). **Switch:** `kernel::phases`, on by default
  (on Apple silicon since 2026-12-24: an M3 Pro is faster with the phases on every spot measured); `THETA_RIVER_PHASES=1` / `0` (or
  `kernel::set_phases`) turns the phases, 2-way and 3-way, on or off for the process. The answers do not depend on it
  (`tests/river_phases.rs`). Measured in `results/cpu_speed_2026-12-23` (x86) and `results/cpu_speed_arm64_2026-12-24`.
- Checks against an exact answer: `tests/oracle.rs` solves a polar river game as a matrix game by linear
  programming and checks every CFR variant's frequencies, per-hand EVs, value and exploitability against it;
  `tests/iso_paired.rs` pins the suit symmetries of paired and trips boards (GTOpen PR #213's question: theta already
  had them).
- Threads: every node before the river splits its children over rayon's pool (all cores by default; set the pool
  size with `rayon::ThreadPoolBuilder` / `RAYON_NUM_THREADS`). Children write disjoint rows of one buffer and are
  summed in order, so results do not depend on the thread count. Scratch vectors come from a per-thread pool, one
  free list per power-of-two size class (2026-12-18: with one list for all sizes a decision's row took a chance node's
  `cards x hands` vector and kept it, so every pooled vector grew to the largest size). Callers that iterate in chunks
  should keep one rayon pool for the whole solve (theta's API does since 2026-12-18): a new pool per chunk starts
  fresh threads whose scratch and allocator heaps warm up again while the old ones wind down (a GTO Wizard turn in
  compact peaked at 168 MB instead of 67 MB; `results/arena_storage_2026-12-18`).
- Exploitability: `exploitability_fast()` (best responses on the same walk) equals `exploitability()` (f64 walk)
  to about 1e-6 of the pot and is 3-8x faster; it is what solve loops should poll.

## Kernel options: CFR variants and pruning

`Game::set_cfr_variant(CfrVariant)`, `set_pruning(Option<Pruning>)` (or `set_kernel_options(KernelOptions { variant,
prune })`, read back with `kernel_options()`) make `iterate()` use them; `kernel_stats()` counts pruned actions and
`kernel_extra_bytes()` the predictions' memory. `Game::iterate_with(&mut Kernel)` does the same with a caller-held
`kernel::Kernel`. To solve to a target (exact best response, never pruned), give the game to the solve loop (`run`, below). `KernelOptions::default()` (DCFR, no
pruning) is the plain DCFR kernel, same bits (tests `generic_walk_with_dcfr_is_iterate`,
`game_options_drive_iterate`). The GPU (`gpu`) runs the default options, `dcfr-g3` / `dcfr-g4` and DCFR+ for the last iterate (below) and
refuses the others; the Pio walks run their own algorithms and ignore these options. Keep one `Kernel` per game for the
whole solve (the predictive variants keep their predictions in it: one more f32 per regret entry,
`Kernel::extra_bytes`). Everything else works with every option: isomorphic trees, 16-bit storage, rake, ICM and
terminal tables, bunching, locks (a locked node is never pruned). Measured in `results/kernel_2026-12-14.md`
(`examples/kernel_bench.rs`); theta-check takes `THETA_CHECK_VARIANT=<name>` and `THETA_CHECK_PRUNE=1`.

- `CfrVariant` (`CfrVariant::parse`: `dcfr`, `dcfr-g3`, `dcfr-g4`, `dcfr-pf`, `linear`, `dcfr+`, `pcfr+`, `pdcfr+`):
  - `dcfr` (default): alpha 1.5, negative regrets x 0.5, gamma 2.
  - `dcfr-g3`, `dcfr-g4` (`results/averaging_weight_fast_2026-12-24`): `dcfr` with gamma 3 or 4, in the
    same loop. `CfrVariant::automatic` is what `postflop_solve` runs when the call names none: `dcfr-g4` for a start on
    the turn, or on a flop with an SPR of 1 or more (effective stack / pot at the root,
    `results/averaging_flop_check_2026-12-24`), else `dcfr`. A `Game` built directly (Play, the leaf-net data, theta-check) runs `dcfr` unless told. `Game::averaging` is the exponent the strategy sums were built with (also in a save): sums never go on
    under another one, the averages start again instead (`averaging.rs`).
  - `dcfr-pf`: postflop-solver's schedule (gamma 3, the strategy sum restarted at its iterations 1, 4, 16, 64, ...):
    8-12 % fewer iterations to 0.3 % pot on the river, turn and rainbow flop, but slower below ~0.1 % (turn to
    0.05 %: 375 vs 320 iterations) and it stalls on the polarised river toy (never 0.01 %). An option for quick
    solves, not the default.
  - `linear` (linear CFR), `dcfr+` (DCFR+, regrets clipped at 0, gamma 4): no better than DCFR at 0.3-0.5 %
    (`dcfr+` about equal at 0.05 %).
  - `pcfr+` (predictive CFR+), `pdcfr+` (predictive DCFR+, alpha 2.3, gamma 5): about twice DCFR's iterations on
    every real spot (as the 3-player mode, then theta-multiway, found); excellent only on tiny toys (polarised river: 25 vs 2615 iterations
    to 0.01 %).
  - Experiment E2 (`results/experiments_2026-12-14.md`): `sapcfr+` / `apcfr+` (PCFR+ with an asymmetric step on the
    prediction: fixed 1/3, or adaptive per hand, Meng et al. 2025), `apdcfr+` (their DCFR form, appendix C) and
    `sapdcfr+` (`pdcfr+` with the 1/3 step): 30-40 % fewer iterations than `pcfr+` / `pdcfr+`, still more than
    `dcfr` on every real spot. `iro-prm+` / `ireg-prm+` (scale-invariant predictive RM+, `walk_si`): converge in
    their last iterate on small spots, slower everywhere else; `ireg-prm+` (extra-gradient prediction, two value
    passes in one walk) does not converge on turns. All options, none the default.
- `KernelOptions::last_iterate` (experiment E3): no strategy sums (half the solver state; `tree::build_without_sums`
  builds without them); every reader uses the regret match of the regrets, `Game::park_last_iterate` moves them
  into the sums slot for the `strat_sum` readers (UPI, saves) and `iterate` moves them back. Best with `dcfr+`.
- `run` (2026-12-28): the one solve-and-stop loop. A `run::Solve` says how to iterate and how to measure (any engine, device and
  number of players), `run::Limits` when to stop and when to check, `run::solve` runs it: the app's 2-way
  solves (theta-study `spots/solving.rs`), `multiway::run` (CPU and GPU), `realize3` and Play's (theta-play `solve`) go through it.
  `realize` has its own.
- `convergence` (2026-12-18): the spike guard of the last-iterate modes. `Monitor` classifies each exploitability
  check (at target / converging / plateau / spike: robust statistics on log exploitability against log iteration,
  Theil–Sen trend, MAD spread, modified z-score, plus a 2x relative and an absolute rise over the recent best);
  `Guard` is the stop paths' policy (a limit in a spike: grace of `grace` x the limit, checks twice as close, stop
  back in band; still spiking: `AccuracyWarning`). The solve loop takes its settings
  (`run::Limits::guard`), `multiway::run::run` in `Plan::guard`. Tests on synthetic and real
  check histories (`tests/convergence_histories.rs`, `tests/spike_guard.rs`).
- `Pruning { threshold, unreached, revisit, warmup }` (regret-based pruning, Brown & Sandholm; the Libratus /
  Pluribus practice): at the traverser's decisions, an action no hand plays (regret-matched probability 0, regret
  at most `-threshold x` the hand's best) is not walked; with `unreached` (default) hands of ours that do not reach
  the node are ignored by that test (their value there is estimated from the walked actions and their regrets are
  frozen for the iteration). Every `revisit`-th iteration (default 10) walks everything, nothing is pruned before
  `warmup` (10). Only the update walk prunes: exploitability, EVs and every reader walk the whole tree, so a target
  a solve reports is met by the average strategy. Deterministic (same bits on any thread count, test
  `variants_converge_and_pruning_is_deterministic`). Measured: 8-16 % fewer terminal evaluations per iteration on
  the turn, iterations to 0.3 % within +-5 %; slower convergence below 0.1 % (river to 0.05 %: 290 vs 165
  iterations; `revisit: 5` 195). An option, off by default.
- Rejected (measured, `results/kernel_2026-12-14.md`): hand-written NEON for regret matching and the regret /
  strategy-sum updates (`src/simd.rs`, within +-5 % of the auto-vectorised loops: kept only as the benchmark and its
  bit-identity test; the AVX2 versions compile and fall back to scalar where AVX2 is missing, not measured on an x86
  machine); regret matching is now the two-pass form (`simd::regret_match_fused`, same bits, 1-5 % faster). f16
  storage (half-precision regrets and sums with a scale per node, emulated by `Game::emulate_f16_storage`): same
  2 bytes as the 16-bit storage, equal at 0.3 % pot and slightly closer to f32 below 0.1 %; no memory gain, so not
  built.
- Stochastic rounding of the 16-bit storage: **the strategy sums by default since 2026-12-20** (with sums rounded to
  nearest a 16-bit solve stalled at 0.3-0.65 % of the pot: results/storage_compare_2026-12-20,
  results/sr16_default_2026-12-20); `THETA_STOCHASTIC_ROUNDING=0` (or `tree::set_stochastic_rounding(false)`) turns it
  off, `=1` (`tree::set_stochastic_rounding(true)`) rounds the regrets too.
  Each stored value is rounded up or down at random (reproducibly: a hash of the entry and its row) instead of to
  the nearest step. Round-to-nearest stalls near 0.05 % of the pot and then diverges on a turn
  spot (0.13 % at 600 iterations); stochastic follows f32 to 0.01 %, for about +30 % time per iteration
  (`results/stochastic_rounding_2026-12-14/README.md`, `examples/stochastic_eval.rs`). Recommended for 16-bit
  solves aimed below ~0.1 % of the pot.
- RNR ("trust the read", `Game::set_trust`, `src/rnr.rs`, `src/rnr_walk.rs`), the exploit view
  (`Game::node_best_response`), WHY (`Game::why`, `src/why.rs`) and incentives in the fast DCFR (`Game::set_incentives`,
  Pio's semantics: value + incentive x matchup in the regret update; used by theta-api's least-exploitable frequency
  locks): docs/USAGE.md §9 "Exploit tools".

## Suit isomorphism

The board's suit classes and combo maps (`iso`), the cards, ranges and the evaluator (`cards`, `range`, `eval`) are
theta-cards' since refactor phase 1, re-exported under these module names (Pio's river showdown order on top of
`eval` is theta-pio's `river_order` since phase 3).

**Isomorphic build** (`Game::with_options(cfg, ranges, BuildOptions::default())`, the default for new code;
`BuildOptions { compressed, isomorphic }`): at a turn or river deal, a card whose suit is interchangeable with a lower
suit (same board ranks in both suits, both ranges symmetric under the swap) is not built at all
(`ChanceNode::mirrors`: the card, its representative child, the suit pair; postflop-solver's scheme). Its values
are the representative's with the hands' suits swapped, so results are those of the full tree. Memory and time:
monotone flop ~3.4x smaller, two-tone ~1.6x, rainbow the same (`results/engine2_2026-12-14.md`: Ks7s2s 1.24 GB ->
0.37 GB peak, Ks7s2h 1.24 -> 0.77 GB, same exploitability to 4 decimals).

- Everything on `Game` works on it: `iterate` and the `*_fast` readers, and the f64 readers (`ev`, `hand_evs`,
  `exploitability`, `player_results`, `results_line`, `node_ev_weight`) walk the mirrors too. `node_hand_evs(path)`
  accepts any card: a left-out card is answered from its twin. `tree::find(path)` through a left-out card is an
  error naming the card that stands for it.
- **Mirror-aware node readers** (what theta-api's `postflop_node` uses, so a solved spot stays reduced while it is
  queried): `walk_path(path) -> PathNode { node, reach, board, perm, map }` follows any path, a left-out card through
  its twin (reaches in the game's hand order, the board as the path deals it, `perm` the hand relabelling into the
  twin's frame); on it `children_at` (a deal lists every card, left-out ones included, in card order),
  `describe_at`, `strategy_at` (average strategy, the game's hand order), `node_ev_weight_at` (UPI `calc_ev`'s chip
  EV and matchups) and `node_hand_evs` (payoff units). Test: theta-api's `isomorphic_*` tests compare them with the
  same solve expanded (1e-6) and with a full-tree solve.
- `expand_isomorphic()` builds the full tree and fills the left-out runouts from their twins (hands permuted), so
  every node holds its strategy (the full tree's memory). theta-pio's Pio walks, `iterate_reference` and
  `install_exploitative` call it first. It is a new tree: `tree_stamp()` changes (state kept beside the tree by
  `ActionNode::id`, as theta-pio's, belongs to one stamp). `lock_strategy` keeps the reduced tree when the lock keeps the suit symmetry: no chance node on its
  path has a card standing for others (or is one), and the locked rows (and mask) of hands that differ by a suit swap
  used below the node agree within 1e-5 (e.g. a class-level lock at a flop decision); otherwise it expands first. It
  also turns `set_fast_isomorphism` off. `unlock_strategy` never expands.
  `is_isomorphic()` says whether the tree is still reduced.
- `Game::new` keeps building the full tree. theta-pio builds the full tree too unless
  `Session::set_isomorphic_build(true)` (theta-api's fast-kernel spots); a UPI command that reads or changes nodes
  expands a reduced tree first.
- Tests: `isomorphic_build_matches_the_full_tree` (two-tone, monotone, 16-bit, turn root: exploitability, EVs,
  `results_line`, node EVs under a left-out card, and the expanded tree's strategies agree with the full solve),
  `isomorphic_build_with_rake_icm_and_asymmetric_ranges` (rake, ICM, a range that breaks one suit symmetry, a lock
  mid-solve), `isomorphic_count_matches_the_built_tree`; theta-check builds isomorphic (PASS on all spots, new `flop_mono`).

**Skipping on a full tree** (`set_fast_isomorphism(true)`, older, off by default): the same scheme on a full tree:
mirrored cards are not walked but their subtrees are kept (memory unchanged) and go stale; `sync_isomorphic()`
copies every walked runout into its twins. `ev`, `hand_evs`, `exploitability` and the `*_fast` readers are correct
without the sync; anything reading `strat_sum` / `regrets` of a node under a turn or river card needs it first.
Test `fast_isomorphism_matches_the_full_walk`.

## Memory and storage layout

Regrets and strategy sums: 2 x 4 bytes per (decision node, action, hand). `storage_bytes()` reports them. Other
storages, each chosen for a whole build by a closure around it (a UPI `build_tree`): `tree::build_16bit` (i16 regrets
and u16 sums, 4 bytes per entry), `tree::build_without_sums` (f32 regrets only, the last iterate), `tree::build_compact`
(no sums, 8-bit river regrets). theta-study's `spots::storage` picks one for `postflop_solve` (`storage: "auto"`).

**The compact storage's river** (2026-12-19, `results/compact_river_2026-12-19`), where nearly all of a flop tree's
entries are. Two memory levers (`tree::CompactLevers`: `trim` and `share`, below), off by default: both cost time per
iteration (quiet A/B: about 5-7 % and 2-4 % on flops), so a build gets them only through `tree::build_compact_with`
(or `Builder::levers`), and theta-study's `postflop_solve` asks for them only when the compact estimate does not fit
its memory limit without them (`spots::storage::choose_levers`; the estimate per set:
`Estimate::bytes_compact_levers`, `estimate::Storage::Compact(levers)`). `Game::compact_levers` reads a built tree's.
A save holds full rows, so it installs across levers (test `rivers::tests::saves_load_across_the_levers`).
- *Rows without the hands the board blocks* (`tree::Live`): a river decision's 8-bit row keeps only the hands that
  hold neither the turn nor the river card (about 8 % of a flop range's hands are left out: they never reach the
  decision). `Packed` spreads and gathers (`Live::decode_spread`, `Live::gather`: runs between left-out hands moved as
  fixed blocks of 8, results/cpu_speed_2026-12-20), so every reader and kernel still sees full `actions x hands` rows, a
  left-out hand's regrets 0 (its values are computed and dropped, as before their regrets were kept without effect).
  The encoding works on the kept row (its maximum, seed and per-hand guard), so a turn or flop solve's numbers are
  the old ones within the 8-bit code's rounding, not bit for bit (a river root, which blocks nothing, is bit for
  bit). The GPU reads the same rows through a per-board hand table (`ltab`).
- *One river subtree shape per river deal* (`rivers.rs`): under a turn line every river card's subtree is the same
  tree, so a compact build keeps it once (`rivers::Shape`: nodes without rows, decisions numbered from 0) and per card
  only its rows (one row of the 8-bit arena, depth-first: the unshared tree's layout), its scales, its showdown table
  and its `Live` hands (`rivers::Run`). A walk gets each card's subtree as an ordinary subtree built for the visit
  (`ChanceNode::par_children` / `par_children_mut` / `children_iter`: the shape with the card's rows copied into an
  arena of its own, copied back after a walk that changes them), so every walk does what it does on the unshared
  tree in the same order: the same bits (test `rivers::tests::shared_rivers_give_the_unshared_bits`). `ChanceNode`'s
  `children()` panics on a shared deal, so no reader can skip one; what needs the nodes themselves (UPI commands,
  locks, path readers, the GPU's flattening, isomorphic expansion, `set_compression`, warm start) builds the subtrees
  for good first (`Game::unshare_rivers`, or `Game::unshare_along(path)` for the deals a path goes through; theta-api's
  node readers do the latter). `Builder::share_rivers(false)` builds a compact tree unshared.
- Without the levers the river rows hold every hand (`TreeCount::river_words_full`) and every river decision its own
  nodes and 8-bit body (the layout before 2026-12-19, the fastest).
- On the GTO Wizard-exact Ks7d2c flop the compact estimate went from 11.33 GB to 9.17 GB (rows 9.73 -> 8.96 GB,
  node metadata 1.51 -> 0.12 GB).

**Layout** (`src/arena.rs`, stream W31, `results/layout_2026-12-15`). They live in one arena per tree, not in a heap
vector per decision: `Builder::build` counts the tree first (`Builder::count`, exact) and allocates two blocks, one of
regrets and one of strategy sums (with 16-bit storage an `i16` and a `u16` block), then hands each decision its rows in
depth-first pre-order as it builds: a decision's row comes right before its subtree's, a rayon task walking one
subtree streams one contiguous region, and a decision's regret row and sum row sit at the same offset of their two
blocks. Within a row the numbers are action-major (`actions x hands` of the acting player), as before. A row is an
`arena::Row<T>`: a slice handle that derefs to `[T]` and keeps its block alive, so every reader and walk works on
`&[f32]` / `&mut [f32]` unchanged and the arithmetic order (hence every bit of a solve) is the same. A block of 1 MiB
or more is mapped from the OS (`mmap` on Unix, the system heap elsewhere) and returned to it when the tree is
dropped: zero pages, untouched until used, page-aligned whole pages (the GPU wraps them). Not the allocator, because
allocators keep a freed large block for reuse, and the next tree's arena, of another size, cannot reuse it: a 13-flop
report then held every freed arena too (peak 1.49 GB with mimalloc, 2.8 GB with macOS's malloc, vs 1.21 GB with
per-node vectors and 1.15 GB mapped; `results/layout_2026-12-15`). Smaller blocks come from the global allocator.
Everything that
replaces storage keeps the layout: `set_compression` both ways, `expand_isomorphic` (copies into the full tree's own
rows), `.theta` installs (`save::install` writes into the built rows), the low-memory mode's sums (freed as a block,
reallocated as one arena). `Row::assign` copies in place when the length matches; a row of another length (rare: a
hand-built node, a format conversion) gets a block of its own. Portable: the only platform code is the `mmap` /
`munmap` pair (`libc`, every Unix), with the system heap on Windows; no allocator assumptions.
Test: `arena::tests::a_built_tree_is_one_arena_in_depth_first_order` (every build option, after expansion and
compression), `a_loaded_game_keeps_its_arena_and_bits`.

**Node metadata** (`arena::NodeArena`, stream W33, `results/memory2_2026-12-15`). The nodes themselves are in one more
arena per tree: decision and chance bodies, child lists (the `Node` values), action lists and a chance node's cards
and mirrors, in one allocation sized from the builder's exact count (`TreeCount::meta_bytes`) and mapped from the OS
like the row arenas. Filled in depth-first order: a decision's body, its actions, its children's slots, then each
child's subtree; so a subtree is one contiguous stretch, as in the row arenas. `Node::Action` / `Node::Chance` hold an
`arena::NodeBox` (owns its value like a `Box`, derefs to it), `children` / `cards` / `mirrors` are
`arena::Seq` (owns its values like a `Vec`, derefs to a slice; `From<Vec<T>>`, `collect`, `clone`, `to_vec`,
`truncate` work, outside an arena in a chunk of its own), a decision's `actions` an `arena::SharedSeq` (2026-12-18:
an `Arc<[Action]>`, immutable, one list per distinct menu of the tree on the heap, held by every decision offering
that menu; derefs to a slice, `From<Vec<Action>>`, `collect`; `clone` is another handle to the same list), a node's
`board` is an inline `tree::Board` (up to five cards, derefs to `[Card]`). `Row` and `Seq` are 16 bytes each (and
`SharedSeq`, a fat pointer): the block or chunk they keep alive, a 32-bit offset and a 32-bit length (so a row block holds at most 2^32 entries,
`arena::MAX_BLOCK`, and a metadata chunk 4 GB, `arena::MAX_CHUNK`; a larger arena takes further blocks, each the rest
of the exact count; `results/arena_storage_2026-12-18`). Readers keep their code; the one difference from `Box` is that two fields of a node cannot
be borrowed apart through the box (`let a = &mut **a;` first). `ActionNode::id` numbers decisions depth-first (0 at
the root), a key for state kept beside the tree (theta-pio's Pio state, with `Game::tree_stamp`). A decision's rare
settings (strategy lock, frozen hands, incentives) are one pointer, `ActionNode::extra` (`None` on almost every
decision; read with `strategy_lock()`, `frozen()`, `incentives()`). A compressed decision's 16-bit storage body
(`Packed`: the two rows' handles and scales) sits in the node arena right after the decision's body (refactor phase
3; it was a heap block per decision). `ActionNode` 240 -> 168 -> 136 bytes (2026-12-18), `Packed` 56 -> 40 (48 since 2026-12-19: the compact river's `Live`). Tests:
`arena::tests::node_lists_and_boxes_own_their_values`, `shared_lists_are_read_through_every_handle`,
`an_arena_past_one_block_takes_the_rest_in_further_blocks`, `a_built_tree_is_one_arena_in_depth_first_order` (the
metadata is one chunk in depth-first order with ids 0, 1, 2, ..., every decision with an equal menu holding the same
list), `estimate::tests::*` (the count's `meta_bytes` equals the built tree's; the memory model's rows and
metadata match a built tree in every storage).

**The Pio boundary.** The Pio compatibility layer (theta-pio: UPI commands, `.cfr` read and write, the Pio walks)
reads and writes a decision's numbers through the same row, whose action-major shape is Pio's per-node layout, so
nothing is materialised or translated in memory and its output is byte-identical (golden test
`crates/theta-pio/tests/golden.rs`: fixed UPI scripts under all five algorithms, compared byte for byte with the
output recorded before the arena). Pio's own per-decision state (combo-lock bytes, the v4 walks' rows) and its node
flags are theta-pio's, kept beside the tree (refactor phase 3).

`BuildOptions::compressed` (or `set_compression(true)` on a built game) stores them as i16 / u16 with one scale per node
(postflop-solver's scheme): half the storage, convergence unchanged within noise (test
`compressed_storage_converges_like_f32`), same speed. Build compressed from the start: converting a built game
touches the f32 arenas first, so its peak is higher. While compressed, only `iterate`
and the `*_fast` readers work; call `set_compression(false)` before reading `strat_sum` / `regrets`, `ev`,
`hand_evs` or running a Pio walk (`ev`, `hand_evs` and `exploitability` answer on the fast walk while compressed).
On top come the nodes: `Node` is 40 bytes, `ActionNode` 136 (168 before 2026-12-18), `ChanceNode` 80 (88; 64 from
2026-12-18 to 2026-12-19, before its shared-rivers handle), `Packed` 48 (40 before the compact river's `Live` handle), an action 16
(once per distinct menu since 2026-12-18, on the heap), the rest in the node arena; K72r's node metadata is 133.0 MB
since then.
The K72r benchmark tree (1.58 M nodes, 550 M entries), measured with `examples/pf_mem.rs` (2026-12-15): 558,024
decisions, 3,000 chance nodes, 1,020,876 terminals; regrets and strategy sums 4,196 MB in one block each (before
the row arenas the allocator held 4,612 MB for them: +9.9 %, one block per vector rounded to its size class); node
metadata 172.1 MB in one chunk (bodies 89.7, children 60.3, actions 21.9, chance cards 0.1), where the per-node boxes
and vectors held 241.5 MB in 2.2 M allocations (bodies 136.6, children 62.2, actions 34.1, boards 8.6). Building the
tree alone: 0.29 -> 0.17 s, peak RSS 275 -> 200 MB. Peak RSS of the K72r solve: 4.65 GB (4.73 GB with per-node
metadata, 5.43 GB before the row arenas).

## Warm start from a coarse solve

`warm::transfer(&mut coarse, &mut fine, &WarmOptions)` maps a solved coarse game (the same board, pot, stack and
ranges; fewer bet sizes, e.g. `warm::coarse_config(&cfg, 1)`: each bet, raise and donk menu cut to its middle size,
all-ins kept) onto a fresh fine game, which is then solved as usual: its exploitability is measured on it, so only
iterations are saved. The two trees are walked together: fold / check / call map to themselves, a bet or raise to the
nearest coarse size (share of the pot, of the pot after the call for a raise, on a log scale; a sized bet to a sized
coarse bet when there is one, an all-in to the all-in), chance nodes by card; an action with no counterpart and its
subtree start cold. `Method::Regrets` (the default) copies the coarse regrets (each mapped action the whole row;
`split: true` shares it between the actions mapped to one coarse action), scaled by `weight` (0.3), without the
strategy sums (`sums`), and starts the fine game's DCFR clock at `weight` x the coarse iterations. `Method::Strategy` is
Brown & Sandholm's strategy-based warm start (one iteration of the fine game's kernel from the mapped answer, weighted
as `equivalent` iterations). Every storage on either side (f32, 16-bit, low-memory, compact), isomorphic or full trees
(a reduced coarse game is expanded for a full fine one), CPU and GPU (the GPU starts from the game's regrets).

**Not used by any solve** (results/warm_start_2026-12-18, the ROADMAP's goal of 1.5-2x fewer iterations not met):
through `postflop_solve` (a `warm_start` argument, measured and kept out: the patch is in the results folder) it took
0.88x the time on a 16-bit multi-size flop, 1.23x on a compact one and 0.72-1.26x on GTO Wizard turns (median 1.03x),
where DCFR's own non-monotone convergence moves iterations-to-target as much. A mapped start is 25-30 % of the pot exploitable
(each new size's subtree is another size's), which DCFR fixes about as fast from scratch; `Method::Strategy` was worse.
It stays for the tree edits of docs/ROADMAP.md and further warm-start experiments. `examples/warm_bench.rs` runs the
engine alone; `tests/warm_start.rs`: identity transfer in every storage, the share rule, storage pairs, refusals, the
GPU continuing a warm start as the CPU does, and the differential check against a cold solve (both reach the target,
game values within the two exploitabilities, root frequencies within 5 points).

## Estimating before solving

`estimate::estimate(&cfg, [&oop, &ip], threads, target_pct) -> Estimate` counts the tree without building it
(`Builder::count`, exact: test `count_matches_the_built_tree`) and returns `count` (nodes per street, chance, fold,
showdown, regret entries), `hands`, `bytes_uncompressed` / `bytes_compressed` (peak resident, full tree as
`Game::new` builds it), `count_isomorphic`, `bytes_isomorphic` / `bytes_isomorphic_compressed` and
`seconds_per_iteration_isomorphic` (the isomorphic build; `Builder::isomorphic(sym).count()`, exact: test
`isomorphic_count_matches_the_built_tree`; measured peaks 0.37 / 0.77 GB vs 0.35 / 0.72 GB estimated),
`seconds_per_iteration`, `iterations`, `seconds`, and `ram_bytes` / `fits_*` (80 % of physical memory; macOS and
Linux). Model (calibrated on the M3 Pro, `src/estimate.rs`):

- memory (`estimate::memory`, by part, 2026-12-18) = the storage's rows (exact: f32 8 bytes per regret entry, 4
  without sums or in 16 bits, compact 4 per flop / turn entry and 1 per river entry (with the trim lever only those the board does not block,
  `TreeCount::river_words`, else `river_words_full`) + the node metadata (exact: `TreeCount::meta_bytes` and the
  16-bit or compact river `Packed` bodies; with the share lever `TreeCount::meta_compact`, the shared river subtrees'
  layout; `TreeCount::compact_parts`) + one showdown table per river board + 2 KB per
  solving thread and hand of the larger range (256 bytes on a river) + 13 MB (23 MB for a tree that deals cards) + 2
  bytes per node. Measured on GTO Wizard's 40bb BTN vs BB river, turn and flops in all four storages and 1 to 11
  threads (results/arena_storage_2026-12-18): within 2 % of the peak RSS of every turn and flop. The model before
  (150 bytes per node, 190 with 16-bit storage, + 8 MB, fitted on one K72r flop) overstated big trees (2.18 GB of the
  GTO Wizard-exact flop's 13.9 GB compact estimate for what is about 70 MB) and understated small ones (a GTO Wizard
  turn in compact: 42 MB estimated, 168 MB measured, most of it the solve's thread pools started afresh for every
  chunk of iterations and the scratch pools' growth, both fixed the same day). `Estimate` also has
  `bytes_low_memory` / `bytes_isomorphic_low_memory` (f32 regrets, no sums);
- time per iteration = 3.0 ns x (regret entries + terminals x hands of both players) / speed-up, speed-up
  `1 + (threads - 1) x 0.5 x units / (units + 2e7)` (~6x on 11 cores for a flop tree);
- iterations to `target_pct` = 240 (flop), 120 (turn), 80 (river) x 0.3 / `target_pct` (theta-check spots).

Expect about +-50 % on time (machine load dominates); memory within ~10 %.

## GPU (Metal)

Feature `gpu` (off by default; macOS only: `objc2-metal`, so Linux and Windows builds never see it), module `gpu`:
`GpuSolver::new(&mut game)` flattens a game breadth-first into shared (unified-memory) Metal buffers; the regret and
strategy-sum buffers are the game's own arenas, wrapped without a copy (`newBufferWithBytesNoCopy`; each decision's
offset is its row's offset in the arena) whenever every row is in one page-aligned block per arena, the case after any
build (`is_shared()`; else, e.g. a tree under 16 KiB, they are copied as before: `new_with_copies` forces that, and
gives the same bits, test `shared_arenas_match_copies_bit_for_bit`). `iterate(n)` runs n DCFR iterations in one
command buffer (regret matching, reaches down one dispatch per depth, terminal values, values and regret /
strategy-sum update up one dispatch per depth; the same algorithm as `Game::iterate`, f32 throughout);
`sync_strategy_sums(&mut game)` makes the strategy sums and iteration count the game's (a no-op copy when shared),
`write_back` the regrets too, and `finish(self, &mut game)` releases the GPU's working buffers first. Shared buffers
mean the GPU writes the game while it iterates: theta-api runs `iterate` under the game's lock.

Supported: chip EV with rake, payoff tables (`set_icm`, `set_utility`, `set_terminal_values`: ICM, bounties; the
per-terminal win / lose / split values enter the terminal coefficients exactly as in fast.rs), exact bunching
(`BunchingMethod::Exact`: kernel `term_bx`, a dense matrix-vector product per terminal over the board's pair
weights), and the last-iterate mode (2026-12-18, `results/gpu_compact_2026-12-18/README.md`): a game with
`KernelOptions { variant: DcfrPlus, prune: None, last_iterate: true }` (low memory, `tree::build_without_sums`) or in
the compact storage (`tree::build_compact`) runs DCFR+ without sums (`is_last_iterate()`): kernels `rm_li`, `up_li`
(f32 rows: `max(R * alpha + (c - v), 0)`) and `up8` (a threadgroup per 8-bit river decision: values, then the row
encoded as `fp8::encode_words` does, bit for bit: test `gpu_encoder_matches_the_cpu_bit_for_bit`), in a library
compiled with fast math off. The f32 regret arena and the 8-bit word arena are wrapped in place like the sums; each
8-bit row's scale lives in its node, so the GPU keeps them in a buffer and `sync_strategy_sums` writes them into the
nodes (and the rows it holds copies of). A parked game (`park_last_iterate`) iterates on: parking moves rows, not
numbers. Every update (DCFR and DCFR+) skips the traverser's decisions below a node no opponent hand reaches, as the
CPU's walk returns there (`down` stamps the reached nodes each pass). Not supported (an error, the caller stays on
the CPU): locks in 16-bit storage or on the compact storage's 8-bit rows (node locks run otherwise, 2026-12-21), separable bunching, 16-bit storage (the subtree kernel runs it), other CFR variants, pruning. Memory beyond the game:
`estimate::gpu_working_bytes` (an upper bound, test `gpu_working_bytes_bound_the_solver`).
An isomorphic game is expanded first. Memory: besides the game, the GPU keeps the current strategy (4 bytes per
entry; 12 with copied regrets and sums), reaches and a value row per node: the small flop of `gpu_bench` peaks at
1.03 GB with shared arenas vs 2.05 GB copied, the same speed within 1 % (93.4 vs 92.5 ms per iteration; `results/layout_2026-12-15`).

Measured (`cargo run --release -p theta-postflop --features gpu --example gpu_bench -- river|turn|flop N
plain|icm|exact`, M3 Pro, 11 CPU threads, medians of 3; `results/finish_2026-12-14.md`): exact bunching **8.3x**
faster on the river (0.43 vs 3.55 ms per iteration) and **4.7x** on the turn (24 vs 112 ms); chip EV and ICM are not
faster on an idle machine (river 0.15 vs 0.08 ms, turn 3.9 vs 3.1-3.7 ms, small flop 94 vs 83 ms), only when the CPU
is busy with other work (turn 7-21 ms loaded, `results/engine2_2026-12-14.md`). theta-api's `postflop_solve` uses
it with `device: "gpu"` (any supported tree) or `"auto"` (exact bunching only). theta-check with `THETA_CHECK_GPU=1`
(`--features gpu`) PASSes river_polar, river_srp and turn_srp against postflop-solver. Tests (`cargo test --release
-p theta-postflop --features gpu --lib gpu`): `gpu_matches_the_cpu_kernel` (chip EV with rake, three terminal
kernels), `gpu_matches_the_cpu_kernel_under_icm` and `gpu_matches_the_cpu_kernel_with_exact_bunching` (river and
turn: exploitability or per-player gains, game values and every hand's EV at the root);
`gpu_low_memory_matches_the_cpu_kernel` and `gpu_compact_matches_the_cpu_kernel` (river and turn: invariants, EVs
within the epsilon-equilibrium bound, exploitability, action frequencies against the CPU's own rounding noise),
`gpu_last_iterate_shared_matches_copies_bit_for_bit`. Measured for the last-iterate mode (`gpu_bench ... li|compact`):
exact bunching 4.7-7.6x per iteration, chip EV and ICM 0.5-0.97x.

**The subtree-major kernel and the routing** (merged 2026-12-19; results/gpu_subtree_2026-12-18/README.md and
`merge/`). Module `gpu_subtree`: `SubtreeSolver::new(&mut game)` (or `with_options(game, share, units)`: copies
instead of the arenas, a fixed unit target) has the same interface as `GpuSolver` (`iterate`, `sync_strategy_sums`,
`write_back`, `finish`, `bytes`, `is_shared`, `is_last_iterate`; plus `cut()` / `units()` / `threads()`). The pre-order
tree is cut into units of about equal terminal work (`best_cut`); one pass per traverser is a dispatch with one
threadgroup per unit (the unit root's reaches from the ranges along the path, then a depth-first walk as `fast::walk`,
the terminal sweep in threadgroup memory, each hand's rows in its thread's registers) and one over the top nodes.
f32 storage with sums (DCFR) or without (DCFR+ last iterate), chip EV with rake, payoff tables (`gpu::terminal_coefs`,
shared with `GpuSolver`), chance nodes; it refuses exact bunching, the compact storage (8-bit rows, so also the shared
river subtrees and trimmed rows of `THETA_COMPACT_LEVERS`), locks and 16-bit storage with the reason. Tests
(`--lib gpu_subtree`): `subtree_matches_the_cpu_kernel` (rivers and a turn, 1 / 4 / 48 units, arenas and copies,
1081-hand ranges), `subtree_is_bit_identical_across_cuts_and_runs` (the race detector), `..._under_icm`,
`subtree_low_memory_matches_the_cpu_kernel`.

Module `gpu_kernel`: `GpuRun::start(&mut game)` is what `device: "gpu"` runs (theta-study's `Engine::gpu_start`,
theta-check's `THETA_CHECK_GPU=1`): the faster kernel that takes the game (`note()` says why; `kernel()` is
`Kernel::BreadthFirst` or `Kernel::Subtree`, `name()` the answer's `run.gpu_kernel`). `subtree_unsupported` (16-bit,
bunching, locks) or `subtree_slower` (where the breadth-first kernel measured faster: turns and river trees of
`MIN_BREADTH_FIRST_RIVER_NODES` = 64 nodes or more in every storage since its prefix-sum showdowns,
results/gpu_speed_2026-12-20; flop trees; ranges under `MIN_SUBTREE_HANDS` = 64) go to
`GpuSolver`, except that where `breadth_first_bytes(game)` (an upper bound of `GpuSolver::bytes`, counted from the tree)
is over half the available memory the subtree kernel runs (`start_with_budget` takes the budget). The subtree kernel
reads the compact storage's 8-bit rows too (decoded and encoded in the kernel, the tables from `subtree_plan::Plan` with
`rows8`, results/gpu_subtree_compact_2026-12-19). When neither kernel takes the game the error gives both reasons.
Tests: `gpu_kernel::tests::routes_to_the_faster_kernel_and_falls_back_with_the_reason`,
`breadth_first_bytes_bound_the_kernel`.

**CPU and GPU together** (module `gpu_split`, device `both`, 2026-12-19). `SplitRun::new(&mut game, gpu_share,
cpu_threads)` builds the subtree kernel and splits its units each pass. The GPU walks its share in one dispatch
(`SubtreeSolver::split_units_start` over the first units of a permuted dispatch order, `set_unit_order`). The CPU walks
the others at the same time with its own kernel (`solver::UnitWalker`: `fast::walk`, or `variants::walk_last_iterate` for
low_memory), in place over the same rows (the GPU's buffers wrap the game's arenas: unified memory, no copies). Then the
CPU walks the few top nodes (`top_walk`), with every unit root as a leaf (the GPU's rows read from its value slots,
`SubtreeSolver::value_slots`). So there is one GPU round trip per pass; the GPU's own top walk is one serial threadgroup.
`gpu_share` is the GPU's fraction of the units' terminal work; units are dealt largest first to the side with the
lower load per share. `None` calibrates: iterations 2-8 bisect the share by whether the CPU, having walked its units, still waits
for the GPU (more than 0.1 ms or 5 % of its time: the share goes down, else up); fixed from iteration 9. `iterate(&mut game, n)`, `sync_strategy_sums`, `write_back`, `finish`, `share()`, `note()`, `units()`.
`support::refusal(&Ask::of(&game), Solver::Split)` checks without building. Refused: no Metal device, what the subtree kernel refuses (exact
bunching, locks, 16-bit), one unit. Compact storage runs too: 8-bit top rows are decoded, updated and encoded by the
CPU's top walk. Rows the CPU updates keep their scales in the nodes (`write_back_keeping`); a re-split loads every row
into the GPU's buffers (`load_from_game`); copied rows (an arena under one 16 KB page) get the top rows after each top
walk.

Tests (`--lib gpu_split`):
- `split_matches_the_cpu_kernel_row_by_row`: every row after 1 and 2 iterations, shares 0.25 / 0.5 / 0.75, f32 and
  low_memory, as close to the CPU as the subtree kernel alone.
- `split_is_bit_identical_across_runs`: fixed shares, 1 / 4 / 4 CPU threads.
- `split_converges_like_the_cpu_kernel`: the CPU's own rounding noise as the yardstick.
- `split_refusals`.

A split solve takes its own rounding path (CPU units sum terminals in f64, the GPU's in f32), so its last iterate
differs from the CPU's and the GPU's as much as theirs differ from each other. theta-study:
`Engine::both_start(gpu_share, cpu_threads)`, `both_iterate`, `both_finish`.
Measured on the M3 Pro (results/gpu_both_2026-12-19): low_memory 1.10-1.26x over the CPU (turn, small flop), f32 a tie
(0.93-1.06x).

### The portable GPU kernel (`gpu_cubecl`, feature `gpu-cubecl`)

The subtree-major kernel (one workgroup walks one unit of the tree depth-first; results/gpu_subtree_2026-12-18) in
CubeCL: CUDA (`gpu-cubecl-cuda`), Vulkan (SPIR-V) through its wgpu runtime on Linux and Windows, or on a Mac its own Metal
runtime (no wgpu in a Mac build since 2026-12-24). `subtree_plan` is its host side, shared with the Metal subtree kernel: `prepare` (which games
it takes, by the one list `support.rs`; suit-isomorphic trees kept reduced), `preorder`, `cut` / `best_cut` (units and top nodes), `Plan::build`
(node and top tables, sweep layouts, terminal coefficients via `terminal_coefs`, the reduced tree's mirror tables).
`CubeclSolver::new(&mut game)`, `iterate(n)`, `sync_strategy_sums`, `finish` (each returns the device's error, if any);
rows go to the device and back in chunks of at most 32 MB. Tests: `gpu_cubecl` (against the CPU and native Metal) and
`gpu_check` (every kernel built against the CPU: ICM, bounty, tiny ranges, flops, reduced trees); CI runs them on Mesa
lavapipe on Linux and Windows (`.github/workflows/gpu.yml`). The hand-written WGSL kernel (`gpu_wgpu`, feature `gpu-wgpu`,
results/gpu_xplat_2026-12-19) was retired 2026-12-22: CubeCL does everything it did.

## Node locks

`lock_strategy(path, strategy, mask)` fixes the strategy of some or all hands at one decision (`path` as in
`tree::find`, e.g. `r:0:c:b330`; `strategy` action-major, actions x hands of the acting player; `mask[h]` selects
locked hands, `None` = all). Locked hands play the locked row, never update regrets, and their strategy sums hold the
locked row, so averages, best responses (`exploitability_*` cannot deviate there) and EVs see the lock; the other
hands keep learning. `unlock_strategy(path)` removes it and the hands learn again from their regrets;
`strategy_locks()` lists `(path, NodeLock { strategy, mask })`. Keep calling `iterate` after any change: no restart.
A lock set or removed after the solve started calls `restart_averaging(10)`: strategy sums are cleared (locked rows
kept) and the DCFR clock goes back to iteration 10, so the old regrets are forgotten fast but still warm-start the
solve (test: a mistake locked after 1000 iterations is exploited within 15 iterations).
Against a player model or a trusted read (theta-study's play as model where the model leaves a decision free, and each
`postflop_trust` level below 1) the other player starts cold instead: `restart_cold_hero(hero)` (GTOpen's cold-hero
restart) clears the hero's regrets, every strategy sum (locked rows kept) and the clock (0); the modelled player keeps
his regrets where he is free (results/cold_hero_2026-12-22). `lock_decisions(player, skip, answer)` (what
play as model goes through) calls `answer` on every decision of `player` in parallel (each deal's subtree on rayon's threads; `answer` returns
the rows, which are checked and made to add up as in `lock_strategy`, and a note, tallied by the caller in walk order), with the same locks as one thread's walk.
Two more kinds of lock (theta-pio sets them from Pio's commands) are honoured too: `ActionNode::locked` (whole node
keeps playing its regret-matched strategy and does not update, as in hiros) and the frozen hands
(`ActionNode::set_frozen`, one flag per hand of the acting player: a frozen hand keeps playing its regret match while
the others learn; theta-pio translates `combo_lock_node`'s 1326 bytes into it).

## Payoffs

ICM (`set_icm`) is theta-payout's (`icm_with_busted`: Malmuth-Harville, busted players share the bottom places).

- **Chip EV** (default). Rake: `rake_fraction`, `rake_cap` (chips) — `min((2 * min(invested) + pot) * fraction, cap)`,
  uncalled chips are not raked. `rake_folds` (default true): a postflop pot has seen the flop, so "no flop, no drop"
  rakes folds too; false rakes showdowns only. The Pio walks always rake folds.
- **Any utility of the final stacks**: `set_utility(start, |player, [oop_stack, ip_stack]| value)`. `start` are the
  stacks behind at the root (>= `eff_stack`); the root pot goes to the winner.
- **ICM**: `set_icm(start, others, payouts)` — Malmuth-Harville (`payoff::icm_equity`, exact subset recursion, up to
  ~20 live players) of OOP, IP and the fixed `others`; values in payout units. A busted player takes the lowest place.
- **Arbitrary per-terminal values** (KO / PKO bounties, MTT, FGS, computed by the caller):
  `terminals(start)` lists every distinct terminal (`Terminal { kind: Fold{folder} | Showdown, pot, invested, rake,
  stacks: [[oop, ip]; 3] }` for OOP wins / IP wins / split); `set_terminal_values(start, |t| [[oop_if_oop_wins,
  oop_if_ip_wins, oop_split], [ip_...; 3]])` stores them. Values may be in any units and need not be monotone.
- `clear_utility()` returns to chip EV. Only the fast DCFR and the `*_fast` readers use a utility.

With a utility the game is general-sum: each player runs CFR on its own values, and `exploitability_per_player()`
reports `best response - current value` per player in its own units (both 0 at a Nash equilibrium);
`exploitability_fast().0` is their mean. `ev_fast()` / `hand_evs_fast(p)` give values under the average strategies
(per hand pair / per hand). `node_hand_evs(path, player)` gives per-hand EVs and weights at any node, in the
payoff's units, with reaches following the average strategies from the root.

## Live-game bet caps

`TreeConfig::caps: StreetCaps { max_bet, max_bet_total, max_raises, bet_increment, min_bet }` (chips; all `None` =
off), the same semantics as theta-preflop's `tree::caps` so preflop and postflop agree: `max_bet` caps a bet and each
raise increment over the street's largest bet; `max_bet_total` caps a player's street total; `max_raises` raises
after the opening bet (Washington: bet + 3 raises); sizes are rounded to the nearest `bet_increment` (at least the
smallest legal raise rounded up, at most the cap rounded down); `min_bet` is the smallest bet (a raise is always at least the last bet or raise).
Sizes above the cap become the cap and equal sizes merge; an all-in stays (for the exact stack) only when the stack
is within the cap.

## Bunching

The cards of the players who folded before the flop are not random (folded hands are weaker, so high cards stay in
the deck a little more often). theta-cards' `bunching` counts the folded players' chance of holding none of a set of
cards (`Bunching`, `default_folded`; re-exported here), and `src/bunching.rs` weights every terminal with it;
`results/bunching_2026-12-14.md` has the measurements.

```rust
use theta_postflop::bunching::{default_folded, Bunching, BunchingMethod, Counting};
// Folding ranges: 1326 weights each (suit-symmetric), in any order; or the default 8-max table (GTO Wizard
// ChipEV trees, BB ante 1bb): BTN vs BB at 20bb -> U8 U7 LJ HJ CO (folded to them) and SB (facing the BTN open).
let (folded, depth) = default_folded("8max", &["BTN", "BB"], 20.0)?;
let ranges: Vec<Range> = folded.into_iter().map(|(_seat, r)| r).collect();
let b = Bunching::new(&ranges, &game.cfg.board, BunchingMethod::Marginal)?; // per flop; reusable
game.set_bunching(&b)?;            // then iterate as usual; clear_bunching() removes it
```

- **Counting** (`Counting`): `W(D)`, the weighted number of ways the folded players hold pairwise-disjoint hands
  that avoid the dead cards `D`, as postflop-solver's `BunchingData` (inclusion-exclusion over the folded cards,
  combinatorial-number-system tables; copied with credit, AGPL), filled by deterministic "pull" loops. Exact up to
  three folded players (1 s, 0.2 GB peak). More: `Sampled(n)` (default for the separable and marginal models,
  `DEFAULT_SAMPLES` = 4 M accepted deals, about 1 s, and `MARGINAL_SAMPLES` = 500,000): every folded player is dealt a hand from its range and the
  deal is kept when the hands are disjoint (HRC's method), and the frequencies of every set of up to four folded
  cards are counted (64 fixed random streams: the same bits on every run); or `Groups(g)`: exact groups of at most
  `g` players treated as independent (they may share a card). Against Monte Carlo with 6 folded players (BTN vs
  BB, 400 six-card dead sets): sampling 0.0013 mean error, groups of three 0.0095, groups of one 0.015, for a
  mean effect `|rho - 1|` of 0.137.
- **Weights in the solver** (`BunchingMethod`), with `rho(D) = W(D) / W` of random folded hands (1 when the folding
  ranges are random; chance nodes keep `1 / cards left`):
  - `Separable`: `rho(B + h + g) ~ rho(B) q(h) q(g) (1 + sum K_xy)` over the cards `x` of one hand and
    `y` of the other, from the weights of up to four dead cards. The terminal sweep keeps per-card accumulators
    (`3 x 52` multiply-adds per opponent hand): about 5x the time per iteration of no bunching (river 5-7x, turn 5x), 2 tables of
    hands + a 52 x 52 table per board (25 MB on a flop).
  - `Marginal` (default since 2026-12-24): the same without the cross terms (`K = 0`): the ordinary sweep on reweighted
    reaches, about 1.1x the time with the same walk; where solves without weights take the faster river walk (x86, `kernel::phases`), 1.35x on flops, 1.8x on turns, 2.2x on rivers. Within 0.002bb of `Separable` in every BTN vs BB solve measured. What the 3-player
    mode (`multiway`) uses, and the one approximate model on the GPU: `subtree_plan::Plan::mq` holds the per-hand
    weights by board, the board's weight is folded into the terminal coefficients; reduced trees stay reduced (a dead-card
    set and its suit twin weigh the same to the bit, `Bunching::rho_mask`).
  - `Exact`: a weight per hand pair and board from the 4-, 5- and 6-card tables: `O(hands^2)` per terminal (river
    and turn about 100x the time of no bunching; river boards are stored strength-sorted, three contiguous dot
    products per row) and `4 n_oop n_ip` bytes per board; refused over
    `THETA_BUNCHING_EXACT_MB` (default 2048: river and turn roots fit, a flop root with full ranges does not).
- **Checks**: `bunching::tests` (tables against brute-force enumeration up to six dead cards and three players;
  river check-down EV against the definition; random folding ranges give the unbunched solve; separable against
  exact), `theta-check --bin bunching_check` against postflop-solver's `BunchingData` on its river and turn spots:
  with no bets (the weights alone) theta's `Exact` gives postflop-solver's per-hand EVs to 0.000 % of the pot,
  `Separable` to 0.001 %, `Marginal` to 0.015 % (effect: 0.03-0.21 % of the pot for 1-3 folded players); solved
  with bets, every method is within both exploitabilities.
- Default (no bunching): the fast walk is unchanged (one board mask carried in `Pay`), same bits. With bunching
  `ev`, `hand_evs` and `exploitability` answer on the fast walk, and `exploitability` measures against the EV sum
  (the per-street weights of the approximate models need not sum to exactly the pot). The Pio walks and
  `iterate_reference` ignore bunching; the GPU takes `Marginal` on every kernel and storage, and `Exact` as in `gpu` above.
  Agreement tests: `*_marginal_bunching*` in `gpu`, `gpu_subtree`, `gpu_split`, `gpu_cubecl` (spots in `bunching_spots.rs`).
- `bunching::estimate_game(folded, method, hands, board_len)` gives tables, weight bytes, the time factor and an
  `Exact` refusal before building; `Bunching::estimate` the tables alone. The default 8-max table is
  `data/bunching_8max.txt` (10-100bb; regenerate with theta-library's example `bunching_folds`).

## Saving

`save::save(game, settings_json, writer, options)` writes theta's native save (`.theta`, header flag 1): the
caller's settings (what rebuilds the same `Game`), then every decision in depth-first order with its path and its
regrets and strategy sums (or the 16-bit packed storage of a compressed game; `Precision::Strategy16` keeps only the
average strategies), the lock flag and any strategy lock, zstd-compressed in chunks with an index.
`save::install(game, reader)` puts a file's numbers into a game built from those settings with the same
isomorphism (every decision's shape is checked); `save::Index` reads single decisions without the rest. An
isomorphic tree is stored as built. theta-api's `postflop_save` / `postflop_load` use it for `.theta` paths; Pio's
`.cfr` (theta-pio's `dump_tree` / `load_tree`) stays for Pio. Format: docs/reference/solver.md, "theta's save format".

## Exploit tools and equity realization

Two small modules for callers above the engine (moved here from theta-api / theta-realize in refactor phase 2):

- `exploit`: the maths of theta-api's `postflop_exploit`, `postflop_trust`, `postflop_why` and `postflop_lock` with
  `fit: "exploit"`. `exploit_result(br, ev, range, classes)`: each hand's best action from the per-action
  best-response values (`Game::node_best_response`), the gain over the solved play, sums per hand class and over the
  range. `TRUST_SWEEP` and `trust_hero(locked, hero)`: the levels and who exploits in "trust the read" (Restricted
  Nash Response, `rnr.rs`). `why_kind` / `why_kinds`, `bet_kind` (a `BetKind`; the words of both are theta-study's `why`) and `why_by_kind(view, index,
  kinds)`: the WHY split (`solver::why`) summed by kind of hand and by the opponent's kind; `play_sometimes`: a
  decision's strategy with a hardly played action mixed in (the private copy the split uses). `range_frequencies`,
  `fit_target` and `fit_frequencies(target, node_pot, max, play)`: the least-exploitable frequency fit (a price per
  action, Pio's incentives, tuned by dual ascent between chunks of 10 iterations; `play` sets the incentives,
  iterates and returns the range's frequencies).
- `realize::solve_flop_evs(board, pot, eff_stack, bets, ranges, target_pct, max_iterations)`: one 2-way flop for
  theta-preflop's equity realization, with plain arguments (theta-preflop does not depend on this crate; theta-api
  passes it as the flop solver). Builds the flop with `bets` (`FlopBets`), 16-bit and suit-isomorphic
  (`BuildOptions { compressed: true, isomorphic: true }`) with the fast isomorphism, iterates 20 at a time until the
  exploitability is at most `target_pct` % of the pot or `max_iterations`, then builds the same game without bets;
  returns per player every hand's (combo, postflop EV, check-down EV) in the game's hand order, the exploitability
  and the iterations.
- `eqr` (2026-12-16): GTO Wizard's EV / EQ / EQR at a node, for theta-api's `postflop_node`. `eqr(ev, invested,
  eq, pot)` $= \frac{\mathrm{ev} + \mathrm{invested}}{\mathrm{eq} \cdot \mathrm{pot}}$ (`None` where EQ is 0): `ev` is
  theta's EV (Pio's `calc_ev`: chips put in since the root count as spent), so `invested` (the player's chips since
  the root) turns it into the share of the node's whole `pot`. `hand_eqr` per hand; `values(ev, eqr_ev, eq, weight,
  hands, invested, pot)` averages a set of hands (a range, a hand class) with weights reach x matchups and gives its
  EV, EQ and EQR (pot-share EV over EQ x pot; `eqr_ev` is the chip EV under a payout model). The `pot` passed is
  GTO Wizard's P (2026-12-17): `eqr_pot(street_pot, chips, chips_when_last_decided)` = the street's starting pot +
  the player's chips on the street + his chips on it at his latest decision (facing a bet: those chips once more; a
  re-raiser: his chips before the re-raise; the whole pot where nobody faces a bet). theta-study's `postflop_node`
  reads the street's decisions to fill it in and reports it as `eqr_pot`. EQ itself is
  Pio's `calc_eq_node` rows (`theta_pio::eq_node_rows` over `theta_pio::equity::equity_vs`, every runout), as before. Tests: the module's own and theta-api's
  `tests/eq_eqr.rs` (EQ against brute-force enumeration on a river and a turn, the definition per hand / class /
  range, a nuts-vs-air spot at exactly 100%, ICM from chip EV).

## 3-player mode (`multiway`)

`theta_postflop::multiway` is the engine's mode for 3-way pots (2 and 4 players work too): the crate theta-multiway
until refactor phase 2 (2026-12-16), with the same algorithms and results. Every player's combos are exact, card
removal between all players (folded ones included) is exact, unequal stacks make side pots, and a hand's end is
valued by a `payoff::EndValue` the caller passes (theta-api wraps theta-preflop's `Valuation`: chip EV, ICM, MTT ICM,
satellites, FGS, bounties), so this crate does not depend on the preflop engine.

- `tree`: the multiway bet tree; node bodies, action and child lists in the tree's `NodeArena`, regrets and strategy
  sums (f32, or 16-bit with each decision's scales in the node arena) as rows of per-tree `Arena`s, depth-first, with
  an f32 decision's strategy-sum row right after its regret row (low-memory mode never allocates the sums).
- `solver`: DCFR and the CFR variants (`Algorithm`), exact best responses, locks, MCCFR; one scratch allocation per chance
  child or action child (`scratch`; a per-thread free list measured <= 1 % faster and 2-3 MB larger: not kept).
- `showdown`: the O(n * 52) separable evaluator (chip EV), the semi-separable and O(n^2) general ones (ICM, bounties),
  brute force for tests; sums in f64.
- `run`: the solve loop (iterations, checks, timed unlocks); `save`: its `.theta` save; `bunching`.

The JSON interface (`postflop_solve_multiway`, `postflop_load_multiway`) is theta-api's `postflop::multiway`;
tests are `crates/theta-api/tests/multiway_*.rs`. Before / after numbers of the move: `results/refactor_phase2_2026-12-16`.

## Accuracy and limits

- Exploitability is in chips per hand pair (`exploitability().0`; divide by `cfg.pot` for % of pot): the mean gain
  of the two best responses against the average strategies.
- `Game` is the 2-way mode; 3 players (2 to 4): `multiway::Game` (section "3-player mode" below). Node locks: a locked node keeps playing its regret-matched strategy (as in `iterate_reference`).
- Verification: `cargo test --release -p theta-postflop` and `cargo run --release -p theta-check` (same spots in
  postflop-solver: values and per-hand EVs agree within both exploitabilities).

## The independent reference solver (`reference`)

A deliberately slow second solver that shares only the game definition with the engine (board, ranges, the betting tree as built,
rake, node locks) and is otherwise written from scratch: explicit-node f64 CFR that visits every node for every deal whatever the
reach, a 21-subset 7-card evaluator, its own best response and exploitability, and a 3-player version with its own side-pot payoff.
Compiled for tests and with `--features reference`, never in a release binary. Every fast walk and GPU twin is judged by it
(`reference::tests`, `reference::gpu_tests`): the reference's exploitability of the strategy a path produced must equal the engine's own
reading and reach the solve's target. Design, bars, mutation checks, results and findings: `results/reference_solver_2026-12-23/README.md`.

- CI-sized checks (about 30 s): `cargo test -p theta-postflop --profile fast-test --lib reference::`.
- Heavy sweeps: `cargo run -p theta-postflop --profile fast-test --features reference --example reference_check -- --family all --from 1 --to 12`.
- GPU: `THETA_GPU_TEST=1 cargo test -p theta-postflop --profile fast-test --features gpu,reference --lib reference::gpu_tests -- --nocapture --test-threads 1`
  (Metal; `gpu-cubecl,reference` for CubeCL).
- Mutation checks (reintroduce the zero-reach shortcut and other bugs locally, the checks must fail):
  `results/reference_solver_2026-12-23/mutations/run.sh`.
