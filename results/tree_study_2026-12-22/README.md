# Bet-size tree study (2026-12-22)

What a simplified flop bet-size tree costs against a rich reference tree, per player, measured exactly with Theta's own
solves. Program: `crates/theta-postflop/examples/tree_study.rs` (`tree_study list | estimate | run`). Raw results: `raw/*.jsonl`
(one line per tree; the reference tree first).

## Method

- **Reference tree F.** The preflop aggressor's first flop bet is offered at b20 b25 b33 b50 b70 b75 b80 b100 b150
  (the owner asked for b20/b25, common in 3-bet pots and recent sims, and b70/b80, which other tools offer; b200 is left
  out for now, see "Found: b200 stalls the solve"). The other player has no flop lead when OOP (it checks to the raiser
  and may check-raise to 60 % of the pot after calling), and a b33 stab after a check when IP. Flop raises: one size (60 %
  of the pot after calling) and all-in; a re-raise
  is all-in only. Turn and river: b75 and all-in for both players; raises are all-in only.
- **Simplified trees S** change only the aggressor's flop sizes (every other part of the tree is the same as F): one size
  (b20, b25, b33, b50, b75), two sizes (b20+b75, b25+b75, b33+b75, b33+b150, b25+b100), and "drop one" trees (F without one
  size, `drop_N`), which show what each single size is worth.
- **Measuring the loss (nodelock and best response).** F and each S are solved to the same accuracy. For each player, S's
  strategy for that player is nodelocked into F at every one of that player's decisions on every runout, and the other player's best
  response in F is computed exactly (one walk, no solving). Where the other player uses a size S does not have, the
  nodelocked player answers as S answers the nearest size S has (action translation: nearest by size as a share of the
  pot after calling; all-in to all-in), which is how a player who studied the simplified tree would play. The player's EV
  loss is the other player's best-response value against S's strategy minus the same against F's own strategy, in bb and %
  of the pot (chip EV, no rake, 1bb = 10 chips).
- **Noise.** Both sides are exact best responses, so the only error is how far F's own strategy is from F's equilibrium:
  the true loss lies between the number shown and that number plus F's gap for that player (`noise_band_bb` in the raw
  lines; at most F's exploitability).
- **Check of the method.** Nodelocking F's own solved strategy into F (`--trees self`) must lose exactly 0 for both
  players (every decision maps to itself): see "Validation" below.
- **Ante:** none. Pots are blinds plus the open (and the 3-bet): chip EV.
- Time and memory saved: S's solve time and tree memory against F's at the same accuracy (the Mac was heavily loaded by
  other jobs, so the times are rough; the memory is exact).

## Spots

RESULTS_SPOTS

## Results

RESULTS

## Validation

Status on 2026-12-22 (the Mac was shared with several build and data jobs; the gate held most solves for hours on
memory and disk):

- **Found: b200 stalls the solve.** With b200 offered beside the smaller sizes, the reference tree on 3bp100_co_btn_t84r
  stopped converging: IP's best-response gain stayed at about 17 chips (1.7 bb, about 10 % of the pot) from iteration 50 to
  1500 while OOP's fell to 0, total exploitability 4.85 % of the pot after 1500 iterations; IP after a check used b35, b44
  and b58 about a third of the time each and never checked back. Probes (`tree_study probe SPOT TREE ITERS`, exploitability
  and both players' gaps every 50 iterations):

  | aggressor's flop sizes | 50 it | 100 it | 150 it | 300 it |
  |---|---|---|---|---|
  | b20 … b150 + b200 (old F) | 6.54 % | 5.40 % | 5.10 % | 4.92 % (IP gap stuck at 17 chips) |
  | b25 … b150 + b200 (drop_20) | 6.76 % | 5.78 % | 5.40 % | |
  | b20 … b150 (drop_200) | 2.88 % | 0.91 % | | |
  | b33 + b150 | 2.91 % | 0.85 % | 0.34 % | |
  | b200 alone | 1.79 % | 0.46 % | 0.21 % | 0.12 % at 200 |

  So b200 alone is fine and every size but b200 is fine; the combination stalls. The reference tree now leaves b200 out,
  and the stall is reported as a solver issue to investigate (the quality suite should get a spot for it once explained).
  Not yet known whether the cause is the tree or the solver.
- **Self check** (`--trees self`: F's own solved strategy nodelocked into F) caught a bug in the program's action
  translation. On 3bp100_co_btn_t84r it "lost" 0.34 bb (OOP) and 0.52 bb (IP) instead of 0, with turn and river decisions
  falling back to the reference strategy. Cause: the `b<to>` tokens in a path count the chips put in since the flop
  (all streets), but the translator reset each player's chips at every new card, so turn and river bets were measured
  against the wrong pot. Fixed 2026-12-22 (`St` keeps the totals since the flop). `tree_study translate SPOT TREE PATH`
  prints each step of the mapping; on the line above every action now maps to itself (b58 → b58, b233 → b233, river
  b714 → b714). The first 3-bet-pot results, from before the fix, were thrown away. The rerun, self check first, is
  queued for after tonight's merge train.
- With b200 out, the reference tree converges normally: 3bp100_co_btn_t84r reached 0.246 % of the pot in 200 iterations
  (309 s on 4 threads with the machine loaded, 1.14 GB).

## Not run on the Mac: the SRP spots (pod job)

The 100bb and 40bb single-raised pots need reference trees of 5-9 GB (f32; about half with `--low-memory`, f32 regrets
without strategy sums, the last iterate as the answer), more than the shared 18 GB Mac could hold beside the other jobs
on 2026-12-22. Estimates (`tree_study estimate SPOT full`, isomorphic tree):

| spot | hands OOP/IP | reference tree f32 | one-size tree f32 |
|---|---|---|---|
| srp100_btn_bb_k72r | 432 / 333 | 8.95 GB | 1.40 GB |
| srp100_co_btn_q64r | 251 / 207 | 5.05 GB | 0.86 GB |
| srp40_btn_bb_k72r | 491 / 429 | 7.82 GB | 1.45 GB |
| 3bp100_bb_btn_a94r | 107 / 108 | 1.33 GB | 0.37 GB |
| 3bp100_co_btn_t84r | 95 / 92 | 1.37 GB | 0.35 GB |

(Measured with b200 in the reference tree; without it about 10 % less.) Pod job: one CPU pod with 32 GB+ RAM and 16+
cores, from the repository at this branch:

    cargo build --release -p theta-postflop --example tree_study
    T=b20,b25,b33,b50,b75,b20_b75,b25_b75,b33_b75,b33_b150,b25_b100,drop_20,drop_25,drop_33,drop_50,drop_70,drop_75,drop_80,drop_100,drop_150
    for s in srp100_btn_bb_k72r srp100_btn_bb_a83r srp100_btn_bb_t98tt srp100_btn_bb_554r srp100_co_btn_q64r \
             srp100_co_btn_j95tt srp40_btn_bb_k72r srp40_btn_bb_865tt; do
      RAYON_NUM_THREADS=16 target/release/examples/tree_study run $s results/tree_study_2026-12-22/raw --trees self,$T --accuracy 0.3
    done

Expected: about 9 GB peak per SRP spot (reference tree plus one simplified tree); the reference solve about 1.3 s per
iteration on 4 Apple cores by the estimate, a few hundred iterations to 0.3 % of the pot, so roughly 5-10 minutes per
reference solve on 16 cores and 1-2 hours per spot with the drop-one trees (each nearly the reference's size). Run one
spot per pod process; two at once on a 64 GB pod.
