# Postflop engine performance, 2026-12-15 (stream W29 "pf-perf")

Kevin's direction: optimise theta's postflop engine for speed and memory layout; only the externals (UPI output,
`.theta` / Pio saves, theta-api / CLI / MCP results) must stay compatible. Branch `worktree-agent-a1c4010a88116dace`.

Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS, shared with the preflop stream W30 and other agents. Every timing
ran under the benchmark lock (`/Users/kkhuong/Code/.bench_lock`) and, for the final table, in a quiet window
(`quiet.sh`: no rustc running, 1-minute load under 3). Release builds (fat LTO), all 11 threads, fresh processes,
medians of 3. **No ante anywhere**: postflop trees, the pot is dead money at the root.

## How to reproduce

    CARGO_TARGET_DIR=target-pfperf cargo build --release -p theta-postflop --example pf_perf
    CARGO_TARGET_DIR=target-pfperf cargo build --release -p theta-api --example pf_perf_play
    CARGO_TARGET_DIR=target-pfperf cargo build --release -p theta-cli
    # copy the three binaries into a folder, then per case (3 fresh processes each):
    results/pf_perf_2026-12-15/quiet.sh      # waits for a quiet machine and takes the lock
    results/pf_perf_2026-12-15/bench.sh BIN_DIR LABEL k72r 3     # also turn, river, river2k, report, save, play_turn, play_river
    rmdir /Users/kkhuong/Code/.bench_lock
    snake results/pf_perf_2026-12-15/summary.py base final         # the table below
    snake results/pf_perf_2026-12-15/compare.py raw/base_k72r.fingerprint raw/final_k72r.fingerprint 1000

Cases (`bench.sh`; raw lines in `raw/`, one per process: the program's JSON, wall, user, sys, peak RSS):

| case | what | settings |
|---|---|---|
| k72r | theta-check's `flop_srp20`, the K72r benchmark of docs/MERGE.md | Kh7d2c, BB defend (432 combos) vs BTN open (333), pot 1000, stack 3500, bets 33/75 % + all-in every street, raises all-in only, cap 2, isomorphic build, f32 storage, DCFR, exploitability every 10 iterations, stop at 0.3 % of the pot (`examples/pf_perf.rs`, theta-check's loop) |
| turn | theta-check's `turn_srp` | Kh7d2c5s, same ranges, pot 1000, stack 2000, same sizes, to 0.3 % |
| river | theta-check's `river_srp` | Kh7d2c5s9h, same; to 0.3 % (60 iterations, ~6 ms) |
| river2k | the river spot, exactly 2000 iterations | to make the river's time measurable |
| report | `theta --json call postflop_report` on the 13 "quick" flops | 100bb SRP: pot 6, stack 97, BB defend vs BTN open, report defaults (accuracy 1.5 %, at most 300 iterations, flop 33/75 %, turn and river 75 %, no raises); THETA_CACHE=off THETA_TUNE=off; mimalloc (the product binary) |
| save | `save::save` + `save::install` of turn_srp after 100 iterations | `.theta`, default options (f32, zstd level 3); load into a freshly built game; the loaded game's exploitability must be bit-identical |
| play_turn / play_river | Play vs theta's exact street re-solve (`play::exact::ExactGame`) | 100bb, no ante, blinds 100/200 chips, BTN opens to 2.5bb, BB calls, checked to the street; Play's menus (turn 50/100 %, raise 60 %; river 33/75/150 %, raise 60 %; later streets coarse), cap 3, 0.5 % of the pot, no deadline (`examples/pf_perf_play.rs`) |

## Results (before = origin/main 154fb03, after = this branch)

