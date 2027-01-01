# Proposal: finish the rare spots of a preflop solve with `solve_branch` (2026-12-29)

**Status: all six steps are built (2026-12-31). The pass (step 4) is off by default and stays so until a decision of the owner's own; what it does on five tables: `results/rare_spots_2026-12-31/`.** Since 2027-01-01 a spot is solved from 100,000 visits, gets 400,000 deals and learns together with the rare ones of its line: alone it was solved against a player who cannot answer. The numbers of this page (10,000 visits, 100,000 deals, what two seeds did) are those the decision was made on, not today's. The proposal below was measured on one table; scripts and all numbers: `results/gtow_multiway_2026-12-29/`.

**After a Monte Carlo solve, Theta should deal extra hands to every decision it marks "not a strategy" that has too few visits, from the top of each line down.** On the 8-player all-in-or-fold satellite this took the rare spots from 5.6 points off GTO Wizard to 1.8, for one or two minutes on top of a five-minute solve. What is left is one line that GTO Wizard has not finished. First, a hang in `solve_branch` has to be fixed.

## The problem

The Monte Carlo engine learns a decision only when a deal gets there. Spots reached less than 0.1 % of the time are marked `not_a_strategy`, but their numbers are still shown. Before the pass, 83 of the 169 hands in the average marked spot stood at the starting 50 %, never learned. It reads like a real mix.

## The test

Two solves of 200 million deals (two seeds), then five versions of the pass, against GTO Wizard's 75 marked spots. "Whole hand" is the control: 100 million more deals without aiming.

| Version | Mean gap, points | Without the unfinished line | Its largest | Hands still at 50 % | Hands apart between seeds, points |
|---|---:|---:|---:|---:|---:|
| No pass | 5.61 | 4.09 | 43.1 | 82.9 | 5.63 |
| Whole hand, 300M deals | 4.64 | 3.16 | 41.0 | 79.1 | 5.44 |
| First marked spot of each line, 100,000 deals | 2.60 | 1.13 | 12.0 | 53.1 | 6.59 |
| First marked spot of each line, 1M | 1.98 | 0.36 | 5.5 | 34.3 | 5.83 |
| **Every marked spot under 10,000 visits, 100,000 deals** | **1.84** | **0.16** | **0.7** | **0.5** | **0.38** |
| Every marked spot under 10,000 visits, 1M | 1.83 | 0.14 | 0.7 | 8.0 | 1.54 |
| Every marked spot under 1M visits, 1M | 1.81 | 0.12 | 0.6 | 8.2 | 2.56 |

- **Aiming matters, not the number of deals:** 7.8 million aimed deals did far more than 100 million over the whole hand.
- **Starting points alone are not enough.** 31 runs reach every line, but the spots deep below them still get too few deals.
- **More than 100,000 deals a spot buys nothing** here, and makes the hang below more common.
- **Common spots do not move:** 0.30 points off GTO Wizard before and after.

**The unfinished line** is U8 all-in, LJ calls, then HJ or CO calls: seven spots, up to 48 points apart. Four were worked out from scratch (`tools/judge_seat.mjs`: own hand ranking, side pots and ICM; the players behind fold). Folding all but AA is right in all four, against either program's ranges. GTO Wizard has the BTN call 44 to 49 % there with hands that lose money. Theta after the pass: about 1 %.

## A hang has to be fixed first

**Fixed (step 1, 2026-12-30):** `Branch::check_fits` and `deal_branch_hands`, test `theta-api/tests/ranges_that_never_fit.rs`. What follows is how it was.

`solve_branch` can run forever. It draws every player's hand from their range and starts over when two share a card (`deal_branch_hands` in `theta-preflop/src/mc/branch.rs`). With LJ, HJ and BTN all on practically only AA, none of 3 million draws fit. One run was stopped after more than two and a half hours. There is no message, and a stop request is not looked at inside that loop.

- With 100,000 deals a spot, 1 of 78 runs passed a 60-second limit. With 1 million, 18 to 22 did: the ranges above get purer, so more lines become nearly impossible.
- Playing hands out from a spot (`playout.rs`) and the line statistics (`linestats.rs`) deal the same way.
- It hangs; it gives no wrong numbers. Solves of the whole hand do not use it.
- Asking only whether a deal is possible does not find it: the ranges keep traces of other hands, so a deal exists but hardly ever comes.

## What to build, in this order

| Step | What | Size |
|---|---|---|
| 1 | **Fix the hang (done).** Trial draws before the run; under a set share that fits, refuse and say which players' ranges collide. A limit in the loop, so a stop always works. One fix for all three callers | small |
| 2 | **Do not show unlearned hands as 50 % (done).** Show "not solved" where a hand was never updated | small |
| 3 | **Solve a marked spot when it is opened (done),** 100,000 deals | small to medium |
| 4 | **The pass (done, off by default),** an option after a Monte Carlo solve: marked spots under 10,000 visits, top down, 100,000 deals each, with progress and stop | medium |
| 5 | **Two marks instead of one (done):** "not solved yet" (too few visits) and "rare line: depends on unlikely ranges" (solved) | small |
| 6 | **Deal smarter (done 2026-12-31)** for possible but slow spots: the tightest range first, each hand as often as the other players can still be dealt beside it. No weights are needed. Proof: `results/rare_dealing_2026-12-31/` | medium |

For impossible lines, offer looser ranges only as a choice with its own label: that answers another question. A player model does the same for a real opponent.

## Feasibility

| Question | Answer |
|---|---|
| Does the engine have the parts? | Yes. `solve_branch` exists, keeps what was learned and leaves the rest of the tree alone. The pass is a loop around it |
| Time, all-in or fold | 78 runs in 60 to 126 s besides the one that hung, on a loaded M3 Pro, 3 threads; that includes opening and saving the file before every run. Inside the engine it should be faster (not measured) |
| Time, a table with raises | The same satellite with raises: 1,388 of 1,587 preflop decisions are marked, 1,176 have under 10,000 visits. 2 million deals took 1 to 3 s in five spots tried, so 100,000 deals each should be **about 1 to 3 minutes** (estimate; the pass was not run there) |
| Memory | No new tree or table |
| GPU | `solve_branch` runs on the CPU only. Good enough at these times |
| After the flop | **Not possible today:** it is refused below a flop decision. Rare postflop lines of a preflop solve stay as they are |
| HRC mode | Must stay as HRC is: the pass off there |

**Risks**

- **It can look more certain than it is.** The pass takes the ranges that lead to a spot as they are. It gives the right answer to them, not proof of the equilibrium. The mark stays.
- **Order matters.** A spot solved before the one above it answers the wrong range. Top down only.
- **One table was measured,** all-in or fold, plain ICM. ChipEV, bounties and raises are not tested.

## Before it is switched on for everyone

1. A failing test for the hang from this very spot, then the fix.
2. The pass on the table with raises, two seeds: do the seeds agree better, do common spots stay the same?
3. One ChipEV table and one with bounties.
4. A check that a solve without the pass gives the same numbers as before, to the last bit.
5. On by default only after that, and only by the owner's decision.

Points 1 to 4 are done (`results/rare_spots_2026-12-31/`). Open before point 5: the time it takes (two minutes at a six-handed table with raises), and ChipEV with raises, where two seeds stay 11 to 12 points a hand apart.
