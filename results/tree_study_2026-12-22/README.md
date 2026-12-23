# Bet-size tree study (2026-12-22)

What a simplified flop bet-size tree costs against a rich reference tree, per player, measured exactly with Theta's own
solves. Program: `crates/theta-postflop/examples/tree_study.rs` (`tree_study list | estimate | run`). Raw results: `raw/*.jsonl`
(one line per tree; the reference tree first).

## Method

- **Reference tree F.** The preflop aggressor's first flop bet is offered at b20 b25 b33 b50 b70 b75 b80 b100 b150 b200
  (the owner asked for b20/b25, common in 3-bet pots and recent sims, and b70/b80, which other tools offer). The other
  player has no flop lead when he is OOP (he checks to the raiser and may check-raise to 60 % of the pot after calling),
  and a b33 stab after a check when he is IP. Flop raises: one size (60 % of the pot after calling) and all-in; a re-raise
  is all-in only. Turn and river: b75 and all-in for both players; raises are all-in only.
- **Simplified trees S** change only the aggressor's flop sizes (every other part of the tree is the same as F): one size
  (b20, b25, b33, b50, b75), two sizes (b20+b75, b25+b75, b33+b75, b33+b150, b25+b100), and "drop one" trees (F without one
  size, `drop_N`), which show what each single size is worth.
- **Measuring the loss (nodelock and best response).** F and each S are solved to the same accuracy. For each player, S's
  strategy for that player is nodelocked into F at every one of his decisions on every runout, and the other player's best
  response in F is computed exactly (one walk, no solving). Where the other player uses a size S does not have, the
  nodelocked player answers as S answers the nearest size S has (action translation: nearest by size as a share of the
  pot after calling; all-in to all-in), which is how a player who studied the simplified tree would play. The player's EV
  loss is the other player's best-response value against S's strategy minus the same against F's own strategy, in bb and %
  of the pot (chip EV, no rake, 1bb = 10 chips).
- **Noise.** Both sides are exact best responses, so the only error is how far F's own strategy is from F's equilibrium:
  the true loss lies between the number shown and that number plus F's gap for that player (`noise_band_bb` in the raw
  lines; at most F's exploitability).
- **Check of the method.** Nodelocking F's own tree into F (`--trees full`) must lose exactly 0 for both players (every
  decision maps to itself): see "Validation" below.
- **Ante:** none. Pots are blinds plus the open (and the 3-bet): chip EV.
- Time and memory saved: S's solve time and tree memory against F's at the same accuracy (the Mac was heavily loaded by
  other jobs, so the times are rough; the memory is exact).

## Spots

RESULTS_SPOTS

## Results

RESULTS

## Validation

VALIDATION

## Not run on the Mac: the SRP spots (pod job)

POD