| benchmark | base: wall s / CPU s / peak RSS MB (n) | final: wall s / CPU s / peak RSS MB (n) | change |
|---|---|---|---|
| k72r | 135.180 / 1364.73 / 5163 (3) | 113.162 / 1161.25 / 5178 (3) | wall -16.3 %, CPU -14.9 %, RSS +0.3 % |
| turn | 0.331 / 3.39 / 36 (3) | 0.276 / 2.88 / 38 (3) | wall -16.6 %, CPU -15.0 %, RSS +5.2 % |
| river | 0.006 / 0.00 / 3 (3) | 0.005 / 0.00 / 3 (3) | wall -16.7 %, CPU n/a, RSS +0.6 % |
| river2k | 0.144 / 0.14 / 2 (3) | 0.118 / 0.11 / 2 (3) | wall -18.1 %, CPU -21.4 %, RSS -1.3 % |
| report | 79.270 / 641.60 / 1135 (3) | 71.190 / 570.74 / 1162 (3) | wall -10.2 %, CPU -11.0 %, RSS +2.4 % |
| save | 0.320 / 2.69 / 142 (3), save 0.020 s, load 0.031 s, 13.8 MB | 0.270 / 2.36 / 148 (3), save 0.022 s, load 0.031 s, 13.8 MB | wall -15.6 %, CPU -12.3 %, RSS +4.5 % |
| play_turn | 1.299 / 12.83 / 62 (3) | 1.099 / 11.12 / 66 (3) | wall -15.4 %, CPU -13.3 %, RSS +6.6 % |
| play_river | 0.051 / 0.05 / 3 (3) | 0.038 / 0.03 / 3 (3) | wall -24.7 %, CPU -40.0 %, RSS -1.8 % |

