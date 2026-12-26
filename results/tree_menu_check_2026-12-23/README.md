# Bet-menu check: does a small fixed menu give the same flop-root values as a rich menu? (2026-12-23)

Measurement only. No recipe, default, golden or test was changed. Code: `crates/theta-postflop/examples/tree_menu.rs`
(`tree_menu list | estimate | flop | sub`); tables below are generated from `raw/*.jsonl` by `summarize.mjs`
(node only); drivers `run_all.sh`, `run_all2.sh`, `run_all3.sh` are the command lines actually used (the first two were
stopped part-way and replaced by the next, see "What was run"). Branch `theta-tree-menu-check`, from
`theta-tree-study-rerun` (contains `theta-zero-reach-fix`: checked with `git merge-base --is-ancestor`).

**The first round (everything after the next section) covers far fewer spots than the 24-30 asked for** (see "What was run" and "Open questions"): the machine
was 4 cores / 15 GB, and a RICH flop solve to 0.05 % of the pot takes 33-46 minutes even on the smallest spots; on
single-raised pots with a rainbow flop RICH does not fit in memory in f32 (it does on monotone flops, see the correction below). Read every number below as "this spot, this depth", not as a
verdict over the draft's whole range.

## Wider flop set (follow-up, 2026-12-23/24): read this first

26 flops now have a RICH reference (the first round, below, had 2, both dry rainbow boards; **where the two disagree this
section replaces its conclusions**, notably "no small menu is within 0.5 %"). Same trees, ranges and EV definition as below;
release build; A, B, C to 0.05 % of the pot in 3-bet pots and 0.1 % in single-raised pots, RICH to 0.1 % (K72 rainbow 0.05 %).
Two RICH solves stopped at their iteration cap: srp25 Kh7h2h 0.122 %, srp40 Ah8h3h 0.107 %. Gaps up to about 0.1 % are noise,
and each EV can be too low by up to that player's own best-response gain and too high by up to the opponent's (the two gains sum to
twice the exploitability shown).
Drivers `run_flops.sh`; table: `node compare.mjs`. Very small flop bets (1.1bb, b15): `small_bets.md`. ChipEV, **no ante**.

|EV minus RICH| in % of the pot, max / median (flops within 0.5 %):

| depth | flops | A | B | C |
|---|---|---|---|---|
| 3-bet pot 60bb, BB vs BTN | 16 | 0.73 / 0.28 (13) | 0.63 / 0.26 (13) | 0.65 / 0.30 (13) |
| 3-bet pot 100bb, BB vs BTN | 6 | 0.60 / 0.21 (5) | 0.57 / 0.10 (5) | 0.63 / 0.10 (5) |
| SRP 25bb, BTN vs BB | 2, monotone | 0.77 / 0.74 (0) | 0.54 / 0.39 (1) | 0.54 / 0.39 (1) |
| SRP 40bb, BTN vs BB | 2, monotone | 1.25 / 1.13 (0) | 0.82 / 0.63 (1) | 0.82 / 0.63 (1) |

Per flop, OOP (BB) EV minus RICH, % of the pot:

| spot | suits | A | B | C | RICH exploitability % pot |
|---|---|---|---|---|---|
| srp25_7h6h5h | monotone | -0.77 | -0.54 | -0.54 | 0.094 |
| srp25_Kh7h2h | monotone | -0.70 | -0.23 | -0.24 | 0.122 MISSED |
| srp40_Ah8h3h | monotone | -1.01 | -0.43 | -0.44 | 0.107 MISSED |
| srp40_Qh8h5h | monotone | -1.25 | -0.82 | -0.82 | 0.097 |
| tbp100_7h6h5c | two-tone | 0.40 | 0.41 | 0.39 | 0.098 |
| tbp100_7h6h5h | monotone | -0.17 | -0.04 | -0.04 | 0.097 |
| tbp100_Kh7h2h | monotone | 0.10 | 0.12 | 0.12 | 0.098 |
| tbp100_KhKd4h | two-tone | -0.24 | -0.07 | -0.07 | 0.098 |
| tbp100_QhJh9c | two-tone | -0.07 | 0.01 | 0.02 | 0.100 |
| tbp100_a94r | rainbow | -0.60 | -0.57 | -0.63 | 0.097 |
| tbp60_7h6d5c | rainbow | 0.24 | 0.24 | 0.30 | 0.094 |
| tbp60_7h6h5c | two-tone | 0.43 | 0.47 | 0.48 | 0.093 |
| tbp60_7h6h5h | monotone | 0.52 | 0.51 | 0.51 | 0.093 |
| tbp60_9h9d3c | rainbow | -0.04 | 0.07 | 0.06 | 0.098 |
| tbp60_9h9d3h | two-tone | 0.40 | 0.49 | 0.50 | 0.092 |
| tbp60_Ah9d4c | rainbow | -0.64 | -0.62 | -0.62 | 0.097 |
| tbp60_Ah9h4c | two-tone | -0.37 | -0.29 | -0.30 | 0.098 |
| tbp60_Ah9h4h | monotone | 0.16 | 0.19 | 0.19 | 0.095 |
| tbp60_Kh7h2c | two-tone | -0.37 | -0.09 | -0.30 | 0.096 |
| tbp60_Kh7h2h | monotone | 0.24 | 0.26 | 0.26 | 0.093 |
| tbp60_KhKd4c | rainbow | -0.28 | -0.25 | -0.23 | 0.093 |
| tbp60_KhKd4h | two-tone | -0.15 | -0.06 | -0.08 | 0.094 |
| tbp60_QhJd9c | rainbow | 0.27 | 0.31 | 0.31 | 0.094 |
| tbp60_QhJh9c | two-tone | 0.10 | 0.12 | 0.14 | 0.095 |
| tbp60_QhJh9h | monotone | -0.02 | -0.05 | -0.05 | 0.095 |
| tbp60_k72r | rainbow | -0.73 | -0.63 | -0.65 | 0.050 |

