# Speed experiments without losing accuracy (2026-12-22, branch theta-speed-exp)

The top experiments of the deep-research report (docs/research/deep_research_2026-12-21/report.md, "Ranked
experiments": #8 near-equivalent rivers and a lossless game reduction, #10 warm-start diagnostics) and the speed
queue's last open item (postflop simultaneous updates), measured first. Rule for keeping anything: lossless, or
within the 0.05 %-of-pot flop target (results/flop_target_2026-12-20), exploitability measured exactly at the same
target, no early stop. **Nothing here changes a default; every switch is off.**

| # | experiment | switch (off) | accuracy | speed | verdict |
|---|---|---|---|---|---|
| 1 | **Dead-card rivers**: rivers of one rank that no hand of either range holds, in suits that cannot make a flush, built once (lossless reduction beyond suit isomorphism) | `THETA_DEAD_RIVERS=1` (`tree::Builder::dead_rivers`) | **lossless**: the same EVs, exploitability and iteration counts to every printed digit | narrow ranges only: 4-bet pot 0.55x time, -38 % memory; tight 3-bet pot -31 % memory (time noisy); **library ranges: no dead card, no effect** | **keep, off**; candidate default once the GPU kernels take it (below) |
| 2 | Near-equivalent rivers (same rank, flush-irrelevant suit, any range): measured as the merged tree would play (each group's first river's strategy copied to the others) | none (measurement, `speed_exp rivers`) | adds 0.13 % (K72), 0.074 % (T96), 0.017 % (A94) of the pot to a 0.05 % solve | 0.44-0.69x river subtrees | **drop**: lossy, over the target on 2 of 3 spots |
| 3 | Simultaneous updates (speed queue item 3) | `Game::iterate_simultaneous` (nothing calls it) | converges, far slower | 9x the iterations to 0.5 % on 883; at 2.5x alternating's iterations still 0.46-0.80 % of the pot vs 0.05 % | **drop**: no fused walk could pay |
| 4 | Warm start from a neighbouring spot (same flop, other stack) at the 0.05 % target, with B&S's g(sigma) | none (existing `warm::transfer_from_neighbour`, `speed_exp neighbour`) | exact (the solve still runs to its own target) | not measured today (the machine's build queue gave up twice) | **open**; earlier runs at looser targets were null |
| 5 | Speed queue items 1, 2, 4 (FGS free summation order, FGS root-finding, DE-ICM window) | - | - | - | done 2026-12-16 (results/speed_fgs_icm_2026-12-16): 1 and 2 dropped, 4 kept and merged; not re-run |

## Spots

The flop accuracy target's four spots (`results/flop_target_2026-12-20/spots.json`): GTO Wizard MTTGeneral 40.125
library structure, 8-max, **0.125bb ante from every player, taken from the stack** (40.125bb stacks, 1bb dead in the
pot), BTN opens 2.3bb, BB calls (SRP: pot 6.1bb, 37.7bb behind) or 3-bets to 9.2bb (3BP: pot 19.9bb, 30.8bb behind);
ranges of the built-in `mtt-40bb` pack. The tree is built directly by `crates/theta-postflop/examples/speed_exp.rs`
from the spots' args: 1bb = 100 chips, each street's one size for both players (SRP flop 33 %, turn 66 %, river
75 %; 3BP 25 / 50 % / all-in), raises all-in only, an all-in always offered, cap 2, f32 storage, suit isomorphism on.
These trees are a little larger than the app's (the all-in is offered as a bet too).

| id | board | texture | iterations to 0.05 % (alternating DCFR) |
|---|---|---|---|
| srp_k72r | Ks7d2c | rainbow, dry | 1310 |
| srp_t96tt | Th9h6c | two-tone, connected | 560 |
| srp_883r | 8d8c3h | paired | 510 |
| 3bp_a94r | Ah9d4c | rainbow, 3-bet pot | 150 |

