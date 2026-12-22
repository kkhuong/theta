# Who is out of position after the flop, heads-up and with a dead small blind (2026-12-21)

**The bug.** Exact postflop values for preflop solves (`nash` with `postflop` `realization` or `leafnet`) sorted the
players of each flop pot by `(seat + 2) % n`: small blind, big blind, then the first seat. That is right at a table of
three or more with a small blind. Heads-up the small blind is the button, and with `skip_sb` the seat before the big
blind is the button, so there the two were swapped: every heads-up flop pot was solved (or valued by the net) with the
big blind in position. The betting rules themselves (`Position::build`) had it right. In the code since de87970
(2026-12-14).

**Who was affected.** Answers of `nash` with `postflop` `realization` or `leafnet`, Monte Carlo engine, for two-player
tables (every flop pot) and for `skip_sb` tables (pots with the player before the big blind: 5 of 7 ends 3-handed).
Not affected: tables of three or more with a small blind (the test compares every end, 3 to 9 players), the default
`basic` postflop model, the leaf nets and their training data (spots drawn with the order given), `spot` exports, Play,
the tree rules and scripts (HRC's `isPlayerInPosition`).

**The size.** Heads-up, chip EV, BB ante 1bb posted before the blind, blinds 0.5 / 1, general tree, leaf net, 4 rounds of 3M
deals with averaging, then 6M deals, 4 threads:

| | seed | SB's EV before | after | SB folds before | after | SB limps before | after |
|---|---|---|---|---|---|---|---|
| 20bb | 7 | +0.368 | +0.399 | 15.2% | 12.5% | 50.0% | 62.4% |
| | 8 | +0.369 | +0.402 | 14.9% | 12.6% | 48.0% | 61.2% |
| | 9 | +0.364 | +0.400 | 13.5% | 13.1% | 48.7% | 62.4% |
| 60bb | 7 | +0.306 | +0.522 | 10.2% | 4.3% | 55.6% | 58.9% |
| | 8 | +0.294 | +0.530 | 10.2% | 4.4% | 52.6% | 49.8% |
| | 9 | +0.307 | +0.524 | 9.3% | 3.5% | 50.8% | 56.9% |

The button's EV was 0.03 bb too low at 20bb and 0.22 bb too low at 60bb, against a spread of up to 0.013 bb between
seeds. The limping share at 60bb moves by up to 9 points between seeds, so its change there is noise.

The runs used no cache (`cache_dir` "") and `average`, so every round sampled its own ranges.

**The fix.** One rule, `theta_preflop::betting::first_after_flop` / `postflop_place`, used by the betting rules and by
the realization spots. The realization cache's key names the first player to act for these tables, so tables written
before are not used again; every other table keeps its key, so its cached solves stay good.

**The same mistake elsewhere, with a dead small blind only** (fixed on another branch): `heads_up_flop` in theta-study
`myhands.rs`, "Flop after ..." in the web app's `preflop.js` and `simspre.js`. Read and right: `spot` exports, the tree
rules, scripts, Play, the heads-up part of those three.

**Test.** `theta-preflop/tests/realize_order.rs`: every end's order against the engine's own next street, 2 to 9 players,
with and without a small blind; the button last; HRC's rule agrees. The old code fails it heads-up and with a dead small blind.
The theta-api goldens hold no heads-up or dead-small-blind case with these models.

Raw: `raw/heads_up_seeds_8_9.txt` and the program that made it, `raw/heads_up_compare.rs.txt` (not built).
