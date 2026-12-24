# The bunching effect beyond plain two-way showdowns, 2026-12-22

Branch `theta-bunching-3way` (from `theta-batch-1222e`, 6b798a5). Follows `results/pushfold_bunching_2026-12-22/`,
which made the enumerated push/fold engine condition every two-way showdown on the folders' fold ranges
(`bunching: "folded"`, the default outside HRC mode). Two cases were left on the plain tables:

- (a) three-way showdowns;
- (b) two-way showdowns after a third player put chips in and then folded.

Outcome: **(b) ships**, **(a) stays off** (no model cheap enough for the solver is within 0.002 equity of the Monte
Carlo).

## (b) A third player who put chips in and folded

That player is now a folder of the showdown like the players who only folded. Their range is the product of the
frequencies of their actions on the way (the raise or call, then the fold), read from the strategies being solved at
each refresh (`Folders` in `crates/theta-preflop/src/nash.rs`). The hand weights at these ends still come from the
three players' exact card removal (`Triple`); the bunched table changes whom each class meets and the board, as for
every other two-way showdown. A folder whose only action was the fold has the same range as before (the fold
frequency, to the bit), so every end that was bunched before is unchanged, and push/fold trees (where an all-in
cannot be followed by a fold) are unchanged to the last bit. Heads-up nothing changes (no folders).

Test: `nash::bunching_tests::third_player_who_folded_is_a_folder` (3-handed, 15bb, General rules: every two-way
showdown after a raise-then-fold has the third player as a folder with at least two actions, and the range the table
was built from is the product of those actions' frequencies within the refresh tolerance; the solve stays
finite).

How much it moves (`examples/bunching_timing.rs general`, raw `raise_tree_3handed_15bb.jsonl`): 3-handed, 15bb
each, no ante, chip EV, General rules (theta's default sizes), 300 iterations, two separate solves (`none`,
`folded`), so the numbers include the change of the equilibrium ranges, not the model alone. The tree has three
such ends (BTN raises, the SB calls or jams, the BB jams or calls, one of the first two folds). Each player's EV
moves by at most 0.003bb; at those ends the largest change of a single class's EV is 0.8-1.6bb (thinly reached
classes dominate the maximum). The bunched solve's exploitability is 0.0007-0.003bb per player.

### A bug found on the way: totals with bunching in raise trees

`Solver::ev`, best responses and exploitability combine totals with HRC's strict check that a decision's children
do not outweigh it (1e-5 absolute). Bunched two-way showdowns' joint weights break it by a few per cent, so on raise
trees with three or more players and bunching on (the default) these calls returned an error ("children outweigh
the node: 0.0536 > 0.0519", 3-handed 15bb General tree, theta-batch-1222e). Push/fold trees stayed inside the strict
bound. The totals now take the same loose bound as the per-class weights (`Outweigh::Loose(0.5)`); bunching off keeps
the strict one. Test: `nash::bunching_tests::raise_tree_totals_with_bunching`.

## (a) Three-way showdowns: checked against a Monte Carlo, left off

Spot: 8-max, 20bb, chip EV, ante 0.125bb from every player taken from the stack (so 20bb behind after posting),
no rake. Ranges from theta's own solve of that spot (enumerated push/fold, fictitious play, 300 iterations,
`bunching: folded`; saved in `ranges_8max_20bb.json`): UTG, UTG+1, LJ, HJ fold (first-in fold ranges 90.7, 88.7,
86.7, 83.0 %), the CO jams (22.8 %), the BTN calls (9.5 %), the SB folds (94.2 % facing the jam and the call); the
big blind's hand against the CO's and the BTN's ranges, five folders. Equity = share of the pot, ties split.

Monte Carlo (`examples/bunching_equity3.rs`): each folder is dealt a hand from the rest of the deck and the deal is
kept with that hand's fold probability (rejection), then the CO's and the BTN's hands with their range weights, then
the board; 1.5M kept deals per number, standard error 0.0004. `mc_range_only` puts the folders' cards back for the
board (only whom the big blind meets is conditioned). The sampler without folders matches the plain three-way table
to 0.0005.

