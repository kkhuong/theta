# Bet-menu check on rainbow, two-tone and paired flops (2026-12-24)

Which small tree is good enough to label flop spots for the leaf net? Follow-up to `../tree_menu_check_2026-12-23`, whose four single-raised flops were
all monotone. **ChipEV, no ante, no rake.** Measurement only: no recipe, default, golden or data run is changed; the choice is the owner's.
Independently reviewed twice (see Review).

| tree | flop | flop raise | turn | river |
|---|---|---|---|---|
| **A0 = today's training tree** (`f33_t75_r-_jam_cap2`) | b33 | all-in only | b75 | all-in only |
| A (stood in for the training tree in the first round and in the plan below: right only in 3-bet pots) | b33 | 60 % and all-in | b75 | all-in only |
| C | b33 | 60 % and all-in | b75 | b75 |
| **C33** | b33 | 60 % and all-in | b75 | **b33** |
| D | b33 | 60 % and all-in | b75 | b33 b75 |
| RICH (the reference) | b25 b33 b50 b75 b125 | 60 % and all-in | b33 b75 b125 | b33 b75 b125 |

All-in is always offered; one raise per street; turn and river raises all-in only.

## Answer

Error of the label: BB's EV at the stop minus converged RICH, % of the pot, mean / mean size, weighted by how often each flop class is dealt.
BTN's error is the negative.

| pot (stack behind / pot) | today: A0, 2 % or 60 iterations | cheap fix: A, same stop | **C33, stop at 1 %** | C33, stop at 0.5 % |
|---|---|---|---|---|
| single-raised 25bb (5.1), 18 flops | **-1.81 / 1.81** | -0.87 / 0.87 | **-0.10 / 0.20** | +0.01 / 0.16 |
| single-raised 40bb (7.7), 9 flops | **-1.88 / 1.88** | -0.87 / 0.87 (7 flops) | **-0.04 / 0.26** | -0.00 / 0.24 |
| single-raised 100bb (17.7), 4 flops | -1.48 / 1.48 | -1.40 / 1.40 | -0.32 / 0.53 | -0.23 / 0.52 |
| single-raised 12bb (2.2), 7 flops | **-0.30 / 0.38** | +0.09 / 0.42 | +0.28 / 0.52 | +0.32 / 0.55 |
| solve time against today, 25-40bb | 1x | 1.4-1.6x | 4.0-6.5x | 6.4-8.4x |

**Recommendation** (for the owner to decide):
- **Single-raised pots at 25-40bb: C33, solved to 1 % without the 60-iteration cap.** To 0.5 % it also passes this folder's pass rule at 40bb (at 1 % it just misses there: 78 % of the flops within 0.5 %, 80 % needed).
- If that is too dear, **add the 60 % flop raise first**: alone it halves the error for about 1.5x the time.
- **3-bet pots (60bb, 100bb) and 12bb single-raised pots: keep today's tree and stop for now.** No tested tree is clearly better there on the range's EV, though today's is not exact either (mean size of the error 0.3-0.4 %).
  At 12bb A is an option for about 1.2x the time: same EV error, and a much cheaper flop strategy on the one flop tested (point 6).
