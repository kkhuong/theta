# Bunching: suit twins weigh the same (2026-12-24)

**What was wrong.** With more than three folded players the bunching weights come from sampled deals (4 million). A set of
dead cards and its suit twin (hearts and spades swapped, say) then got slightly different weights. A tree with reduced
suits, the default, solves one card of each pair of twins and reads the other through it, so it solved a slightly
different game from the one it was meant to: the reported gain was not the true one. Up to three folded players are counted
exactly and were right (the last bits aside), and so were boards without twin suits (rainbow).

**How large.** Weights: up to 0.45 % apart. Solves: small at 4 million deals, much larger with fewer.

| deals | largest gap between reported and true gain, % of the pot |
|---|---|
| 4,000,000 (the default) | 0.0026 (heads-up turns), 0.0008 (heads-up flops), 0.0024 (3-way flops) |
| 500,000 | 0.020 (reported 0.040, true 0.060) |
| 20,000 | 0.123 (reported 0.043, true 0.166) |

So default solves on main were a little off, never badly. It matters for tight targets, and for fewer deals.

**The fix.** `rho_mask` (`theta-cards/src/bunching.rs`) reads one table entry for a dead set and all its twins: of the suit
renamings of flop + dead cards that still hold the flop, the smallest mask. The separable method's card pairs had one more
split, in the last bits (the order of a product): `theta-postflop/src/bunching.rs`. After both, every twin has the same bits, and
the reduced and the full tree give the same gain and EV (heads-up to every printed digit, 3-way within 0.00001 % of the pot).

## Measured

`cargo run --release -p theta-api --example bunching_twins`: solve the reduced tree, write its answer out on the full tree,
compute the gain there. BTN vs BB, 20bb, BB ante 1bb (BTN opens to 2bb, BB calls: pot 5.5bb, 17bb behind), bets 50 % and
all-in, chip EV, folding ranges of the default 8-max 20bb table, method marginal, 4 million deals. Reported / true gain in %
of the pot, before the fix; after it the two are equal in every run that was made.

| board | 4 folded | 5 folded | 6 folded |
|---|---|---|---|
| Qs7s2h (two-tone flop, 100 iterations) | 0.50893 / 0.50921 | 0.41689 / 0.41688 | 0.46293 / 0.46281 |
| Qh7h5h (monotone flop, 100) | 0.33426 / 0.33390 | 0.35162 / 0.35195 | 0.34991 / 0.35051 |
| KsKd5h (paired flop, 100) | not run | not run | 0.53766 / 0.53842 |
| Kh7d2c (rainbow flop, 100; no twins) | not run | not run | 0.52820 / 0.52820 |
| Qs7s2h5s (turn, 200) | 0.08065 / 0.08078 | 0.07915 / 0.07945 | 0.08513 / 0.08507 |
| Qh7h5h2c (turn, 400) | 0.02540 / 0.02543 | 0.02455 / 0.02493 | 0.02514 / 0.02726 |
| Kh5d5hKd (turn, 400; twins of the board, not of the flop) | 0.04060 / 0.04195 | 0.03875 / 0.04113 | 0.04047 / 0.04303 |
| Kh7d2c9s, KsKd5h2s (turns, 400; no twins) | equal | equal | equal |

The separable method on Qs7s2h5s has the same size of gap (0.0001 to 0.0003 before, 0 after). 3-way (CO, BTN, BB, marginal; pot
30, 100 behind, no ante modelled), 5 folded: each player's gain on KsKd5h (100 iterations) 0.39771 0.57609 0.18684 / 0.39773 0.57798
0.18444, on Qh7h5h 0.80186 0.57261 0.36823 / 0.80300 0.57371 0.36818. After the fix KsKd5h is equal; Qh7h5h was not run again.
On the turn Qs7s2h5s (60 iterations, 4 to 6 folded): up to 0.0011 before, at most 0.00001 after. Raw
lines: `runs.txt`; the weights alone: `weights_before.txt`, `weights_after.txt`.

The reported gain after the same number of iterations moves with any change of the sampled weights, up or down: Qs7s2h with 5
folded gives 0.417 before and 0.537 after, and 0.489 and 0.414 after the fix with 3.9 and 4.1 million deals.

**Time.** Building the weights (4 cores, x86, the median of three): marginal flop 0.03 -> 0.05 s, separable 0.03 -> 0.06 s, exact turn
0.2 -> 0.5 to 0.7 s, once per solve. Iterations do not read `rho_mask`: turns took the same time before and after.

## Review

An independent session reviewed commit 3ddf6865f (`rho_mask`).

- **The renamings are right.** With suit-symmetric folded ranges a weight depends only on flop + dead cards, so any renaming that
  keeps the flop inside that set gives the same weight; this includes one that moves the flop into the dead cards.
- **Ranges that are not suit-symmetric** (AsKs alone): cannot reach it. `Bunching::build` refuses them, for counted and for
  sampled tables alike, and there is no other way to make a table. The live players' ranges may be anything.
- **Elsewhere in the path:** 3-way weights and the exact method's matrices (the only ones the GPUs take) read `rho_mask` and
  need nothing more. Saves hold no weights. One further split found and fixed: the separable card pairs above.
- **Older saves** load and mean the same: weights are rebuilt from the saved folded ranges. Turn saves written by main and
  read by this branch: heads-up exact the same numbers; marginal and separable the same EVs shown at the root, reported gain
  0.0001 % of the pot apart; 3-way EVs 0.0009 chips apart on a pot of 30.
- **Golden:** only `postflop_multiway` moves (a 3-way river, 5 folded, 40 iterations; EVs by up to 0.14 % of the pot). Main's code
  still gives the old one on the same machine. The size comes from stopping early: a like river (Kc Qd 7h 4s 2c, 5 folded) solved to
  0.006 % of the pot moves its EVs by at most 0.002 %.
- **New tests** (theta-postflop `bunching::tests`), both failing on main: `a_reduced_tree_reports_its_true_gain_with_sampled_counts`,
  `twin_boards_have_the_same_weights`.

**Ran** (Linux x86, 4 cores, profile fast-test): the full suites of theta-cards, theta-postflop (183 library tests and every
integration test) and theta-study; theta-cli `golden_cli`; theta-api (386 tests, goldens included; 14 marked ignored did not run); check-arch,
path-scan, secret-scan; clippy (nothing on the added lines). rustfmt: the new example is clean; the two `bunching.rs` files were not formatted as a whole on main
and stay so.

**Trial merges.** Onto main 5b176dfe8 in the train's order (the ten ready branches, this one, `theta-warnings-zero-1` abcf30388): no
conflicts. `postflop_multiway` recorded again on the merged tree is this branch's file, byte for byte; the API goldens and the bunching
tests pass there. With `theta-bunching-default` 9b824003e that golden and nothing else conflicted, and it and the bunching tests passed with that
branch's golden. Its later tip 0a1edcb7 has both fixes too and conflicts in the golden (take that branch's) and in
`theta-postflop/src/bunching.rs` (one comment, and the new tests of both branches side by side: keep both); not built.

**Not run:** Metal and CUDA. The kernels are unchanged; the exact method's matrices change in their last bits at most.