What the numbers show:
- **3-bet pots: A, B and C are about equally close.** The river b75 (C) and flop b75 (B) rarely move the EV by more than 0.1 %.
  The misses over 0.5 % are K72 rainbow, A94 rainbow (both depths) and, at 60bb, 765 monotone.
- **The sign depends on the flop.** Small menus undervalue the BB on dry high-card boards and overvalue it on low
  connected ones; at 60bb the mean signed error is about 0 (A -0.02, B +0.04, C +0.03), so the error is a per-board bias.
- **Suits**: K72 and A94 move by 0.8-1.0 points from rainbow to monotone; QJ9 and 765 by about 0.3-0.4.
- **Single-raised pots: A is 0.70-1.25 % low for the BB on all four flops.** C (river b75) recovers 0.23-0.57 points; B adds
  nothing to C (within 0.01). B and C still miss 0.5 % on 765 (25bb) and Q85 (40bb).
- **Cost in SRP (monotone):** A 39-46 s, C 85-94 s, B 117-196 s, RICH 29-53 min; trees 0.3 / 0.6 / 0.9-1.1 / 6.6-9.6 GB.

Limits: every SRP flop with RICH is monotone (rainbow at 25-100bb needs 23-43 GB in f32); no SRP 100bb flop has RICH; which RICH
sizes B and C are missing in SRP was not tested; nodelock EV loss (item 3) still not run. Solve times from runs that shared
the machine or were paused (tbp60 7h6d5c RICH, QhJh9c, Kh7h2h) are not usable as timings.

## Question and set-up

Leaf-net data labels each flop spot with each player's range EV at the flop root, solved in a fixed small bet tree
(`datagen/mixes.json`: flop b33, turn b75, river all-in only, cap 2). Does that equal the flop-root EV of a rich tree?

- **EV**: each player's expected share of the pot at the flop root, in chips, under both players' average strategies
  (1 bb = 10 chips; the two EVs sum to the pot, so OOP diff = minus IP diff). Chip EV, no ICM, no rake.
  Shown in bb and as % of the starting flop pot.
- **Ante**: none. Pots are the preflop money (open/3-bet and calls plus dead blinds), as `tree_study` and the quality suite define them.
- **Same menu for both players** on every street (OOP may lead), all-in always offered, **cap 2** bets/raises per street
  (the first bet counts as one; so one raise), raises: flop 60 % of the pot after calling plus all-in, turn and river
  all-in only (`tree_study`'s raise rule). Sizes are % of the pot.

| tree | flop | turn | river |
|---|---|---|---|
| RICH | b25 b33 b50 b75 b125 + all-in | b33 b75 b125 + all-in | b33 b75 b125 + all-in |
| A (current draft) | b33 + all-in | b75 + all-in | all-in only |
| A0 | A with `mixes.json`'s raise rule exactly (no sized flop raise: raises all-in only) | same | same |
| B (proposed) | b33 b75 + all-in | b75 + all-in | b75 + all-in |
| C (B minus flop b75) | b33 + all-in | b75 + all-in | b75 + all-in |
| X1 (decomposition) | b25 b33 b50 b75 b125 + all-in | b75 + all-in | b75 + all-in |
| X2 (decomposition) | b33 + all-in | b33 b75 b125 + all-in | b33 b75 b125 + all-in |
| X3 (decomposition) | b33 + all-in | b75 + all-in | b33 b75 b125 + all-in |

A, B, C use `tree_study`'s flop raise (60 % + all-in), not `mixes.json`'s all-in-only raise, so that the only thing that
differs between RICH, A, B, C is the bet menu; A0 is the literal recipe. (A vs A0: 0.07 % of the pot on tbp60_k72r.)
**Added 2026-12-24:** that holds in 3-bet pots only. In single-raised pots at 25-40bb A0, the tree the data is really made with, is about 1.2 points further below RICH than A
(`../tree_menu_flops_2026-12-24/README.md`), so the single-raised gaps of A in this file are too small for today's labels.

- **Ranges**: `tree_study`'s fixed study ranges (BB vs BTN, BTN open, CO open, BTN flat vs CO, 3-bet and call ranges;
  written for that study). 25bb single-raised pots use the 40bb ranges (BTN open `BTN_OPEN_40`, BB `BB_VS_BTN_40`)
  because there is no 25bb range in the repository: **my choice, not a solved 25bb range**. 60bb 3-bet pots use the 100bb
  BB 3-bet / BTN call ranges, BB 3-betting to 9bb (pot 18.5bb, 51bb behind): also my choice.
- **Spots** (positions, pot, behind): SRP 25bb BTN (2bb) vs BB 4.5bb pot, 23bb behind; SRP 40bb BTN (2.2bb) vs BB 4.9bb,
  37.8bb; SRP 100bb BTN (2.5bb) vs BB 5.5bb, 97.5bb (turn/river subgames only); 3-bet pot 60bb BB (9bb) vs BTN call 18.5bb,
  51bb; 3-bet pot 100bb BB (11bb) vs BTN call 22.5bb, 89bb; 3-bet pot 100bb BTN (8bb) vs CO call 17.5bb, 92bb (CO OOP).
- **Accuracy**: exploitability (mean of the two best-response gains) checked every 10 iterations, solved to the target
  in the "its" and "exploit" columns. Small trees (A, A0, B, C): 0.05 % of the pot, except SRP 40bb at 0.1 %. RICH:
  tbp60_k72r 0.05 % (1100 iterations), tbp100_a94r **0.1 %** (620 iterations; 0.05 % was not affordable). X1-X3: 0.1 %.
  Subgames: 0.1 % with at most 800 iterations; a `*` after an iteration count means the cap was hit first.
  With both gaps at most ~0.05-0.1 % of the pot, each EV is within about that of its equilibrium value, so differences
  of 0.1 % of the pot or less between rows are noise.
