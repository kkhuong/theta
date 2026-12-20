# referee2: do the BB's bottom offsuit calls vs a CO open still lose under richer postflop trees? (2026-12-14)

Stream W12. Follow-up to `results/referee_bb_vs_co_20bb/` (the first referee, docs/DESIGN.md "Result: referee test").

**Short answer: yes, they still lose.** Richer trees help the BB a little (+0.4 % of the pot on average, about
+0.02bb per BB hand, and +0.03 to +0.1bb for the weakest calls), which is far too little to rescue the bottom offsuit
calls: carried onto the full 44-flop sample, Octopi's BB still calls 18 losing classes (12.8 % of hands, -28 mbb per BB
hand dealt; first referee 19 classes, 14.8 %, -33 mbb) and GTOW's 23 (16.5 %, -39 mbb; was 24, 19.3 %, -46 mbb). The
same 10-12 hands lose in every tree: 43o, 42o, J3o, J2o, Q3o, Q2o, 64o, 74o, 63o, J4o, K3o, Q4o. The two engines agree
to 0.01bb per class. The tree is not where the theta vs Octopi / GTOW gap comes from.

## Spot and ante structure

8-max, 20bb, ChipEV. **Ante 0.125bb from every player (1bb total), on top of the stack** (Octopi's structure). CO opens
to 2bb, everyone folds to the BB, BB calls. Pot 5.5bb (antes 1 + SB 0.5 + CO 2 + BB 2), 18bb behind (as the first
referee; SPR 3.27). Heads-up postflop, BB out of position. Call EV of a BB hand = its postflop share of the 5.5bb pot
(net of its postflop bets) − 1bb (the call), against folding = 0. Folded players' card removal is ignored.

Ranges: each solver's own CO open and BB call (`ranges2.json`, made by `scripts/ranges2.js` from the first
referee's `ranges.json`: Octopi's library and GTOW on Octopi's exact preflop tree). The BB range is weighted by the
call frequency; hands the solver does not call are in at weight 0.002 (reported, not strategic) only if mostly folded
and near the margin (Octopi: T5o 95o T4o 94o 84o T3o 93o 83o 73o T2o 92o 82o 72o 62o 42o 32o; GTOW 83o 92o 82o 72o);
raised hands are left out (saves 12 % memory). Octopi: CO opens 31.9 %, BB calls 68.6 %; GTOW: CO 31.2 %, BB 74.9 %.

## Flops

12 of the first referee's 44 representative flop classes (`../referee_bb_vs_co_20bb/flops44.json`, weights = how many
of the 1,755 strategically different flops each stands for), spanning textures; aggregates use those weights
renormalised over the 12 (`flops` index in parentheses):

| flop | texture | weight | | flop | texture | weight |
|---|---|---|---|---|---|---|
| AcTc6d (0) | A high, two-tone | 1944 | | 9c5d5h (11) | low paired | 672 |
| Kc9d5c (1) | K high, two-tone | 1764 | | 8c5d4h (13) | low connected rainbow | 672 |
| AcTd6h (3) | A high rainbow | 1296 | | AcKdKh (17) | A high paired | 288 |
| 8c5c4d (6) | low connected two-tone | 1008 | | AcTc6c (22) | A high monotone | 264 |
| Qc8d6h (8) | Q high rainbow | 936 | | Tc8c7d (31) | T high connected two-tone | 216 |
| Tc7c2d (9) | T high dry two-tone | 792 | | Qc8c6c (34) | Q high monotone | 180 |

The 12-flop subset is not the 44-flop average for single classes (e.g. J3o -0.91 on the 12 flops vs -0.48 on 44), so
each tree is compared with the first referee's own runs on the same 12 flops (`old12`: tree a, 0.5 % pot) and the
change is carried onto the 44-flop values (`est44 = 44-flop referee + (tree - old12)`).

## Trees (postflop-solver, `crates/theta-check/src/bin/referee2.rs`)

Sizes are % of the pot; "2.5x" = raise to 2.5 times the bet faced; donk = the BB leading turn/river after the CO bet.

- **a, referee**: every street, both players: bet 33 / 75 / all-in, raises all-in only; donks with the same sizes. No
  merging. (Not re-solved here except two flops: the first referee's runs are this tree at 0.5 % of the pot; a 0.3 %
  re-solve of 8c5d4h moved BB pot share by 0.01 % and every class by ≤ 0.01bb.)
- **b, rich**: flop 25 / 50 / 100 / all-in, raises 2.5x / all-in (both players, so BB leads and check-raises); turn and
  river 50 / 100 / all-in, raises 2.5x / all-in; donks turn and river with the same sizes. Merging 0.1, force all-in
  when the SPR after a call is ≤ 0.15.
