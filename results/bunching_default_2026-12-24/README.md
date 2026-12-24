# Bunching on by default (2026-12-24, branch theta-bunching-default)

The cheap method (`marginal`) is on wherever a two-player postflop solve knows who folded before the flop and with what
ranges. `none`, `separable` and `exact` stay. The method and its accuracy: `results/bunching_more_spots_2026-12-23` (35 flops:
ignoring bunching loses 0.4-4.4 % of the pot against a perfect opponent, `marginal` 0.02 % on average and 0.07 % at worst).

**Settings of every run here:** BTN / CO / U8 against BB pots, the folds of Theta's 8-max charts (GTO Wizard ChipEV, equal
stacks, BB ante 1bb), no ante after the flop (dead money in the pot), one bet size a street (33 / 66 / 75 %), raises all-in, cap
3, DCFR in f32. Targets: river 0.1 %, turn 0.2 %, flop 0.3 % of the pot. Exact spots: `crates/theta-api/examples/bunching_default_check.rs`.

## Who knows the line

| Entry point | Without a setting |
|---|---|
| `postflop_solve` (API, CLI, MCP), both ranges from one saved GTO Wizard file at the line that closes the betting | on |
| `postflop_solve`, typed ranges | off, the answer gives the reason |
| `postflop_solve` with `bunching` and no `method` | on (`marginal`) |
| `postflop_report`, `postflop_patterns`, auto sizes | as `postflop_solve`, from their spot's arguments; the report names what was used |
| WHY, nodelocks, ladders, turn cards, playing as a model, a loaded save | the setting of the solve they read |
| App: Postflop opened from Preflop or Sims | on, the line's folds |
| App: a typed spot | off until the folded players are chosen (8-max charts by position and depth, or the charts of a 3-bet pot) |
| My Hands | on, 8-max charts by seats and depth, without the seats that folded to a 3-bet; off with the reason for limped pots, a fold after putting chips in, a dead small blind, heads-up |
| Fast pack `mtt-40bb` | on, written in the pack |
| CLI `theta postflop solve` | `--in-pot BTN,BB --depth-bb 20`, `--bunching none, marginal, separable, exact` or JSON |
| `postflop_solve_multiway` | off, the answer says so; `bunching` turns it on (always `marginal`) |
| Flops solved inside a preflop solve (`realize`, the leaf nets) | off: not built, though the line is known there |
| Pio's algorithms, `theta-upi`, HRC mode | off: they promise another program's numbers |
| `scripts/compare_gtow.js` | asks for `none`: GTO Wizard's postflop ignores bunching |

Saves name their method; one from before without a name was solved with `separable` and keeps it. The solve cache keys on
the method, the folded ranges and the counting. A `.cfr` save with bunching used to load without its weights: fixed.

## Cost: 14 spots, without and with

`raw/cpu_*.json`: a 4-core x86 cloud machine, partly shared with other jobs. `../gpu_cloud_bunching_marginal`: an RTX 3090 (CUDA)
and its host's CPU (i7-11700F, 6.8 cores), nothing else running; the table is from there.

| | CPU: time per iteration | CPU: whole solves | GPU: time per iteration | GPU: whole solves | EV sum less the pot, % of the pot |
|---|---|---|---|---|---|
| 5 rivers | 0.85-1.61x (0.1 ms and under) | 0.07 -> 0.07 s | 0.82-1.01x | 2.8 -> 2.8 s | 0 |
| 5 turns | 0.98-1.17x | 1.26 -> 1.54 s | 0.96-1.03x | 6.2 -> 6.4 s | -0.003 to -0.016 |
| 4 flops | 0.95-1.23x | 98 -> 131 s | 0.96-1.07x | 63 -> 64 s | -0.012 to -0.022 |

- **Iterations**: the same on 9 of 14 spots on the CPU, more on 4 (62 -> 77, 187 -> 233 twice, 120 -> 150), fewer on one (96 ->
  77). Exploitability is checked at steps about 25 % apart, so a solve that just misses the target at one check pays the whole next step.
- **Worst class: flops on the CPU**, 1.34x the time in all: 1.1x per iteration and one check more on two of the four.
  On the GPU flops cost the same.