- **Noise band** (item 2): RICH's own exploitability at the end of the solve: tbp60_k72r 0.050 % of the pot (per-player
  gaps 0.011 / 0.007 bb), tbp100_a94r 0.097 % (see the `gap_bb` field in the raw lines).
- Profile `fast-test` (release optimisation, no LTO, debug assertions on), f32 storage, suit-isomorphic trees, 4 threads. Solve
  times are wall-clock on a 4-core Linux VM and are the only cost numbers here (not comparable with the Mac's).

## Results

Flop root: OOP and IP range EV per tree (peak RSS is the process-wide peak up to that solve; one process per spot).
'Diff vs RICH' / 'diff vs A' are OOP EV differences in % of the pot (IP is the negative). Summaries: max / median / number of spots.

| spot | tree | OOP EV bb | OOP % pot | IP EV bb | IP % pot | OOP diff vs RICH, % pot | OOP diff vs A, % pot | its | exploit % pot | solve s | tree GB | peak RSS GB |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| srp25_k72r Kh7d2c 4.5bb pot, 23bb behind | B | 1.544 | 34.31 | 2.956 | 65.69 | - | 0.29 | 580 | 0.050 | 1133 | 2.97 | 3.08 |
| srp25_k72r Kh7d2c 4.5bb pot, 23bb behind | C | 1.544 | 34.31 | 2.956 | 65.69 | - | 0.29 | 460 | 0.049 | 788 | 2.20 | 2.29 |
| srp25_k72r Kh7d2c 4.5bb pot, 23bb behind | A | 1.531 | 34.02 | 2.969 | 65.98 | - | 0.00 | 370 | 0.049 | 347 | 1.06 | 1.12 |
| srp40_k72r Kh7d2c 4.9bb pot, 37.8bb behind | B | 1.667 | 34.03 | 3.233 | 65.97 | - | 0.64 | 530 | 0.097 | 1575 | 3.88 | 4.01 |
| srp40_k72r Kh7d2c 4.9bb pot, 37.8bb behind | A | 1.636 | 33.40 | 3.264 | 66.60 | - | 0.00 | 300 | 0.097 | 256 | 1.06 | 1.12 |
| tbp100_a94r Ac9d4h 22.5bb pot, 89bb behind | RICH | 13.683 | 60.82 | 8.817 | 39.18 | 0.00 | 0.60 | 620 | 0.097 | 1969 | 4.13 | 4.62 |
| tbp100_a94r Ac9d4h 22.5bb pot, 89bb behind | B | 13.556 | 60.25 | 8.944 | 39.75 | -0.57 | 0.03 | 370 | 0.050 | 204 | 0.48 | 0.56 |
| tbp100_a94r Ac9d4h 22.5bb pot, 89bb behind | C | 13.541 | 60.18 | 8.959 | 39.82 | -0.63 | -0.04 | 370 | 0.049 | 119 | 0.30 | 0.35 |
| tbp100_a94r Ac9d4h 22.5bb pot, 89bb behind | A | 13.549 | 60.22 | 8.951 | 39.78 | -0.60 | 0.00 | 320 | 0.048 | 68 | 0.18 | 0.22 |
| tbp100_k72r Kh7d2c 22.5bb pot, 89bb behind | B | 14.123 | 62.77 | 8.377 | 37.23 | - | 0.27 | 410 | 0.050 | 207 | 0.51 | 0.58 |
| tbp100_k72r Kh7d2c 22.5bb pot, 89bb behind | C | 14.107 | 62.70 | 8.393 | 37.30 | - | 0.20 | 460 | 0.048 | 138 | 0.32 | 0.37 |
| tbp100_k72r Kh7d2c 22.5bb pot, 89bb behind | A | 14.063 | 62.50 | 8.437 | 37.50 | - | 0.00 | 340 | 0.049 | 76 | 0.19 | 0.23 |
| tbp100_t84r_co Ts8c4d 17.5bb pot, 92bb behind | B | 5.523 | 31.56 | 11.977 | 68.44 | - | 0.05 | 440 | 0.048 | 268 | 0.60 | 0.70 |
| tbp100_t84r_co Ts8c4d 17.5bb pot, 92bb behind | C | 5.523 | 31.56 | 11.977 | 68.44 | - | 0.05 | 480 | 0.050 | 212 | 0.45 | 0.52 |
| tbp100_t84r_co Ts8c4d 17.5bb pot, 92bb behind | A | 5.514 | 31.51 | 11.986 | 68.49 | - | 0.00 | 360 | 0.050 | 80 | 0.21 | 0.26 |
| tbp60_k72r Kh7d2c 18.5bb pot, 51bb behind | RICH | 11.571 | 62.55 | 6.929 | 37.45 | 0.00 | 0.73 | 1100 | 0.050 | 2775 | 2.90 | 3.24 |
| tbp60_k72r Kh7d2c 18.5bb pot, 51bb behind | X1 rich flop, turn b75, river b75 | 11.460 | 61.95 | 7.040 | 38.05 | -0.60 | 0.13 | 360 | 0.096 | 321 | 0.93 | 1.05 |
| tbp60_k72r Kh7d2c 18.5bb pot, 51bb behind | X3 flop b33, turn b75, river rich | 11.473 | 62.02 | 7.027 | 37.98 | -0.53 | 0.19 | 420 | 0.098 | 216 | 0.58 | 0.65 |
| tbp60_k72r Kh7d2c 18.5bb pot, 51bb behind | X2 flop b33, turn rich, river rich | 11.486 | 62.09 | 7.014 | 37.91 | -0.46 | 0.27 | 390 | 0.097 | 405 | 1.16 | 1.30 |
| tbp60_k72r Kh7d2c 18.5bb pot, 51bb behind | B | 11.454 | 61.92 | 7.046 | 38.08 | -0.63 | 0.09 | 410 | 0.050 | 238 | 0.51 | 0.58 |
| tbp60_k72r Kh7d2c 18.5bb pot, 51bb behind | C | 11.451 | 61.90 | 7.049 | 38.10 | -0.65 | 0.08 | 360 | 0.049 | 132 | 0.32 | 0.37 |
| tbp60_k72r Kh7d2c 18.5bb pot, 51bb behind | A | 11.437 | 61.82 | 7.063 | 38.18 | -0.73 | 0.00 | 290 | 0.047 | 70 | 0.19 | 0.23 |
| tbp60_k72r Kh7d2c 18.5bb pot, 51bb behind | A0 (mixes.json exact) | 11.423 | 61.75 | 7.077 | 38.25 | -0.80 | -0.07 | 290 | 0.048 | 57 | 0.16 | 0.23 |
| tbp60_qjtt QhJh9c 18.5bb pot, 51bb behind | B | 8.183 | 44.23 | 10.317 | 55.77 | - | 0.03 | 310 | 0.049 | 85 | 0.28 | 0.33 |
| tbp60_qjtt QhJh9c 18.5bb pot, 51bb behind | C | 8.186 | 44.25 | 10.314 | 55.75 | - | 0.04 | 290 | 0.049 | 55 | 0.17 | 0.21 |
| tbp60_qjtt QhJh9c 18.5bb pot, 51bb behind | A | 8.178 | 44.21 | 10.322 | 55.79 | - | 0.00 | 210 | 0.047 | 28 | 0.10 | 0.13 |

### Summaries

Summary vs RICH: |EV diff| in % of the pot (max / median / n spots)

| depth | A | A0 | B | C |
|---|---|---|---|---|
| 3bp 100bb | 0.60 / 0.60 / 1 | - | 0.57 / 0.57 / 1 | 0.63 / 0.63 / 1 |
| 3bp 60bb | 0.73 / 0.73 / 1 | 0.80 / 0.80 / 1 | 0.63 / 0.63 / 1 | 0.65 / 0.65 / 1 |

Summary vs A: |EV diff| in % of the pot (max / median / n spots)

| depth | A0 | B | C |
|---|---|---|---|
| SRP 25bb | - | 0.29 / 0.29 / 1 | 0.29 / 0.29 / 1 |
| SRP 40bb | - | 0.64 / 0.64 / 1 | - |
| 3bp 100bb | - | 0.27 / 0.05 / 3 | 0.20 / 0.05 / 3 |
| 3bp 60bb | 0.07 / 0.07 / 1 | 0.09 / 0.06 / 2 | 0.08 / 0.06 / 2 |

### Turn- and river-rooted subgames (OOP EV; * = iteration cap hit before 0.1 %)

| spot | root | runout | board | pot bb | behind bb | OOP EV bb: RICH | one-size (b75+AI) | all-in only | one-size minus RICH, % pot | all-in minus RICH, % pot | its RICH/one/AI | solve s RICH/one/AI |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| srp100_k72r | turn | blank | Kh7d2c3s | 9.13 | 95.69 | 2.927 | 2.937 | 3.474 | 0.11 | 5.99 | 800*/330/310 | 17.9/1.7/0.4 |
| srp100_k72r | turn | flush | Kh7d2cAc | 9.13 | 95.69 | 2.941 | 2.926 | 3.313 | -0.17 | 4.07 | 790/290/130 | 18.1/1.4/0.1 |
| srp100_k72r | turn | straight | Kh7d2cAs | 9.13 | 95.69 | 2.909 | 2.905 | 3.297 | -0.05 | 4.25 | 660/380/140 | 14.1/1.8/0.1 |
| srp100_k72r | turn | pair | Kh7d2cKs | 9.13 | 95.69 | 2.705 | 2.805 | 3.461 | 1.10 | 8.29 | 670/300/350 | 9.8/1.1/0.3 |
| srp100_k72r | river | blank | Kh7d2c3s8c | 9.13 | 95.69 | 3.530 | 3.414 | 3.774 | -1.27 | 2.68 | 300/170/70 | 0.1/0.0/0.0 |
| srp100_k72r | river | flush | Kh7d2c3sAc | 9.13 | 95.69 | 3.126 | 3.098 | 3.319 | -0.31 | 2.11 | 400/190/40 | 0.1/0.0/0.0 |
| srp100_k72r | river | pair | Kh7d2c3sKc | 9.13 | 95.69 | 3.226 | 3.071 | 3.529 | -1.70 | 3.32 | 330/210/130 | 0.1/0.0/0.0 |
| srp25_k72r | turn | blank | Kh7d2c3s | 7.47 | 21.52 | 2.830 | 2.811 | 2.940 | -0.25 | 1.47 | 360/200/80 | 8.5/1.3/0.1 |
| srp25_k72r | turn | flush | Kh7d2cAc | 7.47 | 21.52 | 2.465 | 2.472 | 2.635 | 0.09 | 2.27 | 240/170/80 | 5.1/1.1/0.1 |
| srp25_k72r | turn | straight | Kh7d2cAs | 7.47 | 21.52 | 2.440 | 2.444 | 2.611 | 0.05 | 2.29 | 270/170/70 | 5.4/1.0/0.1 |
| srp25_k72r | turn | pair | Kh7d2cKs | 7.47 | 21.52 | 2.697 | 2.753 | 2.874 | 0.75 | 2.37 | 510/200/120 | 7.6/0.9/0.1 |
| srp25_k72r | river | blank | Kh7d2c3s8c | 7.47 | 21.52 | 3.452 | 3.401 | 3.476 | -0.67 | 0.33 | 150/130/60 | 0.0/0.0/0.0 |
| srp25_k72r | river | flush | Kh7d2c3sAc | 7.47 | 21.52 | 2.594 | 2.576 | 2.686 | -0.25 | 1.24 | 170/130/90 | 0.0/0.0/0.0 |
| srp25_k72r | river | pair | Kh7d2c3sKc | 7.47 | 21.52 | 2.918 | 2.872 | 2.907 | -0.61 | -0.15 | 170/130/70 | 0.0/0.0/0.0 |
| srp40_k72r | turn | blank | Kh7d2c3s | 8.13 | 36.18 | 3.110 | 3.093 | 3.276 | -0.21 | 2.05 | 430/220/100 | 10.5/1.3/0.1 |
| srp40_k72r | turn | flush | Kh7d2cAc | 8.13 | 36.18 | 2.675 | 2.663 | 2.958 | -0.14 | 3.49 | 380/190/120 | 9.2/1.1/0.2 |
| srp40_k72r | turn | straight | Kh7d2cAs | 8.13 | 36.18 | 2.636 | 2.625 | 2.921 | -0.14 | 3.50 | 370/220/100 | 8.5/1.2/0.1 |
| srp40_k72r | turn | pair | Kh7d2cKs | 8.13 | 36.18 | 2.952 | 3.000 | 3.233 | 0.59 | 3.46 | 510/230/80 | 8.7/1.0/0.1 |
| srp40_k72r | river | blank | Kh7d2c3s8c | 8.13 | 36.18 | 3.819 | 3.707 | 3.895 | -1.38 | 0.93 | 180/140/110 | 0.0/0.0/0.0 |
| srp40_k72r | river | flush | Kh7d2c3sAc | 8.13 | 36.18 | 2.813 | 2.803 | 2.921 | -0.13 | 1.33 | 190/120/80 | 0.1/0.0/0.0 |
| srp40_k72r | river | pair | Kh7d2c3sKc | 8.13 | 36.18 | 3.230 | 3.161 | 3.275 | -0.85 | 0.55 | 200/160/80 | 0.1/0.0/0.0 |
| tbp100_a94r | turn | blank | Ac9d4h6s | 37.35 | 81.58 | 22.737 | 22.471 | 21.910 | -0.71 | -2.22 | 200/120/70 | 1.0/0.2/0.0 |
| tbp100_a94r | turn | flush | Ac9d4hKc | 37.35 | 81.58 | 22.616 | 22.592 | 22.001 | -0.07 | -1.65 | 230/130/70 | 1.1/0.2/0.0 |
| tbp100_a94r | turn | straight | Ac9d4h5s | 37.35 | 81.58 | 23.476 | 23.216 | 22.247 | -0.70 | -3.29 | 180/120/70 | 0.9/0.2/0.0 |
| tbp100_a94r | turn | pair | Ac9d4hAs | 37.35 | 81.58 | 20.936 | 20.687 | 19.633 | -0.67 | -3.49 | 220/150/80 | 0.9/0.2/0.0 |
| tbp100_a94r | river | blank | Ac9d4h6sJc | 37.35 | 81.58 | 20.731 | 20.478 | 19.991 | -0.68 | -1.98 | 140/110/60 | 0.0/0.0/0.0 |
| tbp100_a94r | river | flush | Ac9d4h6sKc | 37.35 | 81.58 | 22.000 | 21.814 | 21.885 | -0.50 | -0.31 | 130/110/50 | 0.0/0.0/0.0 |
| tbp100_a94r | river | pair | Ac9d4h6sAd | 37.35 | 81.58 | 20.731 | 20.556 | 20.144 | -0.47 | -1.57 | 160/100/60 | 0.0/0.0/0.0 |
| tbp100_k72r | turn | blank | Kh7d2c3s | 37.35 | 81.58 | 23.024 | 22.982 | 21.713 | -0.11 | -3.51 | 260/150/90 | 1.2/0.2/0.0 |
| tbp100_k72r | turn | flush | Kh7d2cAc | 37.35 | 81.58 | 23.518 | 23.500 | 22.822 | -0.05 | -1.87 | 200/130/70 | 0.9/0.2/0.0 |
| tbp100_k72r | turn | straight | Kh7d2cAs | 37.35 | 81.58 | 23.204 | 23.182 | 22.209 | -0.06 | -2.67 | 230/120/80 | 1.0/0.1/0.0 |
| tbp100_k72r | turn | pair | Kh7d2cKs | 37.35 | 81.58 | 18.635 | 18.706 | 17.863 | 0.19 | -2.07 | 290/130/100 | 1.0/0.1/0.0 |
| tbp100_k72r | river | blank | Kh7d2c3s8c | 37.35 | 81.58 | 19.342 | 19.284 | 19.270 | -0.15 | -0.19 | 160/110/60 | 0.0/0.0/0.0 |
| tbp100_k72r | river | flush | Kh7d2c3sAc | 37.35 | 81.58 | 22.475 | 22.346 | 22.474 | -0.35 | -0.00 | 140/80/50 | 0.0/0.0/0.0 |
| tbp100_k72r | river | pair | Kh7d2c3sKc | 37.35 | 81.58 | 18.294 | 18.236 | 18.071 | -0.16 | -0.60 | 150/120/50 | 0.0/0.0/0.0 |
| tbp100_t84r_co | turn | blank | Ts8c4d2h | 29.05 | 86.22 | 9.113 | 9.161 | 10.374 | 0.17 | 4.34 | 470/160/80 | 2.7/0.3/0.0 |
| tbp100_t84r_co | turn | flush | Ts8c4dAc | 29.05 | 86.22 | 10.579 | 10.543 | 11.352 | -0.12 | 2.66 | 250/180/90 | 1.3/0.3/0.0 |
| tbp100_t84r_co | turn | straight | Ts8c4dQh | 29.05 | 86.22 | 14.267 | 13.831 | 14.743 | -1.50 | 1.64 | 240/210/100 | 1.3/0.4/0.0 |
| tbp100_t84r_co | turn | pair | Ts8c4dTh | 29.05 | 86.22 | 10.137 | 10.313 | 11.539 | 0.60 | 4.83 | 360/190/130 | 1.5/0.2/0.0 |
| tbp100_t84r_co | river | blank | Ts8c4d2hKc | 29.05 | 86.22 | 8.999 | 9.079 | 9.381 | 0.27 | 1.32 | 120/110/30 | 0.0/0.0/0.0 |
| tbp100_t84r_co | river | flush | Ts8c4d2hAc | 29.05 | 86.22 | 10.739 | 10.637 | 11.106 | -0.35 | 1.26 | 120/130/70 | 0.0/0.0/0.0 |
| tbp100_t84r_co | river | pair | Ts8c4d2hTc | 29.05 | 86.22 | 10.806 | 10.705 | 11.392 | -0.35 | 2.02 | 160/120/100 | 0.0/0.0/0.0 |
| tbp60_k72r | turn | blank | Kh7d2c3s | 30.71 | 44.89 | 18.508 | 18.440 | 17.848 | -0.22 | -2.15 | 220/130/90 | 0.8/0.2/0.0 |
| tbp60_k72r | turn | flush | Kh7d2cAc | 30.71 | 44.89 | 18.776 | 18.705 | 18.478 | -0.23 | -0.97 | 170/110/60 | 0.6/0.1/0.0 |
| tbp60_k72r | turn | straight | Kh7d2cAs | 30.71 | 44.89 | 18.459 | 18.474 | 17.985 | 0.05 | -1.54 | 150/110/70 | 0.6/0.2/0.0 |
| tbp60_k72r | turn | pair | Kh7d2cKs | 30.71 | 44.89 | 15.430 | 15.577 | 14.958 | 0.48 | -1.54 | 170/140/80 | 0.5/0.2/0.0 |
| tbp60_k72r | river | blank | Kh7d2c3s8c | 30.71 | 44.89 | 15.956 | 15.955 | 15.805 | -0.00 | -0.49 | 150/100/50 | 0.0/0.0/0.0 |
| tbp60_k72r | river | flush | Kh7d2c3sAc | 30.71 | 44.89 | 18.227 | 18.132 | 18.196 | -0.31 | -0.10 | 130/90/50 | 0.0/0.0/0.0 |
| tbp60_k72r | river | pair | Kh7d2c3sKc | 30.71 | 44.89 | 15.214 | 15.201 | 15.128 | -0.04 | -0.28 | 140/120/60 | 0.0/0.0/0.0 |
| tbp60_qjtt | turn | blank | QhJh9c2c | 30.71 | 44.89 | 13.539 | 13.558 | 13.721 | 0.06 | 0.59 | 130/100/60 | 0.4/0.1/0.0 |
| tbp60_qjtt | turn | flush | QhJh9cAh | 30.71 | 44.89 | 14.851 | 15.015 | 15.193 | 0.53 | 1.11 | 150/110/70 | 0.4/0.1/0.0 |
| tbp60_qjtt | turn | straight | QhJh9cKc | 30.71 | 44.89 | 13.058 | 13.036 | 13.269 | -0.07 | 0.69 | 150/110/90 | 0.4/0.1/0.0 |
| tbp60_qjtt | turn | pair | QhJh9cQc | 30.71 | 44.89 | 10.877 | 11.079 | 11.266 | 0.66 | 1.27 | 180/110/70 | 0.5/0.1/0.0 |
| tbp60_qjtt | river | blank | QhJh9c2c3d | 30.71 | 44.89 | 12.374 | 12.350 | 12.308 | -0.08 | -0.22 | 170/120/60 | 0.0/0.0/0.0 |
| tbp60_qjtt | river | flush | QhJh9c2cAc | 30.71 | 44.89 | 15.651 | 15.659 | 15.700 | 0.03 | 0.16 | 120/100/60 | 0.0/0.0/0.0 |
| tbp60_qjtt | river | straight | QhJh9c2cKd | 30.71 | 44.89 | 11.795 | 11.749 | 11.583 | -0.15 | -0.69 | 180/90/80 | 0.0/0.0/0.0 |
| tbp60_qjtt | river | pair | QhJh9c2cQd | 30.71 | 44.89 | 10.245 | 10.146 | 10.102 | -0.32 | -0.46 | 160/90/30 | 0.0/0.0/0.0 |

- turn-rooted, one-size vs RICH: max |diff| 1.50 % pot, median 0.18, n=32
- turn-rooted, all-in-only vs RICH: max |diff| 8.29 % pot, median 2.28, n=32
- river-rooted, one-size vs RICH: max |diff| 1.70 % pot, median 0.32, n=25
- river-rooted, all-in-only vs RICH: max |diff| 3.32 % pot, median 0.60, n=25

## What was run, and what was not

Run (all numbers above): **flop-root solves on 7 spots, 3-bet pots and single-raised pots: tbp60_k72r (3-bet pot 60bb, K72r),
tbp60_qjtt (QJ9tt), tbp100_a94r, tbp100_k72r, tbp100_t84r_co (3-bet pot 100bb), srp25_k72r (SRP 25bb), srp40_k72r (SRP
40bb)**; RICH solved on only **two** of them (tbp60_k72r and tbp100_a94r). **Turn- and river-rooted subgames on 8 spots**
(the 7 above plus srp100_k72r).

Not run (skipped for time and memory; 19 of the 26 spots in `tree_menu list` were not solved at the flop root, and 24-30 were asked for):
- **RICH on every single-raised pot.** *Correction (same day): the first version said no single-raised pot fits; that was
  checked on K72 rainbow only and is wrong. Monotone flops need 6.7-6.9 GB (25bb), 9.6-10.1 GB (40bb), 11.8-12.6 GB (100bb) in
  f32; two-tone and paired flops 14-14.5 GB (25bb) in f32 and 7.3-13.8 GB at 16-bit.* `tree_menu estimate`, K72 rainbow: RICH needs 23.6 GB (SRP 25bb K72r), 34.5 GB (SRP 40bb K72r)
  and 42.9 GB (SRP 100bb K72r) in f32 on suit-isomorphic trees (12.3 / 17.9 / 22.4 GB at 16-bit), more than this
  machine's 15 GB; a 5-size flop plus 3-size turn and river menu for both players is far larger than `tree_study`'s
  (aggressor-only flop menu, b75 later). So in the first run **no SRP depth had a RICH reference**: its SRP rows are A vs B vs C only.
  X1 (rich flop, turn and river b75) is 7.0 GB (SRP 25bb) to 9.2 GB (SRP 100bb) by the estimate: not run.
- SRP 100bb flop solves at all (A and B alone would take about an hour on this machine); SRP 100bb is covered only by the subgames.
- The other boards of the list (A83r, QJ9tt on SRP, T98tt, 765r, 654tt, KK4r, 993r, Q85 monotone, CO vs BTN SRP, 60bb A94r, ...): in
  `tree_menu list`, not solved. Textures covered at the flop root: K72r (4 depths), A94r, T84r, QJ9tt (one each).
- 3-bet pot 100bb BB vs BTN QJ9tt, 3-bet pot 60bb 654tt/A94r/Q85 monotone, SRP 25/40bb on other boards.
- **Item 3, tree_study's per-player nodelock-and-best-response EV loss for A, B, C vs RICH: not run.** The code is in
  `tree_menu.rs` (`--loss`, `nodelock_loss`, copied from `tree_study.rs`), compiles, and was **never executed**, so it is untested.
- A0 only on tbp60_k72r.
- tbp100_a94r RICH at 0.1 %, not 0.05 %; SRP 40bb at 0.1 %.
- Drivers: `run_all.sh` ran steps 1-3 (decomposition, then subgames of tbp60_k72r, then small trees on tbp100_a94r and
  srp25_k72r) and was stopped during srp25_k72r; the subgame step in it ran with a first version of the runout code
  (no "blank" turn card, river roots after a b75 turn call that left every menu equal) and its output was deleted and
  rerun by `run_all2.sh` (subgames of 8 spots, then RICH on tbp100_a94r, then srp40_k72r); `run_all2.sh` was stopped
  while srp40_k72r B was solving, and `run_all3.sh` ran the three cheap 3-bet pot spots instead of srp100_k72r.

## Subgame definitions (turn- and river-rooted)

Ranges are the same preflop ranges as the flop solves, **not narrowed by flop play**; so these ranges are wider than
real turn and river ranges and the subgames show how much each menu matters for those ranges, not for ranges that reach
the turn in play.
- Turn root: the flop was bet b33 and called (pot = pot x 1.66, stacks minus 0.33 x pot). Menus: RICH = b33 b75 b125 +
  all-in on turn and river; one-size = b75 + all-in on both; all-in only. cap 2, raises all-in only.
- River root: the same pot with the turn checked through (a river root after a turn bet would have been all-in for
  every menu at 3-bet pot stacks). Menus RICH / b75 + all-in / all-in only on the river.
- Turn cards: the least connected non-pairing card ("blank", lowest rank), the card that raises the biggest suit count
  most ("flush": makes two to a suit on a rainbow flop, three on a two-tone flop; on these rainbow flops it is a flush
  *draw* card, not a completed flush), the card raising the straight possibility most ("straight"), a card pairing the top rank
  ("pair"). River cards: the same classes on the board of the "blank" turn card (a "straight" river card existed on only one spot).
  Boards are listed in the table. OOP EV is shown; IP is the pot minus it.

## Findings of the first round (two RICH flops; see "Wider flop set" above for the current picture)

**Flop root, vs RICH (two 3-bet-pot spots).** No small tree is within 0.5 % of the pot of RICH there, and A, B, C are all
within 0.1 % of each other:
- tbp60_k72r (pot 18.5bb): OOP EV A 11.437, B 11.454, C 11.451 bb vs RICH 11.571 bb: 0.73 / 0.63 / 0.65 % of the pot below.
- tbp100_a94r (pot 22.5bb): A 13.549, B 13.556, C 13.541 bb vs RICH 13.683 bb (RICH solved to 0.097 %): 0.60 / 0.57 / 0.63 %.
- In both, RICH gives OOP (the 3-bettor, BB) more than every small tree; IP gives up the same amount. The RICH noise band is 0.05-0.1 % of the pot,
  about a seventh of the gap.
- So adding the flop b75 (B) or a river b75 (C) to A moves the flop-root EV by 0.04-0.09 % of the pot at 3-bet pot depths,
  nowhere near closing a 0.6-0.7 % gap.

**Where the RICH gap comes from (tbp60_k72r only, 0.1 % accuracy; OOP EV in % of the pot above A)**: rich flop alone (X1)
+0.13; rich river alone (X3) +0.19; rich turn and river with flop b33 (X2) +0.27; all three (RICH) +0.73. The pieces
do not add (0.13 + 0.27 = 0.40): most of the gap needs the rich flop, turn and river together. No single street's menu
explains it. One spot, so this is a pointer, not a decomposition of the whole population.

**Depth (flop root, A vs B vs C only; no RICH):** 3-bet pots 100bb: B - A is +0.03 (A94r), +0.27 (K72r), +0.05 (T84r CO vs BTN) %
of the pot, C - A -0.04 / +0.20 / +0.05 (n=3; |B - A| max 0.27, median 0.05); 60bb: B - A +0.09 (K72r) and +0.03 (QJ9tt). The
single-raised pots are bigger: **SRP 25bb K72r B - A = +0.29 and C - A = +0.29 % of the pot; SRP 40bb K72r B - A = +0.64
% of the pot (0.1 % accuracy)**. So the draft recipe A moves further from the next-richer tree B in single-raised pots (SPR 5-8)
than in 3-bet pots, and in SRP the river b75 (C) already carries all of B's gap at 25bb. Whether RICH is further still
there was not measured in the first run.

**Which menu stays within 0.3 % / 0.5 % of the pot of RICH at every depth:** none could be shown. RICH exists at two 3-bet
pot depths, where A, B and C are all outside 0.5 % (0.57-0.80 %). No RICH at SRP depths. Between the small trees, B and C are
within 0.3 % of A on all 3-bet pot spots and SRP 25bb, but B is 0.64 % above A at SRP 40bb.

**Turn- and river-rooted subgames vs RICH (OOP EV, % of the pot; 8 spots, 4 turn runouts and 3-4 river runouts each, ranges
not narrowed):**
- One size (b75 + all-in) vs RICH: turn roots max |diff| 1.50 %, median 0.18 % (n=32); river roots max 1.70 %, median 0.32 %
  (n=25). Signed means over the spots: turn blank -0.15, flush -0.02, straight -0.30, pair +0.46; river blank -0.50, flush -0.27, pair -0.56.
  Largest: river pair-board on SRP 100bb -1.70, tbp100_t84r_co turn straight card -1.50, river blank SRP 40bb -1.38, SRP 100bb river blank -1.27, SRP 100bb pair turn +1.10 (see table).
- All-in only vs RICH: turn roots max 8.29 % (SRP 100bb, turn blank 5.99, pair 8.29), median 2.28 %; river roots max 3.32 %,
  median 0.60 %. Signed means: turn +0.6 to +1.6, river +0.3 to +0.7 (OOP gets more when nobody can bet small),
  except the 3-bet-pot spots at some turn runouts where all-in-only is below RICH (e.g. tbp100_a94r turn pair -3.49).
- On pairing turns one size is above RICH on 7 of 8 spots (+0.19 to +1.10; tbp100_a94r -0.67); on pairing rivers it is below RICH on all 8 spots (-0.04 to -1.70); on blank rivers on 6 of 8 (the other two 0.00 and +0.27), -0.08 to -1.38 on those six.
- Of 171 subgame solves one missed 0.1 % within 800 iterations (SRP 100bb turn blank, RICH: 0.109 %, `*` in the table).

**Cost per solve (wall-clock, 4 cores; memory = tree GB):**
| tree | tbp60_k72r (0.05 %) | tbp100_a94r | srp25_k72r (0.05 %) | srp40_k72r (0.1 %) |
|---|---|---|---|---|
| RICH | 2775 s, 1100 it, 2.90 GB | 1969 s, 620 it (0.1 %), 4.13 GB | does not fit (23.6 GB est.) | does not fit (34.5 GB est.) |
| B | 238 s, 0.51 GB | 204 s, 0.48 GB | 1133 s, 2.97 GB | 1575 s, 3.88 GB |
| C | 132 s, 0.32 GB | 119 s, 0.30 GB | 788 s, 2.20 GB | not run |
| A | 70 s, 0.19 GB | 68 s, 0.18 GB | 347 s, 1.06 GB | 256 s, 1.06 GB |
B costs 3.4x A's time and 2.7x its memory on tbp60_k72r, and 3.3x / 2.8x on srp25_k72r and 6.2x / 3.7x on srp40_k72r. RICH is 40x A's time and 15x its memory on tbp60_k72r.

**Surprising**
- RICH is not "A plus a bit": at two 3-bet pot spots the gap to every small tree is 0.6-0.7 % of the pot, and neither the flop b75 nor a river b75 shrinks it.
- Subgames: on a pair-making turn the one-size menu is above RICH on 7 of 8 spots, on pairing rivers it is below RICH on all 8.
- B is far more expensive than its size suggests on SRP (6x A's time at 40bb).

## Open questions

1. Is the gap to RICH really 0.6-0.7 % at 3-bet pot depths, and is it bigger at SRP depths? Needs a RICH reference
   that fits (a pod with 64 GB+: `tree_menu flop SPOT OUT --trees RICH,A,B,C`; or a RICH with fewer sizes).
2. Which part of RICH carries the gap? One spot, three intermediate trees: rich turn alone, rich flop plus rich turn, flop b33 only vs
   A's river all-in-only (A vs C), none run cleanly; needs several spots.
3. Does the EV difference matter for what the leaf-net learns, or only the strategy? (EV loss by nodelock and best response, item 3, not run.)
4. Subgames on ranges reached through the flop strategy (these use unnarrowed preflop ranges).
5. 25bb ranges here are the 40bb ranges; 60bb 3-bet pots use the 100bb ranges with a 9bb 3-bet.
6. RICH at 0.05 % on tbp100_a94r (0.1 % here); a repeat of tbp60_k72r with another seed/iteration count to bound the 0.05 % noise.
7. All solves use 4 threads in `fast-test` (debug assertions on); times are not comparable with other results/ folders.
