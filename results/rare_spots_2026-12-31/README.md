# The pass over rare spots: measured (2027-01-01)

What `rare_spots: "all"` does on five tables, two seeds each. The plan and its first test against GTO Wizard:
`docs/design/finish_rare_spots_2026-12-29.md`; how the deals below a rare spot are dealt: `results/rare_dealing_2026-12-31/`. The pass is off by default.

**Result.** The pass solves every marked spot of these tables. Against the exact engine a rare spot loses a third
of what it lost, or less (next section). Two seeds agree within 0.1 to 0.2 points a hand on the ICM tables with all in or fold, 2.6 to 4.6 on ChipEV with
all in or fold, and 11 to 12 on ChipEV with raises. Common spots do not change. It costs time: 12 to 23 s after a 2M solve of a table with all in or fold, two minutes on the one
with raises.

## Together

**What was wrong.** Until then each marked spot got 100,000 deals against the average ranges, and 10,000 visits counted as solved. Against the exact engine that
made some spots much worse: 3 players, ChipEV, seed 1, `[R220, R550, F]` (BTN's answer to SB's re-raise, 876,000 visits) lost 0.4 chips a hand before and 174 after. The
spot below it, SB's answer to BTN's all-in, had learnt from deals of its own, and BTN did not follow. Two reasons. A spot solved alone finds its
best answer to the *average* of the player before it, who then has a better play; more deals make that worse. And an update counts as often as there were updates before
it, so 876,000 old visits outweigh all new ones.

**What is done now** (`mc/together.rs`). The rare decisions of a line take turns, in 20 rounds, each dealt from what the others play by then; old visits count as
at most 30,000; 400,000 deals for each.