| BB hand | plain table | MC with folders | MC range only | range-only model | class-level fit (solver form) | per-deal fit, best variant |
|---|---|---|---|---|---|---|
| TT  | 0.3977 | **0.3895** | 0.3948 | 0.3951 | 0.3852 (-0.0043) | 0.3892 (-0.0003) |
| AKo | 0.3755 | **0.3833** | 0.3769 | 0.3764 | 0.3847 (+0.0014) | 0.3834 (+0.0001) |
| 76s | 0.2639 | **0.2598** | 0.2665 | 0.2662 | 0.2565 (-0.0033) | 0.2582 (-0.0016) |
| 22  | 0.2519 | **0.2499** | 0.2560 | 0.2559 | 0.2464 (-0.0035) | 0.2474 (-0.0025) |

(raw: `equity_vs_mc.jsonl`; differences against the Monte Carlo with folders in brackets.)

The folders move the big blind's three-way equity by 0.002 to 0.008 (plain against MC). The models:

- **Who meets whom** (`model_range_only`): each deal weighted by `M(a,b) M(a,c) M(b,c) / (s(a) s(b) s(c))`, the
  two-way pair weights over the single-hand weights (first order in the folders' card and card-pair terms). Within
  0.0006 of the Monte Carlo's range-only number for all four hands: this part is solved.
- **The board.** No three-way board-moment table is affordable (818,805 class triples), so the board shift has to
  come from the two-way one (`bunch2.tbn`). Each deal's 13 outcomes fitted (iterative proportional fitting, the
  log-linear model with pairwise terms) to the two-way board shifts of its three pairwise results overshoots the
  Monte Carlo's board part by 30-50 % (`model_triple_fit`: TT 0.3874, AKo 0.3851, 76s 0.2574, 22 0.2469).
  Scaling each pair's board moments to the cards of each rank the third hand leaves in the deck and leaving the
  two villains' result alone (`model_triple_fit_avail_no_bc`) gets three hands within 0.0016, but 22 stays 0.0025
  off. And this per-deal form costs a full O(169^3) pass with a fit per deal on every refresh of every three-way end
  (the solver's incremental three-way updates cannot carry a per-deal reweighting without a bunched copy of the
  85 MB three-way table per set of folders).
- **What the solver could afford** (`model_class_fit`): one fit per class and end node of the class's plain outcome
  distribution, with the two-way bunched/plain ratios aggregated over the opponents' ranges: O(169^2) per refresh,
  no change to the hot loop. It misses by up to 0.0043 (TT), more than half the effect for three of the four hands
  (the aggregation over the ranges loses the correlation between which hand a villain holds and the result).

The task's bar was about 0.002: the affordable model misses it, so three-way showdowns keep the plain table. It does
roughly halve the plain table's error (mean absolute 0.0031 against 0.0055), which is worth revisiting with a
three-way board term that is fitted rather than derived (for example a per-rank correction learnt from Monte Carlo
runs like these), or with an exact three-way board-moment table restricted to the class triples that jam/call
ranges reach.

## Speed

Wall time of one solve (`examples/bunching_timing.rs`): 9-handed, chip EV, everyone 20bb, blinds 1/0.5bb, ante
0.125bb from every player taken from the stack, no rake, push/fold tree (384 nodes), fictitious play, 300
iterations, five runs each, `none` and `folded` alternating. Fast-test build (not release), 2026-12-23 00:03 on a
heavily loaded Mac (load average 57-65, merge trains running): **noisy**.

| bunching | median (s) | range (s) |
|---|---|---|
| none | 9.09 | 8.17-9.32 |
| folded | 16.75 | 15.81-17.27 |

The bunching effect adds about 7.7 s (x1.8) here; the earlier measurement (`results/pushfold_bunching_2026-12-22/`
section 3) was 11.90 against 16.69 s at a load of about 50. Push/fold trees have no raise-then-fold ends, so (b)
does not change this number; the added time is the folders' two-way tables. Raw: `timing_9max_20bb.txt`.

## Reproduce

    cargo run --profile fast-test -p theta-preflop --example bunching_equity3 -- 1500000 300   # MC_THREADS=6 RANGES_OUT=...
    cargo run --profile fast-test -p theta-preflop --example bunching_equity3 -- 0 300         # the models only
    cargo run --profile fast-test -p theta-preflop --example bunching_timing -- 9 300 5
    cargo run --profile fast-test -p theta-preflop --example bunching_timing -- general