Two illustration spots with narrow ranges (`narrow_spots.json`, not library spots, same menus style):
`4bp_k72r_narrow` (QQ+, AK, A5s vs QQ+, AK on Ks7d2c, pot 44bb, 15bb behind, river all-in only) and
`3bp_a94r_tight` (TT+, AQ+, KQs vs 99+, AJ+, KQ on Ah9d4c, the 3BP's pot and stack).

**Machine.** The Mac was shared with many agents all afternoon and evening: load average 35-135, swap 3.5-10.7 GB,
memory-guard holds for most of 16:00-18:30, one gate run gave up after 90 minutes. `scripts/bench.sh lock --quiet`
was never free, so **every timing here is noisy**. Iteration counts and exploitabilities are exact (the same bits on
any thread count) and the verdicts rest on them.

## 1. Dead-card rivers (lossless; kept behind `THETA_DEAD_RIVERS=1`)

**Idea.** At a river deal, take two cards of one rank whose suits hold at most one turn-board card each (no flush is
possible in either suit). If no hand of either range holds either card, the two river subtrees see the same hands
(the hand lists drop zero-weight combos), the same reaches (the same turn node) and the same showdown order: CFR
computes the same numbers in both, bit for bit. So one is built and the other is a mirror with the identity
permutation (`tree::IDENTITY_PAIR`, `Tables::suit_perm`'s 7th entry). Suit isomorphism (GameShrink's lossless core
for hold'em) needs the whole problem symmetric under a suit swap; this needs no symmetry, only dead cards. With live
cards (any hand holding the card at any weight) the merge is not exact, which is experiment 2.

**How often it applies** (`raw/count.jsonl`, `raw/count_narrow.jsonl`; river subtrees per flop, summed over turns):

| | suit isomorphism | + dead-card rivers | + all near-equivalent rivers (exp. 2) |
|---|---|---|---|
| every flop, suit-symmetric ranges (mean) | 1,679 | (needs ranges) | 954 (0.57x) |
| the four library spots | 1,429-2,352 | **unchanged: no dead card** | 0.44-0.69x |
| 4bp_k72r_narrow | 2,352 | 1,436 (0.61x) | 1,033 |
| 3bp_a94r_tight | 2,352 | 1,619 (0.69x) | 1,033 |

By texture: rainbow flops 2,156 -> 968 near-equivalent (0.45x), two-tone 1,429 -> 985 (0.69x), monotone 675 -> 519
(0.77x). Turn cards never merge beyond suit isomorphism: a turn card in a suit with a flop card makes a river flush
possible, and two suits with no flop card are already suit-isomorphic when the ranges are symmetric.

Real library ranges hold every card between the two players (the 3-bet pot's 3-bettor holds no 2-8, but the caller
does), and the leaf-net generator floors every combo at 0.002, so the merge does nothing there. It applies to narrow
ranges: 4-bet and 5-bet pots, tight 3-bet pots, locked or trimmed ranges, spots deep in a line.

**Measured** (`raw/dead_*.jsonl`, `speed_exp dead`, off then on, to 0.05 %):

| spot | river cards built off / on | entries off / on | iterations | exploitability | EVs (chips) | time on / off |
|---|---|---|---|---|---|---|
| 4bp_k72r_narrow | 30,576 / 18,668 | 1.67 M / 1.03 M (-38 %) | 90 / 90 | 0.04876 % / 0.04876 % | 1966.92264, 2433.07744 both | **0.55x** (7.6 -> 4.2 s) |
| 3bp_a94r_tight | 58,800 / 40,475 | 11.8 M / 8.2 M (-31 %) | 230 / 230 | 0.04639 % / 0.04639 % | 978.24672, 1011.75325 both | 1.16x (26.6 -> 30.9 s, loaded machine) |

The time ratios are single runs on a loaded machine (see "Re-timing").

**Code** (`crates/theta-postflop`): `tree::Builder::dead_rivers` and `tree::merge_dead_rivers` (built only at river
deals, not with runout rules or the compact storage); `Game::build` turns it on with `THETA_DEAD_RIVERS=1` for
isomorphic builds; `fast::suit_perms` adds the identity permutation, `tree::pair_suits` the no-swap for the
expansion and path code; anything attached to a decision (locks, incentives, player models) first expands the tree
(`symmetry.rs`, `model_lock.rs`), since a merged river stands for other cards; the Metal and CubeCL plans refuse
such a tree (their hand-permutation tables have the six suit swaps only). The tree count (`count_street_end`) no
longer takes its every-card-alike shortcut when the merge is on (the debug assertion "meta_bytes is exact" caught
it). Tests: `tests/dead_rivers.rs` (off vs on: same exploitability and EVs after 150 iterations, the expanded tree
too, 16-bit storage, a river lock expands, off by default at the time (on since 2026-12-23: `results/dead_rivers_default_2026-12-23`); `merge_dead_rivers` keeps flush suits, live cards and
cards other mirrors stand on).

**Should it become a default?** Yes, once the GPU kernels take it: it is exact, costs one pass over the hand lists at
build time, and only ever removes work. Before that, a default would make the GPU refuse spots that have dead
cards; the fix is a 7th (identity) row in the kernels' hand-permutation tables (`subtree_plan::hand_perms`,
`gpu.rs`'s `perm`, the shaders' `pair` stride). Gain is limited to narrow-range spots.

## 2. Near-equivalent rivers (lossy; dropped)

The research's opt-in fast mode: merge rivers of one rank in flush-irrelevant suits whatever the ranges (error only
from card removal). Measured as the merged tree would play: solve to 0.05 % on the full tree, copy each group's first
river's regrets and strategy sums (rows of hands holding neither card) onto the group's other rivers, measure the
exploitability (`raw/rivers_*.jsonl`, `speed_exp rivers`). The same copy restricted to exactly equivalent (dead)
groups changes nothing (0.0 added on all spots: there are none on library ranges).

| spot | river subtrees kept | exploitability before | after copying | added (% of pot) | EV change (% of pot) |
|---|---|---|---|---|---|
| srp_k72r | 0.44x | 0.0493 % | 0.1804 % | **+0.131** | 0.0004 |
| srp_t96tt | 0.69x | 0.0493 % | 0.1234 % | **+0.074** | 0.0016 |
| 3bp_a94r | 0.44x | 0.0480 % | 0.0651 % | +0.017 | 0.0019 |
| srp_883r | - | - | - | not run (the gate gave up during a 90-minute memory hold) | - |