Loss of a spot, chips a hand (100 = 1 big blind; ICM in the prizes' unit), mean and worst, by the exact engine with every decision held at what the answer plays;
3 players, 20M deals, one thread, seeds 1 to 3 (`tools/judge.mjs`, which has the tables). "Solved" and "not solved" by 100,000 visits before the pass.

| Table | Common: before, after | Not solved: before, after | Rare but solved: before, after |
|---|---:|---:|---:|
| ChipEV | 0.77 → 0.66 (worst 8.6) | 30.3 → **7.4** (35) | 3.4 → 10.0 (21) |
| ICM | 0.13 → 0.24 (11.5) | 1.98 → **0.11** (0.5) | 0.00 → 0.01 (0.1) |
| bounties | 0.07 → 0.09 (1.3) | 2.61 → **0.61** (5.9) | 0.92 → 1.38 (3.8) |
| satellite | 0.04 → 0.19 (5.1) | 3.09 → **1.11** (6.6) | 0.12 → 0.15 (0.2) |
| ChipEV, 30M deals | 0.29 → 0.33 (2.2) | 30.2 → **6.1** (23) | 2.3 → 13.2 (29) |

- **Solved rare spots on ChipEV read worse, and a part of it is real, about 0.04 big blinds.** Their "before" is the best answer to a player below them who plays badly: once that
  player is solved, the same strategy loses more. Left exactly as they were (row "held" below) they lose 113 on average, not 10. But with up to 1,000,000 visits before and 400,000 deals
  now they also have more noise than they had: a second way of measuring (the review's, other seeds) puts 2.3 to 6.3 chips, about 4 of the 10, down to that. Over 5 chips (0.05 big blinds) worse at 20M: ChipEV `[R220, F, R550]`, `[R220, R550, F]` and `[R220, C170, R550]` (BTN's answers
  to a re-raise), up to 20 chips.
- **Common decisions are the same to the last bit.** Their loss moves because those below them play better: ICM seed 2 `[C100, F, R220]` goes from 0.1 to 8 or more with every way
  of aiming that was tried.

**Ways tried** (ChipEV, 20M, seeds 1 to 3, mean and worst loss; `N`: what old visits count as at most; each spot dealt alone from average ranges, 100,000 deals, unless it
says together):

| Way | Common | Not solved | Rare but solved |
|---|---:|---:|---:|
| before the pass | 0.77 | 30.3 | 3.4 |
| alone, old visits in full (as it was) | 1.41 (57) | 7.5 (31) | 113 (534) |
| alone, solved ones below held, not updated | 1.40 (52) | 7.5 (35) | 113 (558) |
| alone, N = 100,000 | 0.71 (14) | 7.9 (42) | 32 (148) |
| alone, N = 30,000 | 0.73 (17) | 9.8 (85) | 14 (33) |
| alone, N = 10,000 | 0.73 (16) | 9.0 (44) | 36 (123) |
| together, N = 100,000, 100,000 deals | 0.66 (8) | 10.9 (50) | 21 (108) |
| together, N = 100,000, 400,000 deals | 0.68 (9) | 7.7 (94) | 11 (72) |
| together, N = 10,000, 200,000 deals | 0.83 (16) | 8.7 (37) | 15 (42) |
| together, N = 10,000, 400,000 deals | 0.76 (18) | 6.3 (27) | 11 (21) |
| **together, N = 30,000, 400,000 deals** | 0.69 (10) | 5.8 (31) | 8.0 (18) |
| together, N = 10,000, 1,000,000 deals | 0.69 (11) | 4.6 (42) | 5.3 (16) |

(The rows "together" are of trials with other numbers of rounds (50 to 1,000) and before a decision's deals from above were counted in; the table before this one is the program
as it is.) On the ICM table the ways differed little; bounties and satellite were run with the chosen one only. 3 seeds are few: differences of a third between two rows can be chance.

**Solved alone when opened:** opening one spot (seed 1, 12 spots) left it at 0.0 to 20 chips, like the pass.

**`gain`**, what a spot says of itself: rank correlation with the exact loss about 0.9 after the pass, its mean 0.65 to 0.85 of the true one; an estimate, no bound: above the true loss at 53 of 164 spots, at 36 by more than a tenth. Before the pass it says little.

## Settings

Release build, 4 cores (cloud container), 4 threads, CPU, Monte Carlo, pruned sampling, flops checked down, seeds 1 and 2, 400,000 deals a spot.

| Table | Stacks (chips, first to act first) | Blinds, ante | Payouts | Tree |
|---|---|---|---|---|
| satellite | 4550 1000 1250 367 927 163 1255 740 | 50/100, 12.5 from everyone | ICM, 4 x 250 | all in or fold |
| satellite, raises | the same | the same | the same | 2.2bb, 2.5x, all-in; flats per raise 1, 1, 0, 0 |
| bounties | 1000 1500 800 1200 2000 600 1400 1000 | 50/100, 12.5 from everyone | ICM 400/300/200/100, progressive bounties of 50 each | all in or fold |
| ChipEV | the same stacks as bounties | 50/100, big blind ante 100 (blind first) | chips | all in or fold |
| ChipEV, raises | 2500 2000 1800 3000 2200 2500 | 50/100, big blind ante 100 (blind first) | chips | as satellite, raises |

## Two seeds, before and after

"A hand": for every hand the action that differs most, all hands weighted by combos, hands never dealt left out. "Frequency": the same for the
decision's average over all 1,326 hands, whether they get there or not. Only the spots not solved in both seeds' plain solves.

| Table, deals of the solve | Spots solved by the pass | Solve, s | With the pass, s | A hand, points: before, after | Frequency: before, after | Hands without a strategy before |
|---|---:|---:|---:|---:|---:|---:|
| satellite, 2M | 151 / 151 | 2.6 | 25 | 9.4 → **0.08** | 14.1 → 0.07 | 84 % |
| bounties, 2M | 160 / 160 | 2.5 | 21 | 15.2 → **0.16** | 7.7 → 0.12 | 65 % |
| ChipEV, 2M | 127 / 121 | 2.6 | 15 | 27.1 → **4.6** | 3.6 → 1.4 | 36 % |
| ChipEV, 20M | 146 / 145 | 23 | 38 | 17.0 → **2.6** | 2.2 → 0.55 | 18 % |
| ChipEV with raises, 2M | 1,142 / 1,139 | 3.6 | 121 | 26.4 → **11.4** | 3.9 → 2.7 | 29 % |
| ChipEV with raises, 20M | 1,136 / 1,137 | 32 | 146 | 20.5 → **12.4** | 3.0 → **3.6** | 16 % |

None was refused or left. Common spots, two seeds apart before and after, points a hand: 2.2 and 2.3 (satellite), 1.9 and 1.9 (bounties), 6.8 and 6.7 (ChipEV 2M), 1.5 and 1.5
(ChipEV 20M), 9.6 and 9.6, 3.2 and 3.2 (ChipEV with raises, 2M and 20M). (With four threads two runs of one seed differ a little; with one thread the common
decisions are the same to the last bit: `crates/theta-api/tests/rare_spots.rs`.)

Before decisions learnt together (commit e8d025a23, 100,000 deals a spot, 10,000 visits solved) the pass left 0.22, 0.43, 9.4, 7.6, 16.0 and 13.7 points a hand in these rows, in 9, 5, 3, 2, 16 and
14 s. Two solves of a table with raises still hand down different ranges, and the pass cannot take that away: then the averages are 2.7 to 3.6 points apart. Two seeds that
agree are no proof that they are right either: that is what the exact engine above is for.

## Without the pass

Three hands, one thread, the program before this work against this one: every strategy and EV is the same to the last bit. What
differs: hands without a strategy are null instead of a mix, and the averages leave them out. (Checked on 2026-12-31, and two hands again on 2027-01-01: no number that is still there moved.)

## Not done

- No comparison with GTO Wizard after this work; the one in the design document was made with `solve_branch` by script.
- No 9-handed table, no FGS, no flop values, no GPU (the pass runs on the CPU).
- The exact engine was asked with three players only.
- The satellite with raises (2,799 spots, 2M) took 728 s with the pass, once, while other programs ran; 150 s before. Its seeds were not compared again.

`tools/judge.mjs THETA TABLE SEED DEALS` asks the exact engine; `tools/pass.mjs THETA TABLE DEALS [THREADS]` compares two seeds.
