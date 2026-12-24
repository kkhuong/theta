# 3-way postflop speed, 2026-12-21 (branch theta-3way-speed)

Goal: make theta's 3-player postflop solves faster on the CPU, because the three-player leaf
net's label spots cost ~12-16 CPU minutes each (results/leafnet3_2026-12-20 on branch theta-leafnet3, section 2: 23 CPU s
per iteration on its tree, ~110 with a turn bet). Condition: **bit-identical results**. Base: main b2e8a4b. Machine: M3
Pro (5 P + 6 E cores), 18 GB, shared with other agents all night (load 30-90 in the first session; timings below say when noisy).

**Ante structure:** none in the postflop trees: the pot is dead money at the flop (the leaf net's spots draw the pot
as 10 bb, whichever antes built it). The standard spots of `results/refactor_phase2_2026-12-16/3way/inputs` are
9 bb = 3 x 2.5 bb + SB 0.5 dead + BB ante 1 bb on top of the stack, 97.5 bb behind each.

## The spots (`inputs/`)

| spot | what | threads |
|---|---|---|
| leaf3 | the leafnet3 label tree: Jc7c6d, flop b33, turn and river check or all-in, raises all-in only, cap 2, 16-bit, suit isomorphism; BB / CO / BTN ranges (399 / 328 / 150 hands on the board), pot 10 bb, 60 bb behind (SPR 6); 104,658 decisions, 227,599 terminals, 799 rivers, 265 MB | 1 (as a data worker) |
| leaf3_c10 | the same, 10 iterations, one check and the hand EVs read at the end (a label spot is 30 iterations with 3 checks) | 1 |
| leaf3_turnbet | the same with a turn bet of 75 % (the heads-up net's tree) | all cores |
| flop_srp3_small, turn_srp3, turn_srp3_icm, river_srp3 | the standard 3-way spots of the 2026-12-16 kernel stream (a normal 3-way SRP flop with b50, turn and river spots, one ICM) | all cores |

## Where the time goes (leaf3, one thread)

`crates/theta-api/examples/multiway_profile.rs` (solver iterations timed, then every terminal evaluation of one walk
per traverser timed by kind), `sample` on the running example, and `multiway_kernel_bench` for the kernels alone:

Main, one run on a loaded machine (load changed during it, so the shares are approximate):

| terminal kind | evaluations per iteration | us per evaluation | ns per traverser hand | s per iteration | share of an iteration |
|---|---|---|---|---|---|
| fold (one left) | 93988 | 21.49 | 73.1 | 2.020 | 8.3 % |
| showdown, all in | 116598 | 70.41 | 231.9 | 8.209 | 33.8 % |
| showdown, opponent folded | 244807 | 46.00 | 153.8 | 11.260 | 46.4 % |
| showdown, traverser folded | 109589 | 18.79 | 63.5 | 2.060 | 8.5 % |
| all terminals | 564982 | | | 23.549 | 97.1 % |

- **The terminal kernels are most of an iteration** (about 70-97 % depending on the run and the load): showdowns with one opponent folded (`two_way`, payoff by the
  live opponent's class) first, 3-way all-ins (`sweep_u`) second, folds and the folded traverser (`two_way` with a
  constant payoff) last. The walk (regret matching, 16-bit decode and encode of the regrets and strategy sums, dealing
  cards, scratch buffers) is the rest; allocation in the walk is a few percent (mimalloc; a per-thread free list was
  measured at most 1 % in refactor phase 2 and is not used).
- **A best-response check cost about 3 iterations** (77.2 s against a fastest iteration of 24.3 s, one run, noisy).
  `Game::exploitability` walked the tree twice per player (average strategies, then best response), and every opponent
  strategy is the average one, which almost never has exact zeros, so no subtree is skipped (an iteration's current
  strategies prune many). At a check every 10 iterations that is roughly a quarter of a spot.

## What changed (all bit-identical)

CPU time saved by each step, on turn_srp3 and flop_srp3_small (4 iterations): medians of 5 paired rounds,
`kernel/per_change_summary.txt` from `per_change.sn`. Load was 20-33, so every number is noisy, but the pairs agree.
A/B, C/D and F/G were built together, so those splits are not measured in whole solves. The kernel column is from
`multiway_kernel_bench` (4 pairs; it times the unchanged reference kernel in the same process).

| change | what | turn | flop | kernels alone |
|---|---|---|---|---|
| A. routes | `Terminal::route` / `Ctx::routes`: which kernel a terminal runs, and its payoff cells, worked out once per (payoff table, traverser) at build instead of ~45 payoff-code lookups per terminal evaluation | A+B 5.0 % | A+B 17.7 % | not visible there |
| B. rows | `sweep_u`'s card rows carry the other opponent's reach of the same combo and the combo's strength (two gathers fewer per row entry); class lookups branch-free | (with A) | (with A) | 3-way all-ins +7 % |
| D. one-walk check | `Game::exploitability`: average values and best responses in one walk per player (`values_both`); the opponents' reaches, so every terminal's value, are the same in both, so each terminal is evaluated once | C+D 2.3 % | C+D 22.4 % | not visible there; one leaf3 check 77.2 s -> 31.0 s (all changes, one run each) |
| E. group sums | `sweep_u` reuses a strength group's 52-term sum (a chain of dependent adds) and the "stronger" masses when no opponent hand changed class since the last group | 2.3 % | 1.8 % | 3-way all-ins +9 % |
| F. constant payoffs | `two_way`'s per-hand value generic over a constant payoff (folds): no per-entry test | F+G 4.6 % | F+G 3.4 % | folds +6 %; 3-way all-ins -7 % (code not touched, probably its layout) |
| G. one decode | the 16-bit regrets a traverser's decision decodes for its strategy are reused by its update (`current_strategy_decoded` / `update_decoded`) | (with F) | (with F) | not visible there |
| H. hand EVs | the hand EVs after a solve come from the last check's root values (`Game::exploitability_values`, `hand_evs_from`, `run::Outcome::root_values`): no extra walk per player | 1.5 % | 32.1 % | not visible there |

**Dropped: C**, branch-free class lookups in `two_way`: about 1 % on the kernels (pairs 1.00 0.99 1.02 1.04), under the
2 % bar for keeping a change. The A/B below was measured with it still in.

No unsafe. The public evaluators (`Terminal::eval`, `Game::exploitability`, `Game::hand_evs`) keep their signatures.

## Bits

- The solve A/B hashes the whole JSON answer (EVs, gains, every hand's EV, convergence, strategies) without its timing
  fields: all 36 answers (6 spots, 3 rounds, 2 builds) have the same hash on main and on the branch (with C);
  TIP_BITS
- `multiway_profile` prints a fingerprint of every decision's stored regrets and strategy sums after the iterations:
  main and the branch both `1447595f5f79a5d5` after 3 iterations of leaf3, and the same EVs and gains to the last
  digit (`profile/`).
- Tests: `showdown::tests::sweep_u_embedded_rows_same_bits` (200 random rivers, ranges, reaches with zeros and
  payoffs: `sweep_u` against its own old loops, bit for bit), `crates/theta-api/tests/multiway_speed.rs` (routed
  against per-evaluation routing, one-walk against two-walk exploitability, hand EVs from the check against their own
  walk; chip EV turn and ICM river), the existing multiway tests, golden_api and golden_cli unchanged.

## Solves (A/B against main)

`ab.sh BASE NEW OUT 3` in one session of the benchmark lock (`scripts/bench.sh lock --quiet`), base and new alternating
per spot and round, fresh process each.
**Every pair is noisy** (load ~30-80). Compare CPU time, not wall. The first leaf3_c10 pair is left out: tests ran beside
its main run. flop_srp3_small (4 iterations) and leaf3_turnbet (2 iterations) are mostly checks and hand-EV walks, so their
savings are not iteration speed; turn_srp3 and leaf3_c10 are closer to a real solve.

| spot | pairs | main wall s | new wall s | main CPU s | new CPU s | CPU change | per-pair CPU ratio | peak RSS MB main / new | answers |
|---|---|---|---|---|---|---|---|---|---|
| leaf3_turnbet | 3+3 | 37.10 | 16.10 | 354.5 | 151.4 | -57 % | 0.43 / 0.43 / 0.43 | 1403 / 1404 | same |
| flop_srp3_small | 3+3 | 4.14 | 2.18 | 38.2 | 15.7 | -59 % | 0.40 / 0.41 / 0.42 | 518 / 519 | same |
| turn_srp3 | 3+3 | 7.21 | 7.84 | 71.7 | 61.6 | -14 % | 0.86 / 0.86 / 0.88 | 50 / 52 | same |
| turn_srp3_icm | 3+3 | 5.51 | 4.58 | 52.7 | 45.6 | -13 % | 0.85 / 0.87 / 0.86 | 55 / 57 | same |
| river_srp3 | 3+3 | 0.41 | 0.37 | 3.5 | 2.8 | -20 % | 0.82 / 0.85 / 0.78 | 17 / 19 | same |
| leaf3_c10 | 2+2 | 178.26 | 136.81 | 169.5 | 125.1 | -26 % | 0.77 / 0.71 | 292 / 292 | same |

### Wall time on all cores (turn_srp3)

TABLE_WALL

## Dropped or not done

- Rewrites that reorder sums (vectorising the per-hand accumulation over the row entries, or summing a group's 52
  cards in parallel lanes) change the last bits; the brief is bit-identical, so not tried.
  Under ARCHITECTURE principle 8 they would be allowed with the accuracy bars; the per-hand loop's dependent adds
  bound it at ~3 cycles per row entry against ~12 measured, so there is room there if last-bit changes are accepted.
- Unchecked reads in the kernels: `multiway` is not on the unsafe gate's module list; the bounds checks are predicted
  and cheap next to the gathers.