- **c, GTO Wizard-like SRP**: flop CO 33 / 75, BB no lead, BB check-raise 3x / all-in, re-raise 3x / all-in; turn
  50 / 100 / 150, raises 3x / all-in; river 50 / 100 / 150 / all-in, raises all-in; BB donks turn 50, river 50 / 100.
  Merging 0.1, force all-in at SPR ≤ 0.15, add all-in when the stack is ≤ 1.5x the pot.

Solved with postflop-solver (DCFR, 16-bit compressed storage) to **≤ 0.3 % of the pot** (worst flop 0.30 %), 80-230
iterations. Memory per flop (compressed): tree a 1.2-4.6 GB, b 1.0-3.8 GB, c 0.5-1.9 GB (rainbow flops largest;
`memory_dry.txt`). Run under a 5 GB budget shared with another agent: flops over 2.3 GB alone on all cores, smaller ones
two at a time (`scripts/run_all.sh`), pausing while swap use was over 3.5 GB.

## Results

### Tree c (GTO Wizard-like) vs the referee tree, all 12 flops (`report2.txt`)

| ranges | tree | BB realization R | CO R | BB pot share | losing called classes on the 12 flops (% hands) | cost, mbb per BB hand |
|---|---|---|---|---|---|---|
| Octopi | a (old12, 0.5 %) | 0.701 | 1.174 | 25.75 % | 28 (19.3 %) | 69.4 |
| Octopi | c | **0.712** | 1.167 | 26.16 % | 25 (17.2 %) | 60.1 |
| GTOW | a (old12, 0.49 %) | 0.718 | 1.164 | 26.25 % | 33 (22.8 %) | 87.5 |
| GTOW | c | **0.730** | 1.157 | 26.69 % | 31 (21.6 %) | 77.2 |

Carried onto the 44 flops (est44, tree c):

| ranges | losing called classes | % of hands | cost, mbb per BB hand dealt | first referee (tree a, 44 flops) |
|---|---|---|---|---|
| Octopi | 18 | 12.8 % | 28.2 | 19, 14.8 %, 33.4 |
| GTOW | 23 | 16.5 % | 39.3 | 24, 19.3 %, 45.8 |

Call EV (bb) of the bottom classes, 44-flop referee (tree a) → est44 under tree c:

| class | Octopi calls | Octopi ranges: a → c | GTOW calls | GTOW ranges: a → c |
|---|---|---|---|---|
| 43o | 100 % | -0.62 → **-0.56** | 100 % | -0.64 → **-0.58** |
| 42o | 0 % | -0.59 → -0.55 | 100 % | -0.62 → **-0.58** |
| J3o | 100 % | -0.48 → **-0.39** | 100 % | -0.49 → **-0.40** |
| J2o | 66 % | -0.41 → **-0.32** | 99 % | -0.43 → **-0.34** |
| Q3o | 99 % | -0.38 → **-0.32** | 100 % | -0.38 → **-0.32** |
| 64o | 100 % | -0.32 → **-0.31** | 100 % | -0.33 → **-0.31** |
| 74o | 100 % | -0.32 → **-0.30** | 100 % | -0.35 → **-0.32** |
| Q2o | 100 % | -0.30 → **-0.24** | 100 % | -0.31 → **-0.26** |
| 63o | 96 % | -0.26 → **-0.21** | 100 % | -0.27 → **-0.21** |
| J4o | 92 % | -0.23 → **-0.18** | 100 % | -0.24 → **-0.19** |
| K3o | 93 % | -0.19 → **-0.14** | 100 % | -0.21 → **-0.16** |
| Q4o | 95 % | -0.12 → **-0.10** | 100 % | -0.13 → **-0.10** |
| K2o | 100 % | -0.11 → **-0.06** | 100 % | -0.13 → **-0.10** |
| 53o | 100 % | -0.06 → **-0.07** | 100 % | -0.08 → **-0.10** |
| 52o | 39 % | -0.03 → -0.06 | 100 % | -0.07 → **-0.10** |
| 32o | 0 % | -0.03 → +0.03 | 99 % | -0.10 → -0.03 |
| 84o | 0 % | -0.10 → -0.14 | 69 % | -0.14 → **-0.16** |
| 73s / 43s / 42s / 83s | 100 % | about -0.05 → -0.10 to +0.03 | 100 % | about -0.07 → -0.09 to +0.01 |
| T5o / 95o (folded) | 0 % | +0.50 / +1.34 → +0.45 / +1.30 | 7 % / 95 % | +0.49 / +1.25 → +0.43 / +1.20 |

(95o and T5o are 44-flop sampling noise in the first referee; on the 12 flops they are +0.9 / +0.6.)

### Tree b (rich, with BB leads and small bets), partial: the 3 rainbow flops (`report2_rainbow3.txt`)

Tree b's 3 largest flops (AcTd6h, Qc8d6h, 8c5d4h) were solved for both range sets; the rest of tree b was paused
when other agents' builds pushed swap over the 3.5 GB stop line (see Status). On those 3 flops, Octopi's ranges:

| tree | BB R | BB pot share | cost on these flops, mbb per BB hand |
|---|---|---|---|
| a (old12) | 0.681 | 25.12 % | 155.0 |
| b | 0.690 | 25.46 % | 142.7 |
| c | 0.687 | 25.33 % | 130.6 |

Tree b gives the BB the most (+0.34 % of the pot over tree a) and it uses it: on 8c5d4h the BB leads the flop 30 %
(25 % pot 11 %, 50 % pot 16 %, pot 3 %); on Qc8d6h and AcTd6h it checks 99.5-100 %. Per class it moves the bottom hands
by +0.02 to +0.05bb (43o -0.59 → -0.56, J3o -0.92 → -0.87, 74o unchanged), the same order as tree c. On 8c5d4h with
GTOW's ranges tree c *lowers* the BB's share (41.45 → 40.87 %: no flop lead on a low connected board), tree b 41.32 %.

### Engines agree (`engines.txt`)

theta's own engine (theta-postflop fast kernel, `Game::with_options` isomorphic + 16-bit) on AcTc6c, Octopi's ranges,
tree a, 0.29 % pot (160 iterations, 1.18 GB of storage, 2.7 GB peak RSS, 601 s on 3 threads under load) vs
postflop-solver (first referee run, 0.41 %): BB pot share **24.99 % vs 24.99 %**, per-class call EV mean |diff|
**0.008bb**, max 0.033bb (43o -1.00/-1.00, 64o -0.51/-0.50, J3o -0.81/-0.80, Q3o -0.63/-0.63, K3o -0.34/-0.33).

## Conclusion

- Under every tree tried, the bottom offsuit BB calls lose: 43o/42o about -0.55, J3o/J2o/Q3o -0.3 to -0.4,
  64o/74o -0.3, Q2o/63o/J4o -0.2, K3o/Q4o/K2o -0.05 to -0.15bb. A richer tree recovers about 0.03-0.1bb for these
  hands (the biggest gains for J-x / Q-x / K-x offsuit, which can check-raise or lead top-pair-less boards), never
  enough to turn them positive; the 0.05bb-margin hands (53o, 52o, 32o, 73s, 43s, 42s, 83s) sit at zero ± noise.
- BB realization rises from 0.70-0.72 to 0.71-0.73 with the GTOW-like tree (realize2 found the same order with theta's
  engine: +0.003 of the pot). So the postflop tree explains only about 1/6 of the losing-call cost
  (Octopi 33 → 28 mbb, GTOW 46 → 39 mbb per BB hand) and none of the call/fold boundary: the ~5-10 points of extra BB
  defence in Octopi / GTOW vs theta's exact-postflop answer are not a tree artefact.
- What remains open (not tested here): card removal from the 5 folded players (it shifts the CO's range toward
  high cards and helps junk slightly), the CO's range adapting to a tighter BB, and what Octopi's / GTOW's preflop
  solvers assume postflop (their BB realizes more than any exact heads-up solve here).

## Play takeaway (20bb, CO opens 2bb, 0.125bb antes, BB)

1. Keep defending wide (about 2/3 of hands), but fold the bottom offsuit junk: 43o, 42o, 32o, J2o, J3o, Q2o, Q3o, 63o,
   64o, 74o.
2. Close calls you can play either way: J4o, Q4o, K2o, K3o, 52o, 53o, 84o (lose 0.05-0.2bb).
3. Keep the low suited hands (73s, 43s, 42s, 83s: about break-even) and connected offsuit 54o, 65o, 75o, 85o, 86o, 76o (+0.25 to +1.4bb).
4. Richer postflop play (check-raises, small leads on low connected boards) adds only ~0.05bb to these hands: no
   postflop skill edge turns 43o or J3o into a call.
5. Against a tighter opener than CO, fold even more of this list.

## Files

- `ranges2.json`, `scripts/ranges2.js`: ranges. `memory_dry.txt`: memory per flop and tree.
- `runs/<octopi|gtow>_<tree>.jsonl`: one line per flop (per-combo EV, equity, weights, BB first decision, iterations,
  exploitability, memory, seconds). `runs/theta_octopi_a.jsonl`: theta's engine. `runs/log.txt`, `runs/schedule.txt`.
- `scripts/run_all.sh` (scheduler), `scripts/report2.js` (tables; `--subset` for partial trees), `scripts/engines.js`.
- `report2.txt`, `report2.json`, `report2_rainbow3.txt`, `engines.txt`.

## Status

See `../status_referee2.txt`. Tree c: complete (12 flops x 2 range sets). Tree b: 3 of 12 flops x 2 (the rainbow
flops); stopped at 15:07 when swap use passed the 3.5 GB stop line (other agents' builds; it stayed at 4.1 GB of 5).
Resume with `TREES="b a" scripts/run_all.sh` (skips solved flops), then `node scripts/report2.js > report2.txt`.
Tree a at 0.3 %: 1 flop (the first referee's 0.5 % runs used instead). theta-engine check: 1 flop.