- **Counting the folded cards**: once per flop and set of folds, 0.1-0.25 s for three to six folded players on that machine,
  next to nothing for one. For a single small river, which solves in about 15 ms, that is most of the wait; the next spots on the flop have it for free.
- **Memory**: at most 0.18 MB of weights on a turn and 4.7 MB on a flop; 60-240 MB for a moment while counting.
- **EVs**: per-hand and range EVs stay in chips of the same pot. The two EVs sum to the pot within 0.022 % (the weights of the streets are
  approximate); exploitability is measured against that sum. EQR moves by up to 0.012 (the review's figure).
- **WHY** at a flop's root: 10.2 -> 13.4 s on the biggest tree on the CPU; the same walk, one more table. Its parts still add up.
- **ICM and nodelocks**: the ICM turn and river and a nodelocked river solve as without.

## Fewer deals: 500,000 instead of 4 million

With more than three folded players the cards are counted by dealing them. `raw/samples.csv` (`bunching_samples.rs`, six folded, two
rivers and two turns): a strategy solved with 500,000 deals loses at most 0.005 % of the pot more than its own gap in the 16-million-deal game,
and counting takes an eighth of the time (1.4 -> 0.2 s on 4 cores). `marginal` uses 500,000; `separable`, 3-way solves and older saves 4 million.

## An edited spot keeps its head start

`raw/head_start` (`resolve_bench --bunching`: 8 turns, BTN vs BB 40bb, 0.05 % of the pot; stacks +10 %, -10 %, a bet size): 0.60x
the cold iterations (median of 24; 0.43-1.03x), the same answers within 0.011 % of the pot. Without bunching it was 0.58x (0.88x at worst).
Allowed when both spots have the same marginal weights; before, any bunching refused it, so the default would have lost it.

## Agreement with the CPU

- **CUDA (RTX 3090), Vulkan (Mesa's software device):** rivers, turns, a paired and a monotone flop, an ICM turn, a nodelocked river, in f32,
  low memory, compact and 16-bit: regrets after one iteration 4e-7 to 2.4e-6 apart (0.06-2.5 without bunching).
- **Suit-reduced trees**: a set of dead cards and its suit twin now weigh the same to the bit. Before, sampled counts broke the
  reduction on monotone and paired flops (exploitability 0.629 on the reduced tree, 0.639 on the full one).
- **3 players**: every terminal of a river, a turn and an isomorphic turn within 6e-7 on Vulkan (single-precision sums).
  On CUDA (double-float sums, `../gpu_cloud_bunching_marginal_3way`) 2.5e-7, and after two iterations the solves are 0.000002 % of the pot
  apart (0.7-1.6 % without bunching).
  Over 100 iterations 3-way solves drift apart by themselves: the CPU's own run moves by up to 0.044 % of the pot when its starting weights
  change by 1e-6 (`raw/3way_divergence.txt`), as in earlier 3-way work.
- **Metal**: type-checked, not run (`MAC_CHECKS.md`, item 10).

## Tests

theta-api, theta-study, theta-cards and theta-server in full; theta-preflop's library and push/fold bunching tests; theta-postflop's
library with CubeCL. All pass but one: `realize::tests::gpu_flop_solve_matches_the_cpu` fails on Mesa's software device (the device
loses its buffers), on the branch point (a2ad8c57) with the same message. Goldens re-recorded in their own commits, each with the reason.
Cost of the NVIDIA sessions: about $0.23.

## Not done

- Not run on a Mac, nor on an NVIDIA card through Vulkan.
- `auto`'s device choice treats `marginal` as no bunching (the time per iteration is within 10 %); `theta tune` does not time it apart.
- Reports against other solvers' bunching: none here; the check against postflop-solver is in `results/bunching_2026-12-14.md`.

## Independent review

2026-12-24, by a session that did not write the work. Reviewed: 9b824003e against the merge base 41ec93013, from the code and with new tests.
**The marginal method itself is right. Seven bugs around it, all fixed on this branch.** The fix of the node EVs (1) is the
reviewer's own work; the branch's author read it ("Second reading" below).

### Found and fixed, each with a test that failed before

1. **A node's EVs, equities and weights left bunching out** (found by the WHY review, confirmed; on main too): one river showed OOP 2.102
   for a game worth 2.082, and hands that mix two actions up to 0.11 apart. Theta's readers now use the solver's own walk (`node_chip_evs`, and
   `node_equity` for EQ, in `node_values.rs`); without bunching nothing changes. Pio's commands that weigh hands (`calc_ev`, `calc_results`, ...)
   refuse such a tree. The 3-player readers were right.
2. **3-bet pots from the charts were worse than no bunching.** The charts have folds to an open; seats behind a 3-bettor fold nearly every
   hand. On 8 turns (CO vs BTN and HJ vs CO, 40bb, pot 100, 160 behind; behind the 3-bettor all but QQ+, AK and half of JJ, AQs assumed to fold) a
   strategy solved with the charts' folds there loses 0.37-0.92 % of the pot to a perfect opponent, without bunching 0.13-0.67 %, with those seats left
   out 0.04-0.14 %. They are left out now: My Hands by itself, the app's "3-bet pot charts", `three_bettor` in the API. **The study's 3-bet pots
   were BTN vs BB, where nobody is behind.**
3. **A saved tree without every spot** could pass for a line whose betting is over: the BB still to act was silently not modelled. Now every
   seat must have acted, and the last raise must be answered.
4. **App: "Study the flop" in Sims did nothing after a full-tree solve** (an error in the console; on main too): the closing call's label holds a
   comma. It is the way a flop opens from a preflop line.
5. **App: a position changed after opening a line** left a seat both in the pot and folded. The line's folds are dropped then.
6. `separable`: twin card pairs differed in the last bit (81,264 entries on 8 flops). `marginal`: none of 23 million hand weights.
7. Heads-up lines said "who folded is not known"; a limped and raised pot of the blinds was left out in My Hands.

### Checked

- **The definition**: folded hands dealt one by one, live hands pair by pair: EVs, each hand's EV, best responses and the reported gain within
  0.00002 of the pot's 100 chips on rivers and turns, with rake, ICM, a nodelock, 16-bit and a reduced tree; 3 players on a checked-down turn.
- **EVs that miss the pot by 0.02 %**: `marginal` drops the cross terms between the two hands, and what is dropped does not average out over the next
  card. On a river, or with a weight per pair and up to three folded players, the sum is the pot exactly; the gap grows with the streets to come and the folded
  players (flop: 0.005 % with one, 0.014 % with three, 0.024 % with six). Gains are measured against the sum.
- **Suit twins**: reduced answers written out on the full tree gain there what was reported: 2 players on ten boards (two-tone, monotone, paired, trips, rainbow, turns
  they make) in f32, 16-bit, low memory and compact; 3 players in chip EV on four boards in three storages, 150 iterations. Longer 3-player solves
  drift on main for another reason (`HANDOFF.md`).
- **Long solves on a reduced tree**: Qh7h5h2h, Qh7h5h2c, Kh9h5d2d at 2,000 and 5,000 iterations, `marginal` and `separable`: the gain on the full tree is the one reported,
  to five decimals of 100 chips (0.0001 to 0.0011). `separable` without the last-bit fix (6) as well: it does not drift for two players.
- **500,000 deals**: at most 0.003 % of the pot on four other spots against 16 million. The same bits on 1, 3 and 7 threads.
- **Goldens**: every change but My Hands' and the 3-way bunching steps only adds the `bunching` line. **My Hands' changed top action came from bug 2**
  (the SB 3-bet, the BB folded to it); main's is back. That golden is a 15-iteration solve: solved out, every setting checks 72o 98 % of the
  time. Against the hand's likely folds the charts' BB loses 0.52 % of the pot, no bunching 0.59 %, the BB left out 0.06 %.
- **GPU**: CubeCL on Vulkan (software): heads-up in every storage, ICM, a nodelock, 3 players: pass. The 3-way Metal shader compiled as C++ (the harness of
  `theta-3way-icm-gpu`): 39,738 terminals within 1.9e-7 of the CPU, with and without bunching. The 2-player Metal kernels were read
  against the CubeCL ones, not run. No kernel was changed, so CUDA was not repeated.
- **Nine planted bugs, all caught**: twins not joined, either player's weight or the board's left out, the gain held against the pot, the 3-way board weight,
  unweighted equity, chips and payouts mixed up, a 1 % error in one weight.
- **Costs**, 13 spots on a quiet 4-core machine (`raw/review_cost.txt`): time per iteration 1.07-1.16x on three flops, 1.09-1.23x on turns; the same iterations on 9 of 13, 25 % more
  on 3, fewer on 1. **EQR moves by up to 0.012** (a 3-bet river and a paired flop; turns 0.008), not 0.002: the earlier figure was read without the weights (bug 1).
- **The app** in Chromium at 1280 and 390 px: typed spot, charts, off, a flop opened from a solved line; the badge names the folded seats or the reason; no error, nothing
  overflows.
- **Suites** (Linux, CPU): the whole workspace 1,769 of 1,769, doctests, check-arch, check-docs, secret-scan, path-scan. Clippy: the files the review added have no warning; the rest is `theta-warnings-zero-1`'s.

### By flop type and by stack

`raw/review_variety.csv` (`bunching_variety.rs`): BTN vs BB, single-raised pot of 5.5bb, chip EV, no ante postflop, six folded seats from the 8-max charts (BB ante
1bb), one bet size and the all-in, to 0.3 % of the pot, a quiet 4-core x86 machine. Both answers are then put into the finer game (`separable`, 4 million deals);
"lost" is what perfect opponents gain there, the mean of the two players, % of the pot (0.2-0.3 of it is the solve's own gap).

| | Cells | Time per iteration | Whole solves | Lost without bunching | Lost with `marginal` | Of it over its own gap, at most |
|---|---|---|---|---|---|---|
| rainbow | 4 | 1.15-1.26x | 1.10x | 1.02-4.28 | 0.25-0.31 | 0.015 |
| two-tone | 4 | 1.13-1.28x | 1.18x | 0.52-2.42 | 0.26-0.31 | 0.017 |
| monotone | 4 | 1.04-1.23x | 1.17x | 0.45-1.82 | 0.25-0.31 | 0.016 |
| paired | 4 | 1.11-1.16x | 1.13x | 0.60-2.23 | 0.28-0.30 | 0.012 |
| trips | 2 | 1.02-1.12x | 1.03x | 0.77-1.45 | 0.24-0.29 | 0.016 |
| 10bb | 5 | 1.12-1.26x | 1.23x | 0.45-1.02 | 0.24-0.29 | 0.016 |
| 25bb | 4 | 1.04-1.25x | 1.17x | 0.81-1.65 | 0.28-0.30 | 0.006 |
| 50bb | 5 | 1.02-1.28x | 1.13x | 0.95-1.45 | 0.29-0.31 | 0.015 |
| 100bb | 4 | 1.11-1.17x | 1.09x | 1.82-4.28 | 0.30-0.31 | 0.017 |

**No flop type or stack where the default is a bad choice**: 1.13x the time over all 18, the same iterations on 7, more on 4, fewer on 7. Ignoring the folds costs more the deeper the stacks.
Covered: high and low flops of each type (Ah8d3c, 7h6d4c; QhJh7c, 8h4h2c; Kh8h4h, 7h6h3h; KhKd5c, 9h9d4c; 5h5d5c), each flop at two or three of the four stacks. Not covered: every flop at every
stack; 3-bet pots, other positions and ICM by type and stack; turns and rivers beyond the 13 spots above; the GPU's time by type and stack. The ranges
are two sets (under and over 40bb), not one per stack; `separable` is the judge, itself a model.

### The last iterate's spikes (`low_memory`, `compact`)

The Mac's one new failure, `split_matches_the_cpu_with_marginal_bunching`, was such a spike at the test's only stop. Its first fix, the median over five stops, **could hide a real
fault**: a kernel that loses half the rivers' rows once, at iteration 90 or at one stop, passed it (the old test caught both). The test now keeps stop 100 and takes the
median over five games whose weights differ by 0 to 8 x 2^-23: a spike goes, a fault stays. Of twelve faults planted in `low_memory` eleven are caught, and in either storage every one the old test caught. What none of the three versions
sees: half the rivers stuck after iteration 60, and in `compact` wrong weights on part of the rivers (the same spots in `low_memory` catch those). On the Mac's own logs every Metal route passes at stop 100 (medians at most 1.28, limit 1.39); a run there is owed. CubeCL on software Vulkan passes on all spots, the two
flops included; one of its five two-tone games spiked (1.63 against the CPU's 0.44) and the median held.

**Can a user get a spike?** Only when a solve stops at its iteration or time limit in these two storages, and then the spike guard goes on. CPU, six turns, four
nudges each, a check every 10 iterations, every limit from 60 to 500 (1,080 per row; "in a spike": over 3 times the best check so far and 0.5 % of the pot above it):

| | Limit hits a spike | Worst there, % of the pot | After the guard | Worst | Not flagged |
|---|---|---|---|---|---|
| `low_memory`, bunching | 4.2 % | 16.9 | 0.4 % | 2.0 | 0 |
| `low_memory`, without | 2.4 % | 20.0 | 0.3 % | 3.3 | 0 |
| `compact`, bunching | 5.0 % | 14.5 | 0.5 % | 2.1 | 0 |
| `compact`, without | 3.5 % | 15.5 | 0.3 % | 3.7 | 0 |

What is left is flagged (`accuracy_warning`). A solve that reaches its target never ends in one, and the usual f32 storage answers with the average strategy, which falls steadily. With bunching they are about one and a
half times as frequent on these turns; why is open.

### Open

- **The CPU speed work does not reach bunched solves**: `theta-cpu-speed-1223`'s river walk (turns 25-41 % less time) and dead-card rivers both step aside when a solve has
  weights. Right answers, but with bunching on by default the default solves lose both. The river walk could take `marginal` weights: one factor per
  hand at each terminal.
- Settings kept for older saves (`bunching::of_a_save`, 4 million deals): Theta is unreleased, so they can go.
- 9 and 10 players: the seats before U8 are left out, not modelled.
- Merging: see "Merging" below.
- Metal checks owed: item 10 of `MAC_CHECKS.md` (once more with the comparison of the second reading): run at 0a1edcb7, all pass but the test above and a WGSL case that Macs no longer use; `marginal_bunching` once more with the new
  comparison.
- Noted, not studied: why bunching makes the last iterate's spikes likelier.

### Merging (trial, 2026-12-24)

| With | Conflicts | How |
|---|---|---|
| The READY branches of that night | `runpod.sh`, goldens `postflop_report.json`, `ops_json.txt` | `runpod.sh`: the same fix twice, keep main's line; record the goldens again (the report's keys are only in another order) |
| `theta-reference-solver` | also `.gitignore`, `gpu_cubecl.rs`, golden `postflop_multiway.json` | it conflicts with main's own GPU work as well: resolve that first |
| `theta-gpu-speed-1224` | `gpu_cubecl.rs`, `gpu_multiway_cubecl.rs`, `gpu_subtree.rs` | by hand, both change the terminals; run the CubeCL and CUDA bunching tests again |
| `theta-dead-rivers-test-bars-1223` | `ops_json.txt`, `gpu/bounds.rs`, `gpu_subtree.rs` | keep both; `unmerge_dead_rivers` lands in `restore_bunching`, where it belongs |
| `theta-fgs-auto-depth` | `ops_json.txt` | record again |
| `theta-why-hands-check` | `ops_json.txt`, `operations.md`, `myhands.rs` | generate the first two; keep both in `myhands.rs` |
| `theta-3way-icm-gpu` | `postflop.rs`, `multiway.rs`, the 3-way CubeCL kernel and its checks, docs | by hand, and see the warning |

**Silent trap with `theta-3way-icm-gpu`:** `gpu_multiway_plan.rs` merges without a conflict, and the merged code no longer refuses bunching
on the GPU, but that branch's new `pairs` kernels (tournament payoffs) read the reaches without the weights. A 3-way ICM solve with bunching
would run and be wrong. Whoever merges second adds the weights to `pairs` (Metal and CubeCL) or refuses bunching where
`any_pairs` holds, with a test.

## Second reading of the review's own work (2026-12-24, by the branch's author)

| Commits | Read |
|---|---|
| 88a66162 (node EVs, equities, weights), a8ddc958 and 3f80c7c0 (the kernel tests' median) | closely, with new tests |
| bdd57f5b, f0b91dfe, 84201417, efcfa859, bf13710a, 5afba772 (twin pairs, definition tests, closed lines, folds after a changed position, 3-bet pots, Study the flop) | code read: nothing to change |
| 63d45522, 711bf7b6, 0a1edcb7, 043e1c1f, fd1f3815, ed0105c9 (goldens, a file moved, a label, an example, this note) | looked over |

**The node EVs are right.** `tests/bunching_node_evs.rs` counts the deals itself (every way to deal the folded hands around the board and both live hands; each pair of live
hands played out below the node): 3 rivers and turns, `marginal`, `separable` and `exact`, both players, nodes after a check, a bet, a bet and a call, and a dealt card. EVs within 0.00004
of 100 chips, equities within 0.0000001, weights within 0.00002. WHY's gains equal the difference of the node's two action EVs within 0.005 of 550 chips, with every method, before a
bet and facing one.

**Found and fixed**

1. **Folded ranges that hold a whole rank** (AA twice: no live ace can be dealt) turned every hand's weight, EV and equity into NaN, with every method; older than the
   review. Such hands now have weight 0 and no EV, the others their answer; a board with such a card is an error.
2. **The test that Pio's commands refuse could not fail**: it called `postflop_upi`, which does not exist, and looked for "bunching" in the error, which lists every operation. It now runs
   `upi`. The refusals it was meant for work; three were missing: `explo_partial` gave another game's number (9.05 chips where the solve's was 4.24), and `go` and `solve_partial` solved on
   without the weights (OOP's EV 308 -> 424 after five steps).
3. **In `compact` off the river a kernel without any bunching weights passed** the comparison with the CPU (this note said "on part of the rivers"): the bars after 100 iterations are
   wider than all that bunching does. The regrets are now compared after the first iteration there too, up to one 8-bit code (that storage rounds at random: on CubeCL 13 % of
   the river's codes are the next one, with or without bunching), and 16-bit ones after one and two, as f32.

**The median over five games does its job.** `raw/planted_faults.txt`: eleven faults in four games, `low_memory` and `compact`. All six wrong weights and rivers never updated are caught in every game, but for
one: every board weighed as the root's, in `compact` (under one code; `low_memory` catches it). Not caught, in either: half the rivers' rows lost at iteration 50 (the solve recovers by 100), a stop at 90
instead of 100, and on the two-tone turn one river's rows lost at the very end.

**Run**: theta-cards, theta-pio, theta-study and theta-postflop (library and integration tests, without the GPU features), all bunching tests with CubeCL on Vulkan's software device (every spot, the flops
included), theta-api's bunching, save and golden tests and theta-cli's goldens: all pass, no golden changed. No GPU kernel changed; the weights' table did, only where a card cannot be live. Not run: Metal, CUDA.

## Third reading: the second reading's commits (2026-12-24, by the reviewer)

Read: a6cefbac, 741e953d, ca68c95e.

- **Whole ranks folded: right.** The folded players' weights against a count made outside Theta (every way to deal the folded hands, in node), folded ranges that hold a rank wholly, partly and not at all,
  with fractions, on turns and a paired flop, two and three folded: 9 cases, `marginal` and `exact`, about 1,200 card sets each: within 2e-15, and 0 exactly where nothing can be dealt, nowhere else.
  **Ordinary ranges keep every bit** against ed0105c9: 24,804 card sets and a 12-iteration solve for each of 18 cases (one to six folded, three methods). Node, WHY, ICM and 3-way solves answer; only hands that cannot be dealt have no EV.
- **Pio's commands could be passed by another route, now closed.** `load_tree`, `build_tree`, `free_tree` and `build_preflop_tree` in the spot's own session (also from a script) put a tree without the weights in
  its place: a copy dumped and loaded back read OOP's EV 292 for 312, `calc_ev` and `go` answered again, and the spot still called itself a solve with bunching. They refuse there; a session of its own
  loads what it likes. Some 35 other commands were tried on a solved turn: none solves on or weighs its hands (`calc_eq` compares the two typed ranges, not the tree). (A `.cfr` has no place for the weights: opened in another session, or in Pio, it reads without them.)
- **Live ranges that cannot be dealt** (all their hands need a folded card, or KK against KK on a king) ended in "NaN", and with `separable` in an answer: EVs of -31 and 132 for a pot of
  550. Two players now get an error that says why, with every method; 3-way pots still end in the NaN error, which gives no result.
- **The compact comparison: right**, and its new test catches a kernel without weights.