EVs barely move, but the worst case does: the copied rivers misplay exactly the blocker-sensitive hands (the bluffs
and bluff-catchers holding the river's rank), which a best response finds. Two of three spots end over the 0.05 %
target, so it is not kept, not even as an opt-in study mode. It could still suit leaf-net data generation, whose
stop rule is 2 % of the pot (the added error is 1-7 % of that), if the owner wants a 1.5-2x cheaper river there;
that needs a real merged tree, not built.

## 3. Simultaneous updates (speed queue item 3; dropped)

`Game::iterate_simultaneous` runs `iterate_dcfr`'s two walks but hides OOP's new regrets from IP's walk (both
players update against the iteration's starting strategies). It measures iterations only; a fused one-walk kernel
was to be built only if the count stayed within about 1.4x of alternating's (a fused walk saves at most the second
regret match and tree walk; both terminal evaluations remain). Runs stop at 2.5x alternating's iterations.

| spot | alternating: iterations to 1 / 0.5 / 0.3 / 0.1 / 0.05 % | simultaneous |
|---|---|---|
| 3bp_a94r | 40 / 60 / 70 / 110 / 150 | 1 % at 330; **0.80 % at 380** (2.5x), 2.15 % at 150 |
| srp_883r | 90 / 130 / 170 / 320 / 510 | 1 % at 560, 0.5 % at 1190 (9x), **0.46 % at 1280** (2.5x) |
| srp_k72r | 90 / 140 / 220 / 800 / 1310 | stopped (2 h under heavy load, 6 GB resident; the snapshot buffer is now one exact allocation) |

Far slower per iteration of progress, as the DCFR paper's alternating schedule suggests; no fused walk can win back
a 10x+ gap. Unit tests: `simultaneous::tests` (OOP's first regrets equal alternating's, IP's differ; it converges;
16-bit storage refused).

## 4. Warm start from a neighbouring spot

**Not measured.** `speed_exp neighbour` is built for it: solve a seed spot (same flop and ranges, another stack:
3bp_a94r from 27bb and 29.5bb, srp_883r from 33bb), print the B&S g(sigma) of the seed's strategy in the target
spot, then run the target to 0.05 % cold and from each warm start (`regrets:0.3`, `regrets:0.1`, `sar:0.3`,
`sar:0.05`, `strategy:2`; `crates/theta-postflop/src/warm.rs`). Both 3bp_a94r runs waited for a build slot or a
memory-guard hold until the gate gave up (`raw/neighbour_*.err`); nothing ran. Earlier evidence, all at looser
targets: results/warm_start_2026-12-18, results/leafnet_fast_2026-12-21, results/report_sizes_2026-12-19 found no
useful head start from a neighbouring spot. The 0.05 % run is the next step on a free machine:

    speed_exp neighbour results/flop_target_2026-12-20/spots.json 3bp_a94r --seed-stack 27 \
        --variants regrets:0.3,regrets:0.1,sar:0.3,sar:0.05,strategy:2

## Re-timing

Not done: `scripts/bench.sh lock --quiet` was never free (other agents' builds and data generation all evening).
To do before a default: `speed_exp dead` on both narrow spots, three runs each, under the bench lock. The memory
saving (-31 to -38 % entries) and the identical iteration count do not depend on load; the time gain should follow
the entries (the river walk is most of the work) but is not yet measured cleanly.

## Files

- `raw/count.jsonl`, `raw/count_narrow.jsonl`: subtree counts (experiment 1 and 2).
- `raw/dead_*.jsonl`: dead-card rivers off / on (with every exploitability check).
- `raw/rivers_*.jsonl`: near-equivalent copy.
- `raw/sim_*.jsonl`: alternating / simultaneous, every check.
- `raw/neighbour_*.jsonl`: warm starts.
- `narrow_spots.json`: the two illustration spots.
- Code: `crates/theta-postflop/examples/speed_exp.rs` (all commands), `src/simultaneous.rs`, `src/tree.rs`
  (`dead_rivers`, `merge_dead_rivers`, `IDENTITY_PAIR`, `pair_suits`), `tests/dead_rivers.rs`.

Commands (release, `CARGO_TARGET_DIR` of the branch, every run through `gate.sh`):

    speed_exp count results/flop_target_2026-12-20/spots.json
    speed_exp count results/speed_exp_2026-12-22/narrow_spots.json
    speed_exp dead results/speed_exp_2026-12-22/narrow_spots.json ID --target 0.05
    speed_exp rivers results/flop_target_2026-12-20/spots.json ID --target 0.05 --max 5000
    speed_exp sim results/flop_target_2026-12-20/spots.json ID --target 0.05 --max 5000
    speed_exp neighbour results/flop_target_2026-12-20/spots.json ID --seed-stack BB --variants regrets:0.3,regrets:0.1,sar:0.3,sar:0.05,strategy:2