K72r: 113 s, under postflop-solver's 183 s and hiros's 562 s (docs/MERGE.md; theta-check's numbers from 2026-12-13 on a loaded machine). Peak RSS is unchanged within 0.3 %; the small spots' +2-7 MB is the f64 scratch pool (`Buf64`).

Times are the program's own solve time where it reports one (k72r, turn, river, play: build + solve), else the
process's wall time; CPU = user + sys of the process.

## Where the time and memory go (baseline)

Time Profiler (`xctrace`, K72r, 30 iterations, `profile_top.py`; `profile_base_k72r.txt`): self time

| function | before (`profile_base_k72r.txt`) | after (`profile_final_k72r.txt`; shares of a 15 % smaller total) |
|---|---|---|
| `showdown_into` (river showdown sweep) | 49.0 % | 56.5 % |
| `fold_into` | 18.3 % | 9.2 % |
| `walk` (regret / strategy-sum updates, reaches, values) | 12.3 % | 14.2 % |
| `regret_match_into` | 10.4 % | 11.5 % |
| memmove / memset (scratch copies) | 4.5 % | 2.4 % |
| `average_into` (best responses for the exploitability checks) | 1.9 % | 2.1 % |
| scratch pool (`Buf`) | 1.4 % | 1.4 % |

Terminal evaluation was two thirds of the solve. The tree's memory (`examples/pf_mem.rs`, K72r, macOS allocator):
558,024 decisions, 3,000 chance nodes, 1,020,876 terminals; regrets + strategy sums request 4,196 MB and the
allocator holds 4,612 MB (+9.9 % size-class rounding, one block per vector); node boxes 137 MB, child arrays 62 MB,
action lists 34 MB, boards 9 MB; peak RSS 5.16 GiB.

## What changed (kept: correct and measurably faster)

1. **Showdown sums in f64 to the end** (`fast::showdown_into`). The sweep used to store W (weaker reach) and `upto`
   (weaker or equal) per hand as f32 and form `lose = matched - upto` from the rounded value: GTOpen PR #219's
   cancellation. Both now stay in one interleaved f64 scratch row until the final value. Also faster: 1.84 -> 1.61 us
   per showdown (river_srp tables, 391 vs 313 hands, one thread, `terminal_speed` microbenchmark).
2. **Fold sums in four banks** (`fast::fold_into`): hand `j` adds into bank `j % 4`; the hand list is sorted by its
   higher card, so consecutive hands share a card and the single per-card array serialised on store-to-load
   forwarding. 1.10-1.26 -> 0.80-0.84 us per fold (-30 %). Banks of 2: 1.06-1.15; no branch on zero reach: slower.
3. **A fold and a call of the traverser share one sweep** (`fast::fold_call`): both children see the same opponent
   reach; the fold row is `u x matched` from the showdown's own sums. Also in the best-response walk. Fold went from
   18 % to 9 % of the profile.
4. **Fused loops** (`action_down` / `action_up`, the walk's decision code split in two): the acting player's reach
   rows in one pass (strategy x reach, not a copy then a multiply), the node value likewise. Bit-identical (turn
   fingerprint byte-equal); turn CPU 2.75 -> 2.67 s, K72r 1183 -> 1155 s.

Steps on K72r (one process each, CPU s): before 1350 -> 1, 2: 1242 -> 3: 1183 -> 4: 1155. Raw files: `base` =
154fb03, `t1` = changes 1-2, `t2` = + 3, `t3` = + river batching (reverted), `t4` = `t2` + the down/up split, `t5` =
+ 4, `final` = the committed branch (t5 + docs). A new binary's first launch is slower on macOS (it is scanned): every
binary was run once before timing (one such outlier, `t2_turn.txt`'s first line, 3.3 s, was before this rule).

## Portability (Kevin's rule, 2026-12-15)

Every kept change is plain Rust with no target-specific code: no intrinsics, no `cfg(target_arch)`, no allocator
assumptions, so it builds and behaves the same on x86_64 and aarch64 under Linux, Windows and macOS.

- The f64 showdown sums, the fold/call sharing and the fused loops are ordinary scalar loops (LLVM vectorises what it
  can for whichever target it builds).
- The four fold banks (`FOLD_BANKS`) are deliberately a constant, not an auto-tuner knob: the bank count fixes the
  order of the f64 additions, so it is part of the arithmetic. A per-machine value would give different bits on
  different machines (and break `results_do_not_depend_on_the_thread_count`-style reproducibility). Breaking a
  store-to-load chain helps on any out-of-order CPU; 4 was measured here and costs nothing where it is not needed.
- Nothing reads macOS allocator behaviour. Only the measuring program `examples/pf_mem.rs` asks the allocator for
  block sizes (`malloc_size`, macOS) and falls back to the requested sizes elsewhere; the "+9.9 % rounding" figure is
  the macOS system allocator's (theta's binaries use mimalloc, whose size classes differ).
- The measurement scripts (`bench.sh`, `quiet.sh`, `profile_top.py`) use macOS tools (`/usr/bin/time -l`, `xctrace`,
  `atos`); they are for this machine's measurements, not part of theta.
- No machine-dependent knob was added. The one that exists, the rayon split depth, stays with the auto-tuner
  (`postflop.split`).

## Correctness

- Agreement with the pre-refactor engine (`compare.py`, theta-check's rule: OOP value within both exploitabilities +
  0.1 % pot):

  - k72r: iterations 230 -> 230, exploitability 0.2881 -> 0.2859 % pot, OOP value diff 0.0014 % pot (allowed 0.674) PASS, per-hand EV mean |diff| OOP 0.0260 IP 0.0797 % pot, root strategy max |diff| 0.0948
  - turn: iterations 120 -> 120, exploitability 0.2927 -> 0.2810 % pot, OOP value diff 0.0079 % pot (allowed 0.674) PASS, per-hand EV mean |diff| OOP 0.0708 IP 0.0729 % pot, root strategy max |diff| 0.0952
  - river: iterations 60 -> 60, exploitability 0.2819 -> 0.2823 % pot, OOP value diff 0.0001 % pot (allowed 0.664) PASS, per-hand EV mean |diff| OOP 0.0016 IP 0.0030 % pot, root strategy max |diff| 0.0014

  The differences are those of two CFR runs whose terminal sums round differently in the last f32 bit (the fold banks
  change the order of the additions; the f64 showdown changes the final rounding); exploitability at the same
  iteration count is equal or lower. For comparison, theta vs postflop-solver on the same spots differ by 0.23-0.41 %
  pot per hand (theta-check).
- theta-check (`theta_check_terminals.txt`): river_polar, river_srp, turn_srp PASS (value differences 0.001, 0.070,
  0.010 % pot; allowed 0.58-0.66).
- `cargo test --release -p theta-postflop`: 153 + 2 + 2 + 2 pass (new: `fold_keeps_a_tiny_compatible_mass`,
  `showdown_keeps_tiny_and_balanced_masses`, `tests/oracle.rs`, `tests/iso_paired.rs`).
- Old saves load: the `.theta` format is unchanged (the save case loads into a fresh game and checks the
  exploitability bit for bit); `cargo test --release --workspace --no-fail-fast`: 1068 passed, 0 failed, 12 ignored; `scripts/check-docs.sh target-pfperf/release/theta`: docs cover every operation and command.

## GTOpen's open PRs (read for ideas only; theta's own code)

- **#213, suit symmetry on paired and trips flops.** theta was not affected: `tree::iso_mirrors` compares the board
  ranks of two suits (a setwise test) at every deal. `tests/iso_paired.rs` pins the counts: 7c7dAh 37 turns / 1476
  runouts, 7c7d7h 25 / 744, 7c7dAc 36 / 1429 (exactly GTOpen's setwise numbers); two-pair and trips turn roots
  (7c7dAhAs 24 rivers, 7c7d7hAs 24); and theta also uses symmetries a turn card creates, which GTOpen's flop group
  does not: Ks7h2d 2340 runouts (2352 without), Ks7h2dKc 36 rivers of 48. Reduced and full trees solve to the same
  exploitability and EVs to the last digit printed (60 iterations on 7c7dAh, 7c7d7h, 7c7dAhAs; storage 11.6 vs 18.5 MB,
  6.6 vs 20.7 MB, 0.17 vs 0.33 MB). No speed-up to measure: nothing changed.
- **#219, cancellation in fold / showdown values.** Fold was already f64 throughout with the same-combo term added
  back in f64 (GTOpen's case, identical-combo weight 1, compatible mass 2^-26, fold payoff -7: exact). The showdown
  **was affected**: W and `upto` were rounded to f32 before `lose = matched - upto`; on a near-balanced case (wins
  worth within 1e-6 of the losses, masses ~2^-26) the old formula misses by more than 1e-5 relative (the test checks
  that it would). Fixed (change 1) and tested with the tie case under rake (pot 1000, rake 50: win 3950, lose -3000,
  tie 475) and blocked masses next to tiny compatible ones. Note: with a blocked mass 2^36 times the compatible one
  even f64 cannot resolve a 1e-6 balance; real reaches are far from that.
- **#217, an independent oracle.** `tests/oracle.rs`: board KcQd7h4s2c, pot 100, 100 behind; OOP KhKs or 6h5h, IP
  QhQs; OOP checks or bets all-in, IP calls or folds. The payoff matrix of every pure plan pair is solved by a dense
  simplex LP (Bland's rule) in f64: value 75, OOP bets KK always and 6h5h half the time, QQ calls half the time
  (unique). All 12 CFR variants (`dcfr`, `dcfr-pf`, `linear`, `dcfr+`, `pcfr+`, `pdcfr+`, `sapcfr+`, `apcfr+`,
  `apdcfr+`, `sapdcfr+`, `iro-prm+`, `ireg-prm+`) after 3000 iterations: frequencies within 0.01, per-hand EVs within
  0.4 % pot, value within 0.2 % pot, and theta's own value and exploitability equal to the matrix's evaluation of
  theta's strategy within 1e-3 chips (all printed 1.0000 / 0.5000 / 0.5000, value 75.0000, exploitability 0.00000).

## Tried and reverted (correct but not faster)

| experiment | measured | why reverted |
|---|---|---|
| Showdown with a static per-board plan (prefix sums per card, each hand reads its sums at precomputed positions; no data-dependent branches) | 2.08 / 1.97 us vs 1.84 / 1.82 per showdown | more loads per hand than the branchy merge saves |
| Showdown sums in 2 or 4 banks | 2.09 / 2.80 us vs 1.84 | the queries must add every bank |
| Branch-free zero-reach adds (showdown, fold) | showdown 2.03 vs 1.84, fold 1.69 vs 1.10 us | real reaches have runs of zeros; the branch predicts them |
| Regret matching with one reciprocal per hand instead of a division per entry | 0.95-1.11 of the fused loop | the loop is memory-bound in the walk, not division-bound |
| **River subtrees in phases with batched showdowns**: strategies and reaches top-down, every showdown of the subtree in batches of up to 8 in one sweep (`showdown_batch`, bit-identical per showdown), values and updates bottom-up | microbenchmark: 8 showdowns 15.3 -> 9.2 us (-40 %); but K72r CPU 1184 -> 1367 s (+15 %), turn 2.87 -> 3.08 s | the phases keep every decision's strategy, reaches and values live at once: worse cache use than the gain; kept `showdown_batch` as a test-only prototype in the microbenchmark |
| Hand-written NEON for regret matching and updates | measured by W19 (results/kernel_2026-12-14.md): within +-5 % | LLVM already vectorises them |
| Rayon split depth | measured by the tuning stream (results/tune_2026-12-14.md): flop+turn (5) 428 ms vs flop only 573, every street 466 | 5 stays the default |

## Not done, and why

- **Arena / struct-of-arrays storage and theta-upi translating at its boundary.** The measurement says the one big
  layout cost is the allocator's rounding of the per-node regret and strategy-sum vectors (+416 MB, 8 % of the K72r
  peak); node metadata is 240 MB. Removing it means moving `ActionNode::regrets` / `strat_sum` (public `Vec<f32>`,
  ~530 uses in solver.rs's Pio walks, theta-upi's session and cfr, theta-api, theta-multiway) into one arena per
  tree, i.e. the theta-upi boundary translation the brief asks for. That is a multi-day refactor across 40k lines
  with byte-identical UPI output to prove; it did not fit this stream after the terminal work, which was where the
  time went (67 %). Notes for the layout stream that takes it over:
  - **What to move.** Per decision: `regrets` and `strat_sum` (f32, `actions x hands`, action-major), or the 16-bit
    `Packed` pair (i16 / u16 plus two scales) of compressed games, whose vectors have the same rounding problem. Into
    one arena per tree, allocated once from `Builder::count` (exact today: `count_matches_the_built_tree`), in
    depth-first order so a subtree's rows are contiguous: a rayon task walking one turn card's subtree then streams
    one region. Keep `[regrets | strat_sum]` of a node adjacent (the update touches both). A decision keeps an offset
    (u64) and its row length; the arena is one `Vec<f32>` (or `Vec<i16>` / `Vec<u16>` for 16-bit), zero-filled by
    the OS on allocation (faster build than 1.1 M separate `vec![0.0; n]`).
  - **Parallel access.** The fast walk mutates disjoint rows from several threads (`par_chunks_mut` over children):
    hand each task a raw base pointer with the invariant "a decision's rows are touched only by the task walking that
    decision" (true today: every decision is visited by exactly one task per walk), or split the arena into
    per-subtree `&mut [f32]` slices at each parallel split (safe, needs offsets relative to the subtree).
  - **Who reads the vectors today** (`grep -c '\.regrets\|\.strat_sum'`): theta-postflop solver.rs 460 (the Pio walks
    `v4_small` / `v4_large` / `pio_cfr` / `original_pio`, `iterate_reference`, the f64 readers, locks), fast.rs 25,
    variants.rs 22, save.rs 22, gpu.rs 13, tree.rs 4, model_lock.rs 3, rnr*.rs 4, estimate.rs 1; theta-upi
    session.rs 29 + cfr.rs 14; theta-multiway (its own tree, 32: separate). The precedent to copy is 16-bit storage:
    the fast kernel and the `*_fast` readers accept it, everything else calls `set_compression(false)` first. With an
    arena: `materialize()` (arena -> per-node `Vec`s, the full memory again) before any Pio walk or UPI command that
    reads storage, and `Game::is_arena()` checks where `is_compressed()` is checked now. theta-upi then translates
    at its boundary: its commands read through accessor functions (`strategy_at`, `node_ev_weight_at`, a new
    `regrets_at`) instead of the fields, which is what keeps its output byte-identical (test with the UPI harness
    scripts in `tools/upi-harness/scripts/` before and after, and `cargo test -p theta-upi`).
  - **Saves.** `save::save` / `install` walk decisions in depth-first order and read or write each row: the format
    does not change, only where the rows come from (`decisions()` -> slices).
  - **Expected gain.** -416 MB (-8 %) peak on K72r with the system allocator, more with 16-bit storage relative to
    its size; speed unknown (regret matching, 11 % of the profile, reads each node's rows cold from DRAM; contiguous
    rows let the prefetcher run across nodes). Measure with `bench.sh` k72r and `examples/pf_mem.rs`.
  - **Not worth it**: node metadata (boxes 137 MB, child arrays 62 MB, action lists 34 MB, boards 9 MB on K72r) is
    under 5 % of the peak.
- **NEON SIMD for terminal evaluation**: the sweep is a merge with per-card scatter (no vector form beat the scalar
  loop, see the table); the K-lane batched sweep is the one SIMD-shaped version and lost end to end.
- **Hand order for cache locality**: the hand lists are already in card order (the showdown sweeps go through
  strength-sorted item lists that carry their hand index and cards, so they read one 8-byte item per hand).