- The generator does not know pot types, only a stack-to-pot ratio (0.6-15). In those terms: at 2.2-4.0 no tested tree clearly beats today's, and at 5.1 and up
  it is too small (17.7, the 100bb pot, is outside the generator's range). The switch point in between was not tested, and ratio and ranges change
  together here, so that boundary is a reading of the data, not a measurement.

**Why:**
1. **The biggest hole is the flop raise, not a bet size.** Without a 60 % raise the only flop raise is all-in, and the BB loses about 1.2 points at 25bb and 40bb (A0 -1.63 and -1.79, A -0.40 and -0.61, all converged).
   It is worst on paired flops (up to -2.8). A river b33 without the flop raise does not do it: -1.12 to -1.57 on the four flops tried at 25-40bb.
2. **Next is the river b33, not the river b75.** Converged, C33 passes the pass rule at 25bb and 40bb; C (river b75) passes at 25bb and fails at 40bb. D (both) is about as good as C33 and costs 1.2-1.6x as much.
3. **At 25-40bb the stop only matters once the tree is fixed.** For A0 the 2 % stop adds 0.1-0.2 points; for A it adds 0.3-0.5, for C33 0.4-0.7. C33 at today's stop is still -0.57 / 0.61 at 25bb.
4. **Monotone flops were not the problem.** Today's tree is low on every flop at 25bb, least on monotone and connected ones.
5. **In 3-bet pots A0 is as good as the bigger trees** (mean size of the error 0.37 % at 60bb and 0.29 % at 100bb; the others 0.20-0.34 %).
6. **The strategy suffers too, clearly so at 12bb; at 25bb the test is too noisy to say.** This matters where a tree's strategy is played or shown; the leaf net learns only EVs. Each tree's flop strategy was nodelocked into RICH for one player at a time, with the turn and river solved again and the opponent free to exploit it
   (two flops; % of the pot lost, after taking off what the same test costs RICH's own strategy, 0.1-0.3):

   | flop strategy of | 12bb Kh7d2c, BB / BTN | 25bb Kh7h2h, BB / BTN |
   |---|---|---|
   | A0 (today) | 0.73 / 1.14 | 0.40 / 0.57 |
   | A | 0.04 / 0.38 | 0.06 / 1.12 |
   | C33 | -0.01 / 0.34 | 0.05 / 0.46 |

   All of these are upper bounds: after only 100 more iterations RICH was still up to 1.9 % from converged. Taking off both players' remaining gaps leaves, for A0 before the self-check is taken off, at least
   0.34 / 0.92 at 12bb and nothing certain at 25bb. So at 12bb today's EV label is about right while the flop strategy behind it is clearly costly. Only lines whose bets the small tree has are nodelocked;
   against other sizes RICH plays freely, which hides any loss there.
   (Answering an unseen size with the nearest known one instead costs 3-30 %, `raw/loss_nearest`: that measures the translation, not the strategy.)

## Single-raised pots by flop type and stack

BB's EV in the small tree minus RICH, % of the flop pot, all solved to 0.1 % (menu error only). BTN's error is the negative.

**25bb** (4.5bb pot, 23bb behind; 18 flops, every class except trips; three-broadway flops counted with two broadway):

| flops | share of all flops | A0 (today) | A | C | C33 | D |
|---|---|---|---|---|---|---|
| rainbow (6) | 31 % | -1.77 | -0.58 | -0.23 | -0.05 | -0.01 |
| two-tone (6) | 47 % | -1.42 | -0.37 | -0.13 | +0.09 | +0.10 |
| paired rainbow (2) | 8.5 % | -2.38 | -0.10 | +0.08 | +0.26 | +0.26 |
| paired two-tone (2) | 8.5 % | -1.97 | -0.01 | +0.17 | +0.38 | +0.36 |
| monotone (2) | 5 % | -0.83 | -0.73 | -0.39 | -0.02 | -0.02 |
| **all, weighted** | | **-1.63** | **-0.40** | **-0.13** | **+0.08** | **+0.09** |
| mean size of the error | | 1.63 | 0.42 | 0.22 | 0.15 | 0.15 |
| worst flop | | -2.47 (9h5d2c) | -0.89 (8h4h2c) | -0.54 (7h6h5h) | +0.46 (KhKd4c) | +0.47 (KhKd4c) |
| share of flops within 0.5 % | | 0 % | 59 % | 97 % | 100 % | 100 % |
| pass rule | | **fails** | **fails** | passes | passes | passes |

**By stack** (weighted mean / mean size / worst):

| starting stack, behind | flops (share of all flops) | A0 (today) | A | C | C33 | D |
|---|---|---|---|---|---|---|
| 12bb, 10bb | 7 (40 %) | -0.20 / 0.41 / -0.85 | +0.16 / 0.46 / -0.74 | +0.25 / 0.51 / +0.80 | +0.37 / 0.59 / +0.86 | +0.35 / 0.57 / +0.86 |
| 25bb, 23bb | 18 (all classes) | -1.63 / 1.63 / -2.47 | -0.40 / 0.42 / -0.89 | -0.13 / 0.22 / -0.54 | +0.08 / 0.15 / +0.46 | +0.09 / 0.15 / +0.47 |
| 40bb, 37.8bb | 9 (52 %) | -1.79 / 1.79 / -2.83 | -0.61 / 0.61 / -1.26 | -0.24 / 0.35 / -0.82 | +0.03 / 0.25 / -0.45 | +0.10 / 0.24 / +0.48 |
| 100bb, 97.5bb | 4 (26 %) | -1.63 / 1.63 / -3.02 | -0.65 / 0.65 / -1.40 | -0.75 / 0.75 / -1.42 | -0.18 / 0.49 / -0.58 | -0.12 / 0.38 / -0.64 |

- At 40bb only C33 and D pass (converged); at 12bb and 100bb no tree does, but there are too few flops there for the rule to count.
- **C33 is worse than A on paired two-tone flops at 25bb** (+0.38 against -0.01; still inside 0.5 %).
- **12bb is a different problem.** The trees with a flop raise are *high* for the BB on six of seven flops, and more river sizes make it worse. Swapping or adding a flop b25 does not fix it (mean size 0.50 and 0.43).
  A turn b33 helps on the three flops tried (x:33/33/33: KhKd4c +0.31, AhTh4c +0.07, 8h4h2c -0.76), which is a lead, not a recommendation.
- Every flop, tree and size tried: `node analyse.mjs` (add `--bracket` for the convergence bracket of each gap).

**Which RICH sizes carry the gap** (Kh7h2h 25bb and Qh8h5h 40bb, both monotone; C = -0.24 and -0.82):

| change to C (flop b33, turn b75, river b75) | Kh7h2h 25bb | Qh8h5h 40bb |
|---|---|---|
| river b75 b125 | -0.24 | -0.81 |
| turn b33 b75 | -0.24 | -0.50 |
| flop with all five RICH sizes | -0.45 | -0.78 |
| river b33 b75 (= D) | +0.16 | -0.34 |
| river b33 b75 b125 | +0.18 | -0.29 |
| turn and river with all three RICH sizes | +0.18 | +0.01 |

## Early stop

BB's EV when the solve stops there, minus **converged RICH** (menu and early stop together; weighted mean / mean size; median iterations). The solve is checked every 20 iterations, as in the data run.

| stack | tree | today: 2 % or 60 | 1 % | 0.5 % | 0.1 % |
|---|---|---|---|---|---|
| 12bb | A0 | -0.30 / 0.38 (40) | -0.30 / 0.40 (60) | -0.25 / 0.40 (60) | -0.20 / 0.41 |
| 12bb | A | +0.09 / 0.42 (40) | +0.10 / 0.44 (60) | +0.13 / 0.44 (80) | +0.16 / 0.46 |
| 12bb | C33 | +0.20 / 0.47 (40) | +0.28 / 0.52 (60) | +0.32 / 0.55 (80) | +0.37 / 0.59 |
| 25bb | A0 | **-1.81 / 1.81 (60)** | -1.73 / 1.73 (80) | -1.71 / 1.71 (110) | -1.63 / 1.63 |
| 25bb | A | -0.87 / 0.87 (60) | -0.61 / 0.62 (80) | -0.47 / 0.48 (120) | -0.39 / 0.41 |
| 25bb | C | -0.73 / 0.76 (60) | -0.30 / 0.34 (100) | -0.19 / 0.25 (140) | -0.12 / 0.21 |
| 25bb | C33 | -0.57 / 0.61 (60) | **-0.10 / 0.20 (100)** | +0.01 / 0.16 (140) | +0.08 / 0.15 |
| 25bb | D | -0.66 / 0.70 (60) | -0.13 / 0.23 (120) | +0.01 / 0.15 (160) | +0.09 / 0.15 |
| 40bb | A0 | **-1.88 / 1.88 (60)** | -1.89 / 1.89 (80) | -1.87 / 1.87 (120) | -1.79 / 1.79 |
| 40bb | A | -0.87 / 0.87 (60) | -0.63 / 0.63 (100) | -0.59 / 0.59 (120) | -0.56 / 0.56 |
| 40bb | C | -0.62 / 0.74 (60) | -0.27 / 0.43 (120) | -0.23 / 0.38 (160) | -0.20 / 0.32 |
| 40bb | C33 | -0.40 / 0.56 (60) | **-0.04 / 0.26 (120)** | -0.00 / 0.24 (180) | +0.03 / 0.25 |
| 100bb | A0 | -1.48 / 1.48 (60) | -1.77 / 1.77 (120) | -1.71 / 1.71 (190) | -1.63 / 1.63 |
| 100bb | A | -1.40 / 1.40 (60) | -0.78 / 0.78 (140) | -0.71 / 0.71 (190) | -0.65 / 0.65 |
| 100bb | C33 | -1.21 / 1.21 (60) | -0.32 / 0.53 (200) | -0.23 / 0.52 (290) | -0.18 / 0.49 |

(A and C: 16 flops at 25bb and 7 at 40bb, because the first round's rows have no EV per check. C33, D and A0: 18 and 9. On the common flops C33 at today's stop is -0.55 / 0.60 and -0.35 / 0.53, so the comparison holds.)

C33's small mean at 1 % is partly luck: the early stop (low) cancels a slightly high menu. Its mean size, 0.20-0.26, is the fairer number.

**Seen in the generator's own labels too** (`label_check.mjs`): 30 ICM spots of `../leafnet_teacher_2026-12-21`, same tree A0 and rounding, today's stop minus 0.3 % / 200 iterations: the OOP player -0.98 % ± 0.37 (standard error)
of the pot's prize-money swing (24 of 30 spots below 0), the IP player -1.13 % ± 0.80 (25 of 30). That is larger than A0's stop error here in ChipEV; why was not looked into. It is an average over the
range; per-hand errors were not looked at. The optional warm start would change this bias and was not measured.

## Solve time and memory

Alone on a 4-vCPU cloud machine, f32, faster engine (A0 timed in a separate run from the others in single-raised pots); the multiple is against A0 at today's stop. Every tree at every stop: `node analyse2.mjs`.

| spot | A0 today | A today's stop | A 1 % | C33 today's stop | C33 1 % | C33 0.5 % | D 1 % | memory A0 / A / C33 / D, GB |
|---|---|---|---|---|---|---|---|---|
| 12bb Kh7d2c | 8 s | 1.2x | 1.8x | 1.8x | 2.7x | 3.6x | 3.0x | 0.6 / 0.8 / 1.3 / 1.6 |
| 25bb Kh7h2c | 9 s | 1.5x | 2.1x | 2.5x | 4.9x | 8.2x | 6.7x | 0.4 / 0.6 / 1.3 / 2.0 |
| 25bb 8h4h2c | 9 s | 1.5x | 2.0x | 2.4x | 4.0x | 6.4x | 6.3x | 0.4 / 0.7 / 1.4 / 2.1 |
| 40bb Kh7d2c | 15 s | 1.4x | 2.8x | 2.8x | 6.5x | 8.4x | 9.8x | 0.6 / 1.1 / 2.6 / 3.8 |
| 40bb QhJh9c | 9 s | 1.6x | 2.6x | 3.0x | 5.9x | 7.9x | 7.3x | 0.4 / 0.6 / 1.5 / 2.2 |
| 100bb 8h4h2c | 7 s | 1.7x | 4.0x | 3.3x | 10.9x | 16.4x | 15.4x | 0.3 / 0.5 / 1.3 / 2.1 |
| 60bb 3-bet Kh7h2c | 2 s | 1.1x | 1.7x | 2.0x | 2.9x | 4.9x | - | 0.1 / 0.1 / 0.2 / - |

## 3-bet pots

BB's EV minus RICH, plain averages (mean / mean size / worst / flops within 0.5 %). RICH, A, B and C are the first round's rows; A0, C33 and D are new.

| stack | flops | A0 (today) | A | C | C33 | D | B |
|---|---|---|---|---|---|---|---|
| 60bb | 16 | -0.02 / 0.37 / 0.84 / 12 | -0.01 / 0.31 / 0.73 / 13 | +0.03 / 0.31 / 0.65 / 13 | +0.21 / 0.34 / 0.68 / 12 | +0.16 / 0.32 / 0.63 / 12 | +0.04 / 0.29 / 0.63 / 13 |
| 100bb | 6 | -0.15 / 0.29 / 0.62 / 5 | -0.10 / 0.26 / 0.60 / 5 | -0.03 / 0.21 / 0.63 / 5 | +0.23 / 0.26 / 0.66 / 5 | +0.18 / 0.25 / 0.54 / 5 | -0.02 / 0.20 / 0.57 / 5 |

A0's 2 % stop adds only 0.02-0.08 points there. It is a little low on dry king- and ace-high flops and high on low connected ones (7h6d5c +0.84); the errors cancel on average. Three-bet pots at 12-40bb were not run.

## What is unchecked

- **Ranges:** 12, 25 and 40bb all use the study's 40bb ranges, 100bb its 100bb ranges. None is a solver export of exactly this spot; 12bb is furthest from a real one.
- **One flop per class** (monotone two per depth), so no spread inside a class; differences between classes under about 0.3 points mean nothing. No trips.
- **C33 and D were chosen after seeing two monotone flops** (Kh7h2h 25bb, Qh8h5h 40bb). A0 was added after the review, on every flop. The 1 % stop was read off the same data it is judged on.
- **Stack-to-pot ratios below 2.2 (about 40 % of the spots the generator draws at its defaults), above 7.7 up to its limit of 15 (about 21 %)**, and between 4.0 and 5.1. Other flop raise sizes than 60 %: RICH has only that one too, so the gain from the raise is measured against a reference that shares it.
- Only BTN against BB, equal stacks, ChipEV. The training data is ICM. No 60bb single-raised pots, no 3-bet pots under 60bb. 100bb 7h7d3h RICH stopped at its 1000-iteration cap at 0.204 %.
- **Whether better labels give a better net was not tested**, nor whether 4-6x dearer labels beat 4-6x more of today's labels, nor per-hand label errors: everything above is the EV of the whole range.
- The nodelock test covers two flops, both king-high, none of them paired, and none at 40bb.
- No GPU was tried.

## Checks on the method

- **First round re-read:** all 122 flop rows are consistent (same ranges, pot, stacks, raises and all-in; only the menu differs), signs and scripts are right. One sentence on its error bounds was wrong and is corrected in its own commit.
- **16-bit against f32:** Kh7h2c RICH -0.004 %, 7h6h5h RICH +0.001 %, Kh7h2h RICH -0.005 % of the pot. Agree well within the noise, so RICH ran in 16-bit; its accuracy is 0.10 % at 12 and 25bb, 0.15 % at 40 and 100bb.
- **Faster CPU engine** (`theta-cpu-speed-1223`): same EVs, exploitability and iteration counts as this branch on A and C (Kh7h2h 25bb, f32 and 16-bit); about 1.45x as fast. **All new rows and times here are from that engine**, which is not merged on this branch; its comparison rows were not kept.
- **Nodelock test:** RICH's own strategy nodelocked into RICH loses 0.000003-0.000004 % of the pot (Kh7h2h, 60bb 3-bet pot). In the flop-only test RICH is solved on for 100 iterations, and its own strategy then costs 0.09-0.33 %: the noise of that test.
- **Rented machines:** two CPU pods, $1.45 + $1.43 = **$2.89** of the $5 (Runpod billing); both terminated, files checksummed (`raw/pod2/SHA256SUMS`), rows in `../gpu_cloud/ledger.tsv`.

## Review

An agent that did not write this recomputed every table from the raw rows with its own script, twice, on 2026-12-24. First pass: the tables matched, but A was not the training tree (the flop raise), C33 at 1 % missed
the pass rule at 40bb, and the split by pot type was really one by stack-to-pot ratio. Second pass, after the A0 rows, timing and nodelock test were added: the tables matched (one rounding slip), A0 is the
generator's default tree in the code, the flop-raise finding and the C33 advice follow from the data; the nodelock claims and the advice for shallow pots were too strong. All of it is corrected above.
These corrections, and the claims that the faster engine gives the same results, were not checked by it.

## Reproduce

`node analyse.mjs`, `node analyse2.mjs`, `node label_check.mjs` rebuild every table from `raw/`. Solves: `cargo run --release -p theta-postflop --example tree_menu -- flop srp25@Kh7h2c <dir> --trees A,C,x:33/75/33,x:33/75/33+75 --accuracy 0.1 --max-iters 1000 --every 20`
(`x:flop/turn/river` is a custom menu, a fourth part `/0` drops the sized flop raise, `--compressed` is 16-bit storage). `pod.sh` and `queue.sh` ran the rented machines.
Today's tree: `--trees A0`. Nodelock test: `--trees RICH,SELF,A0,A,x:33/75/33 --accuracy 0.2 --loss --loss-flop 100 --flop-only-loss --in-menu` (f32, about 8-14 GB).

## Plan (fixed before the results)

**Question.** Leaf-net data labels a flop spot with both players' EV at the flop, solved in the small tree A. In single-raised pots, how far is
that from the EV in the RICH tree on the flops that are dealt most, and is C (A plus a river b75) or another small tree enough?

**Spots.** BTN opens, BB calls: 25bb (4.5bb pot, 23bb behind) and 40bb (4.9bb pot, 37.8bb behind); 100bb only if money is left. The same
ranges as the first round: both depths use the study's 40bb ranges, so **the 25bb ranges are not from a 25bb solve**, and none of the
ranges is a solver export of exactly this spot. Same menu for both players, all-in always offered, one raise per street
(flop raise 60 % of the pot or all-in; turn and river raises all-in only).

| tree | flop | turn | river |
|---|---|---|---|
| RICH | b25 b33 b50 b75 b125 | b33 b75 b125 | b33 b75 b125 |
| A (the training tree's menu) [corrected later: without its flop raises, see the top] | b33 | b75 | all-in only |
| C | b33 | b75 | b75 |
| B | b33 b75 | b75 | b75 |

Cheaper candidates and the search for the RICH sizes that carry the gap are added after the first flops, and marked as chosen after seeing data.

**Flops.** `flops.tsv`: 16 boards, one for each class of rainbow, two-tone, paired rainbow and paired two-tone flops, with the number of the 22,100
flops each class holds. Run in the listed order at 25bb; 7 of them also at 40bb. Monotone (1,144 flops, 5.2 %) uses the first round's two flops per
depth. Three-broadway flops (600) are counted with "two broadway or more"; trips (52) are left out.

**Accuracy.** Small trees to 0.1 % of the pot. RICH to 0.1 % if the time per flop allows it, 0.15 % otherwise; the value reached is in every row.
A tree's game value lies between OOP EV minus IP's gain and OOP EV plus OOP's gain (gain = best response minus EV), so each gap gets such a bracket.
The EV at every check is recorded, so the drift of the EV itself is visible. 16-bit storage is used for RICH only if f32 and 16-bit agree within
0.05 % of the pot on flops where both fit.

**Gap** = BB's EV in the small tree minus BB's EV in RICH, % of the flop pot (BTN's gap is the negative).

**Pass rule**, for each tree and depth, on the flops with a RICH reference, weighted by class size:
1. weighted mean of |gap| at most 0.3 %;
2. weighted mean gap (signed) between -0.25 % and +0.25 %;
3. flops holding at least 80 % of the weight have |gap| at most 0.5 %.

**C over A**: worth recommending if C passes where A fails, or if it lowers the weighted |gap| by at least 0.15 points, without any class getting worse by
more than 0.15 points. The cost (solve time and memory against A) is reported beside it; the choice is the owner's.

**What this many flops can show.** Whether A's low BB value holds outside monotone flops, its typical size, and big differences between suit
patterns. **What they cannot:** a class's own average (one flop per class: no spread inside it), differences between classes below about 0.3 points, the
worst flop, other positions or ranges, or what happens at real 25bb ranges.

**Added 04:45 UTC, before any result at these depths** (the owner's new rule: every test covers a spread of stacks as well as flops; HANDOFF.md):
- 12bb (4.5bb pot, 10bb behind; the same 40bb-study ranges, so further from a real 12bb solve than any other depth): Kh7d2c, AhTh4c, KhKd4c, 7h7d3h, 8h4h2c,
  9h8d6c, Kh7h2h.
- 100bb (5.5bb pot, 97.5bb behind; the study's 100bb ranges): AhTh4c, 7h7d3h, 8h4h2c, Kh7h2h, as far as the money goes.
- At these depths there are too few flops for the pass rule: they show the direction only.

**Candidate chosen after seeing data** (04:58 UTC, from the sizes tried on Kh7h2h 25bb and Qh8h5h 40bb, both monotone): **D** = C plus a river b33 (flop b33, turn b75, river
b33 b75), run on every flop; and flop b33, turn b75, river b33 alone as the version of the same cost as C.
