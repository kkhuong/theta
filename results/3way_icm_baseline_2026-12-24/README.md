# 3-way solves with suits reduced: wrong answers, the cause and the fix (2026-12-24)

Branch `theta-3way-icm-baseline`, from main at cc7a4871.

**What was wrong.** 3-way solves under ICM, tournament ICM, satellite, bounty and FGS payoffs that started on the flop or
turn with suits reduced (`isomorphism`, the default) converged on a wrong answer and reported a small part of the error.
True gain at the last check, 13 boards: 1.3 to 4.5 % of the pot's worth with stacks of about one pot, 2 to 9 % with two to
six pots, 26 to 40 % with ten. 3-way chip EV had the same fault, later and smaller.

**Fixed.** The gain a reduced tree reports is now its gain on the full tree, to 4 decimals in all 72 rows measured, and
suit twins are equal to the bit. No time lost.

**2-way postflop is not affected.**

## Cause

A tree with suits reduced solves one of two twin cards and reads the other's values with the suits swapped. That is the
real game only while hands that are each other's mirror (suit twins) play alike. They should, by symmetry, but:

1. their values are rounded apart in the last bit (terms added in another order; 16-bit rows dithered by hand index), and
   nothing in 3-player CFR pulls them together again: the gap grows for as long as the solve runs;
2. tournament payoffs were whole equities in f32 (15 $ where the pot is worth 2 $), so the first gap was larger and the
   drift was over within 100 iterations.

The reduced tree's own best response assumes twins play alike too, so it cannot see any of this.

Taking the equity off alone, the fix first proposed, only delays it (`raw/baseline_only.txt`; reported / true, % of the pot's worth):

| Ks 8s 4d 7d, satellite, f32 | 300 iterations | 1,000 | 3,000 |
|---|---|---|---|
| equities net, twins free | 0.032 / 0.033 | 0.008 / **0.154** | 0.003 / **0.172** |

## What changed

- **Payoffs are net under every model** (`PayoffModel::new`): each player's lowest value when the hand is checked down is
  taken off in f64 before the f32 table is made. `Game` adds it back in every function that returns an EV (`ev`,
  `best_response`, `exploitability`, `hand_evs`, `node_ev`, both GPU backends' `exploitability`), so a reader cannot forget
  it: the root EVs, hand EVs, nodes, lines, loads and the GPU's answers need no change of their own.
- **Suit twins are kept equal** (`tree::Twins`): after every update of a decision where a swap still holds, the first
  twin's stored regrets and sums are copied to the others, after the 16-bit rows are written. Trees without left-out
  cards (rivers, full trees, node locks, MCCFR) have no twins and keep their bits.
- **GPU** (Metal and CubeCL): one small kernel, `tie`, after `rm` and `avg`, launched only for trees with twins.
- **Saves** say `suit_twins: equal`; a file without it is refused. Nothing older has to open before the release.

Enforce or measure? Enforcing costs nothing measurable and makes the reported gain the true one, so no second, honest
gain has to be computed.

## Results

No ante anywhere: the dead money is the pot (10 chips). SB / BB / CO, ranges and bets in
`crates/theta-api/tests/iso_true/mod.rs`; ICM payouts 40/25/15/10/6/4 $ with stacks of 20, 45 and 110 out of the hand;
satellite 4 seats of 100 $; progressive bounties 12/4/7/5/5/9 $, half paid at once; FGS depth 1; tournament ICM 15 prizes
and 15 stacks at other tables. Gains in % of the pot's worth (chip EV: of the pot). All rows: `raw/true_gain.txt` (`run.sh`).

ICM, 16-bit (the default storage):

| board | stacks | iterations | before: reported | before: **true** | after: reported = true |
|---|---|---|---|---|---|
| 9s 6s 5d 2d | 12 / 15 / 10 | 1,000 | 0.19 | **1.27** | 0.003 |
| 8s 6s 5s 2s | 12 / 15 / 10 | 1,000 | 0.66 | **4.12** | 0.002 |
| Js 8s 4s 7d | 20 / 30 / 25 | 1,000 | 1.06 | **2.26** | 0.003 |
| 7s 7h 7d 2c | 20 / 30 / 25 | 1,000 | 1.32 | **7.42** | 0.008 |
| Ks 8s 4d 7d | 50 / 35 / 60 | 1,000 | 2.30 | **9.03** | 0.005 |
| Ks Kh 4d 7c | 12 / 100 / 45 | 1,000 | 0.62 | **3.88** | 0.011 |
| As Ts 6d 3d | 100 / 90 / 110 | 1,000 | 6.50 | **25.65** | 0.023 |
| Ks 8s 4s 7s | 100 / 90 / 110 | 1,000 | 8.43 | **39.75** | 0.012 |
| 9s 7s 5s | 12 / 15 / 10 | 300 | 0.66 | **4.50** | 0.004 |
| Qs Qh 3d | 20 / 30 / 25 | 300 | 0.46 | **3.67** | 0.022 |
| Ks 8s 4d | 50 / 35 / 60 | 300 | 1.14 | **9.25** | 0.019 |
| 8s 8h 8d | 12 / 100 / 45 | 300 | 1.35 | **8.63** | 0.007 |
| As 9s 4s | 100 / 90 / 110 | 300 | 10.75 | **36.91** | 0.044 |

Every model, Ks 8s 4d 7d, 50 / 35 / 60, 1,000 iterations, true gain before (reported) and after:

| | f32 before | f32 after | 16-bit before | 16-bit after |
|---|---|---|---|---|
| ICM | 6.36 (0.49) | 0.004 | 9.03 (2.30) | 0.005 |
| satellite | 4.98 (0.59) | 0.007 | 9.39 (3.64) | 0.006 |
| bounties | 6.00 (0.48) | 0.005 | 8.83 (1.64) | 0.006 |
| FGS | 6.06 (0.48) | 0.005 | 8.89 (2.61) | 0.005 |
| tournament ICM | 4.46 (0.33) | 0.006 | 6.51 (1.73) | 0.005 |
| chip EV | 0.009 (0.009) | 0.006 | 0.006 (0.006) | 0.006 |

**3-way chip EV before.** Five flops at 100 iterations: reported = true. At 300 iterations at most 0.059 % of the pot
unreported (9s 6s 5d 2d, short: 0.016 against 0.075); at 1,000, 7s 7h 7d 2c 0.18 against **1.38**, 9s 6s 5d 2d 0.005 against 0.19; at
2,000, Ks 8s 4s 7s 50 / 35 / 60 0.013 against 0.11 (`raw/chip_ev_before.txt`). A solve that stopped at the default 0.3 % target early is right.

**Time**, Xeon 2.1 GHz, 4 threads, Ks 8s 4d 7d, 60 iterations, five rounds in turn, median ms per iteration (`time.sh`, `raw/times.txt`):

| | before | after | |
|---|---|---|---|
| ICM, 16-bit | 24.8 | 24.1 | -3.1 % |
| ICM, f32 | 22.6 | 21.9 | -3.3 % |
| chip EV, 16-bit | 20.0 | 19.7 | -1.3 % |
| chip EV, f32 | 17.4 | 17.3 | -0.1 % |

The flop Ks 8s 4d (three rounds, first 2 and 20 iterations, `raw/times_flop.txt`): single runs scatter by about 20 %, the medians by -15 to +24 % at 2 iterations and
-8 to +6 % at 20, with no direction. A cost of a few percent on flops could hide in that. There is no compact storage in 3-way.

Memory: 8 bytes more per decision.

**Long runs after the fix** (`raw/long_after.txt`): ICM and chip EV at 2,000 and 5,000 iterations, Ks 8s 4d 7d in f32 and 16-bit and 7s 7h 7d 2c in 16-bit: 0.001 to
0.004 % of the pot's worth, reported = true, twins equal to the bit. The flop 9s 7s 5s (12 / 15 / 10, 16-bit) at 2,000: 0.0005 % under ICM, 0.0003 % in chip EV, the same.

## The same fault elsewhere

| where | answer |
|---|---|
| **2-way postflop**, ICM, satellite, bounties | **not affected**: 106 rows (`raw/true_gain_2way.txt`; 13 boards, stacks 12 to 100, f32 and 16-bit, up to 1,000 iterations), true gain within 0.0003 % of the reported one. Also in the first runs: up to 5,000 iterations, a pot tiny against the equities (16-bit reported 0.033 for a true 0.022: too much, not too little), the low-memory last iterate, and CubeCL in f32 on one turn (1,000 iterations). It pays whole equities in f32 too; twins do not run away there |
| 2 and 4 players in the multiway engine | the same code, fixed and tested. Before the fix not wrong on the small 4-way spots tried |
| `realize3.rs` (3-way leaf-net labels, chip EV, 16-bit) | the same engine, now fixed. Its solves stop at a target after few iterations, where chip EV had not drifted; labels were not measured again |
| `postflop_report` and the other reports, theta-pio | 2-way engine; theta-pio has chip EV only |
| theta-hrc | file formats, no solver |
| preflop solvers | by reading: no tree is reduced by suit; one strategy per hand class or per bucket, so twins cannot part |
| bunching | folded ranges must be suit-symmetric (checked), and `theta-bunching-suit-twins` makes the weights of twins equal to the bit with more than three folded players. 3-way with bunching: measured by the review, below |

What else could part twins in the 3-way engine: node locks and ranges that treat suits differently turn the reduction off (locks: always; ranges:
for that swap), so no hand is tied over a real difference (test `suits_that_differ_are_not_tied`; rake is the same for every suit); averaging and the predictive variants play from tied rows, and their predictions are tied where they are used.

## Earlier results and saved solves

- **Results folders with 3-way tournament flops or turns on reduced suits: only `3way_icm_gpu_2026-12-24`** (branch
  `theta-3way-icm-gpu`): its `turn_iso_icm`, `flop_pko` and the ICM bench flops. Its kernel checks and timings stand; the EVs and gains of those solves do not.
- Not affected: `multiway_2026-12-14`, `refactor_phase2_2026-12-16`, `multiway_kernel_2026-12-16`, `refactor_phase6_small_2026-12-17`,
  `3way_speed_2026-12-21`, `experiments_2026-12-14`. Their ICM turn is Ks 8d 4c 7h (no two suits alike, nothing is reduced), the rest are rivers.
- Solve again: any 3-way tournament spot from the flop or turn on a board with two suits alike, made before this change.

## Tests

- `crates/theta-api/tests/multiway_iso_true_gain.rs` (19 tests and the measuring run, 5 minutes of CPU): true gain = reported gain and bit-equal twins on 12 spots
  (two-tone, monotone, paired, trips; stacks 10 to 110; every model; f32 and 16-bit), 2 and 4 players, EVs against whole-equity payoffs on
  the full tree (root, hands, nodes, lines), EVs adding up to the prizes, every model through the baseline, saves. The 12 spots and the baseline test fail on main.
- `crates/theta-postflop/tests/iso_true_gain_2way.rs`: the same for 2-way.
- `gpu3_cubecl_suit_twins_are_tied_on_the_device` reads the device's own rows; without the `tie` launches 117,113 of 189,247 sums differ. Its name puts it in `gpu.yml`'s list.
- `check_twins` (GPU against CPU): its low-memory bar held an unconverged last iterate to 0.2 % of the pot, and the CPU's own reduced and full trees are now
  0.41 % apart there (either alone moves as much under a 1e-6 change). It uses the CPU's band now, and runs on the CPU too.
- Golden `postflop_multiway`: only memory and file sizes moved (8 bytes a decision). No golden holds a 3-way tournament flop or turn.

Run: theta-postflop's CPU suite and theta-api's `multiway_*`, `audit_postflop`, `golden_*`, `realize`, `icm_ev_units`; theta-cli. On software Vulkan
the tie test. The Metal shader's `tie` compiled as C++ (`metal_tie/`), and the crate type-checked for macOS, tests included. On the Mac: the `gpu3_` tests (below).

## Merging

Conflicts at 2026-12-24 07:00 UTC (no others with the train's branches):

- `theta-bunching-suit-twins`: golden `postflop_multiway.json` too. Take its version, then record it again: only memory and sizes may move.
- `theta-reference-solver`: golden `postflop_multiway.json`. Record it again.
- `theta-3way-nodelocks`: `multiway/solver.rs`, a doc comment, and `docs/design/gpu_multiway_2026-12-21.md`. Keep this branch's functions and add its sentence on locked rows to `best_response`.
- `theta-3way-icm-gpu`: both sides stay in every hunk (the design note's bullets too). `gpu_multiway.rs`: `pipes` holds seven pipelines with `&self.tie` last, next to `pairs` and `pair_slots`.
  `gpu_multiway_plan.rs`: the `tie` ranges, then the `pair` ranges. Then:
  - `examples/gpu3_common/mod.rs` (a conflict since the review): keep `symmetric_range`, the class `turn_iso` and the line that picks its ranges; everything else from that branch;
  - `impl Dispatch for Calls` (its test) needs `fn tie(&mut self, _: &Params) {}`;
  - `gpu_multiway_brute.rs` compares whole equities: use `x[trav] - g.ctx.add_back[trav]`, a floor of `1e-9 * mass * worth` under `top`, and hold
    the gap to the pot's worth (1e-6, f32 5e-6) instead of the now smaller net value;
  - `gpu3_cubecl_pairs_suit_twins` in f32 reads 0.2022 % of the pot's worth against a bar of 0.2 at 40 iterations. Rounding, not a fault:
    0.04 to 0.20 % under 1e-6 moves, 0.009 % at 200 iterations. Give f32 0.4.
- **`theta-cpu-speed-1223` with `theta-3way-icm-gpu`, without this branch:** `needs_pairs` must match
  `Route::Semi { .. } | Route::Folded { .. } | Route::General`. As it is it does not compile, and with `Semi` alone the GPU refuses ICM games.

Trial merge with `theta-cpu-speed-1223` and `theta-3way-icm-gpu`, resolved so: all of `multiway_iso_true_gain` on the new river walk, cpu-speed's `river_phases`,
theta-postflop's multiway tests; on software Vulkan in f32 ICM and satellite solved on the GPU (100 iterations: reported = true, 0.2377 and 0.1934 %), the
operation's payoff tests, the sum from the rules, the pair tests but `streets`, and the chip-EV 3-way tests but the flop (too slow there) and the low-memory
twins: in f32 their gain is 0.92 % of the pot from the CPU's full tree against a bar of 0.71 (0.26 against 0.2 without the `tie` launches), an unconverged last iterate
whose gains are 2 to 4 % there; at 150 iterations two of three GPU runs end at 0.4 to 0.5 %, as most of the CPU's do; the third spikes to 2.0 %, as 1 of 6 CPU runs on the reduced tree (9.4 %) and 2 of 6 on the full one (1.2 and 2.2 %) do.
f32 is not a mode Theta uses; the double-float run is the CUDA check below.

## Not checked

- **Metal**: the `gpu3_` tests pass on the Mac at eb31887f (36 passed, none skipped; branch `theta-mac-checks-1224`). No kernel changed since, but `check_twins`' low-memory
  bar did, so run them once more; clippy and the timings are still owed:

      cargo test --release -p theta-postflop --features gpu --lib -- gpu3_ gpu_multiway --nocapture
      cargo clippy -p theta-postflop --features gpu --all-targets
      for c in river turn_iso label; do cargo run --release -p theta-postflop --features gpu --example gpu3_bench -- $c; done

  `gpu3_suit_twins_are_tied_on_the_device` must run, not skip; `turn_iso` (the only bench class with suit twins, added by the review:
  the others' ranges are random by combo, so nothing in them is reduced) should cost no more than on main
  with this branch's `examples/gpu3_common` copied in.
- Public CI (the merge's gate). CUDA, 3-way with bunching, flop timings and the full workspace suite: done by the review, below.

## Review (2026-12-24, by a session that did not write the branch; commit reviewed 8bfbfdce)

**The fix holds.** Read in full (engine, both GPU twins, plan, saves, tests, docs) and run. The review's own changes are listed last; nobody else has read them.

**The fault and the fix, by an independent check** (`crates/theta-api/tests/review_suit_twins.rs`: its own suit maps, its own walk of the full tree, its own baseline; it
builds on main too). 24 spots (8 turn boards, 6 flops, 2 rivers; stacks 9 to 100, equal and unequal; ICM, satellite, progressive bounties, chip EV; f32, 16-bit, low memory; `raw/review_true_gain.txt`), % of the pot's worth:

| | main: reported | main: true | branch: reported = true |
|---|---|---|---|
| 7s 7h 7d 2c, 20 / 30 / 25, ICM, 16-bit, 1,000 iterations | 2.39 | **9.0** | 0.011 |
| 9d 6d 4d 2d, 100 each, satellite, 16-bit, 1,000 | 13.9 | **33** | 0.003 |
| Ah 9h 7c 5c, 100 each, ICM, 16-bit, 1,000 | 6.1 | **32** | 0.010 |
| 4c 4d 4h, 100 / 60 / 80, ICM, 16-bit, flop, 300 | 1.9 | **9.0** | 0.38 |
| Td 6d 5h 2h, 14 / 9 / 21, ICM, low memory, 1,000 | 0.07 | **2.7** | 0.043 |
| 9d 6d 4d 2d, 12 / 10 / 12, chip EV, f32, 1,000 | 0.012 | **0.12** | 0.004 |

On the branch the two agree to 4 decimals in every row, whichever of the suit maps the answer is read through; on main the true gain depends on the map.
Boards with nothing to reduce and rivers read the same on both. Deep trips converge slowly (0.38 % at 300 iterations), but what is reported is true.

**What tying could hide:** nothing found. Ranges that treat two suits differently (one player's, on trips and monotone boards), nodelocks (they turn the reduction off, timed ones
too) and pcfr+, apcfr+, apdcfr+, cfr+, dcfr-pf all report the true gain (`raw/review_odd_cases.txt`). A folded range that is not suit-symmetric is refused.

**3-way with bunching:** reported = true with 1 and 3 folded players (counted exactly); with 5 (sampled weights, not equal for twins) at most 0.0016 % of the pot's worth apart, 0 on the trial merge, which has
`theta-bunching-suit-twins` (four spots).
**A second fault, on main, that this branch removes:** the bunching model does not keep a deal's weight from street to street, so whole equities biased every tournament solve with bunching from the flop or turn,
on any board: Ts 8h 4c 3d under ICM, 60 / 50 / 70, 5 folded: 0.019 reported, 0.16 true; the branch 0.021 and 0.021. 2-way pays whole equities still: every prize 100 $ larger moves its EVs by up to 0.22 % of the pot's worth with 6
folded players (it should be 0), so by some 0.04 % at usual equities. Small, not fixed here.

**The two misses on software Vulkan are rounding.** Compensated f32 leaves the CPU at once (0.0135 % by iteration 5); the same kernel in double-float on CUDA is within 0.00001 % there and 0.01 % at 40, and passes both checks
(ICM 0.047 / 0.071 against 0.2; low memory 0.019 / 0.064 against 0.21 / 0.71). One GPU step from the CPU's state is right to 1e-4 of a decision's largest regret at worst, 1e-6 rms, on reduced and full trees
alike. Noise of that size in the CPU's own regrets parts two low-memory CPU solves by up to 1.27 % in gain (GPU: 0.92), and two ICM ones by up to 0.12 % in EV and 0.21 in gain in 24 runs (GPU: 0.20 and 0.16).
In the merge: with `THETA_GPU3_DF=0` only, 0.4 for the ICM check, and 1e-5 instead of 1e-6 for the moves that make the low-memory band. The double-float bars stay as they are.
(`raw/review_f32_band.txt`, `raw/review_f32_noise.txt`, `raw/review_cuda/tests_band.txt`)

**CUDA** (RTX 2000 Ada, $0.09; this branch and `theta-3way-icm-gpu` 82733e9d merged on main): 33 of 33 3-way tests, the operation's payoff tests, the sum from the rules. Chip EV: same state hash as before without twins; `turn_iso`
18.4 ms an iteration before, 18.9 after (three runs each, 18.4 to 19.2).

**Time on flops**: seven rounds in turn, 4 threads, Xeon: -0.8, -0.7, -0.2, +0.5 % on four flops, -0.3 % on a turn (`raw/review_times.txt`). No cost to see.

**Planted errors:** 12 of 15 were caught. Not caught: the predictive variants' own `tie`, a baseline taken off after rounding to f32, and a loader that takes a file without `suit_twins` (the text said a test covered it).
Tests added for the three; each fails on its error. One more, a single pass in `Twins::new`, changes nothing on these boards.

**Trial merge** with `theta-merge-train-20261224` (6b9cdc1f) and `theta-3way-icm-gpu` 82733e9d: conflicts and fixes as listed under Merging; golden `postflop_multiway`: only memory and sizes move.
`multiway_iso_true_gain` (20) and `review_suit_twins` pass there, with cpu-speed's river walk.

**Checks:** whole CPU workspace suite at 8bfbfdce 1,769 passed, 0 failed; macOS (default and `gpu`) and Windows (default and `gpu-cubecl`) type-check with tests; no warning or clippy finding on changed lines.

**Changed by the review (unread by anyone else):** the three tests above and `review_suit_twins.rs`; bench class `turn_iso`, because no class had suit twins and the Mac timing asked for above would have measured
nothing; the bunching note in `docs/reference/multiway.md`; this README. No engine code changed.

`run.sh` as written no longer builds "before": the test file now uses functions main lacks. `review_suit_twins.rs` does build there (`measure`, `time`).
