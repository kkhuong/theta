# EQR with GTO Wizard's pot, and EQR hidden where it does not exist (2026-12-17, slot c)

Kevin's decision (2026-12-17): theta's EQR where a bet is outstanding uses GTO Wizard's pot, and the app shows no EQR
where GTO Wizard has none. EV and EQ are unchanged. Branch `theta-eqr-gtow-pot` (from main fdd2d81, the merge of
`theta-gtow-reference`). Data: `fixtures/gtow/` (GTOW's library, 40.125bb 8-max MTT ChipEV, regular 0.125bb ante from
the stack: theta `ante 0.125, ante_type regular, on_top false`; the river spots are solved heads-up BTN vs BB from
GTOW's ranges at the river root, no rake).

## The definition

EQR = pot-share EV / (EQ x P), where (`theta_postflop::eqr::eqr_pot`, `postflop_node`'s new `eqr_pot` per player):

    P = the street's starting pot + the player's chips on this street + his chips on this street when he last decided
        (now, for the player to act; 0 if he has not acted on the street)

- No bet outstanding (a street's first decision, after a check): P = the whole pot, as before.
- Facing a bet: P = starting pot + his own chips twice: the bet still to call is left out.
- The bettor (bet first on the street): P = starting pot + his bet: the other player's chips are left out.
- **A re-raiser**: P = starting pot + his chips + his chips from before the re-raise. This is the one case where the
  rule as first written ("+ those chips once more for the player facing the bet") gives another number:
  Ks7d2c river R1.7-R10.6-R36.5, GTOW's BB range EQR uses P = 8.5 + 36.5 + 1.7 = 46.7, the first rule 45.0.
  `check_pot_rule.js` (this folder) replays every turn and river node of the six fixtures: the general form matches
  GTOW's range totals on **148 of 148** player-nodes (within 0.03bb), the first rule on 128 (all 20 misses are
  re-raisers). Every case Kevin's request names gives the same P under both.

Worked examples (Ks7d2c river, starting pot 8.5):

| Line | Player | Chips on the river | P | GTOW EQR | theta EQR | (theta before, whole pot) |
|---|---|---|---|---|---|---|
| BB checks, BTN bets 4.3 | BB (facing) | 0 | 8.5 | 71.3% | 71.2% | 47% over 12.8 |
| | BTN | 4.3 | 12.8 | 128.9% | 128.9% | same |
| BB bets 1.7, BTN raises to 10.6 | BB (facing) | 1.7 | 8.5 + 2 x 1.7 = 11.9 | 72.8% | 72.6% | over 20.8 |
| | BTN | 10.6 | 8.5 + 10.6 = 19.1 | 144.6% | 144.6% | over 20.8 |
| ... BB re-raises to 36.5 | BB (re-raiser) | 36.5 | 8.5 + 36.5 + 1.7 = 46.7 | 149.3% | 149.3% | over 55.6 |
| | BTN (facing) | 10.6 | 8.5 + 2 x 10.6 = 29.7 | 44.8% | 43.8% | over 55.6 |

Hand, class and range EQR all use the player's P; the range's EQR stays its pot-share EV / (its EQ x P) (bluffs that
win the pot raise it); under ICM / bounties EQR comes from the chip EV of the same strategies, with the same P.
Preflop EQR (theta's own; GTOW has none) keeps the whole pot. Tests: `theta-postflop` `eqr::tests::gtow_pot_facing_a_bet`
(the worked examples), theta-api `tests/eq_eqr.rs`: `eqr_follows_its_definition` (P at the root, after a check,
facing a bet and a raise; P = whole pot where nobody faces a bet), `eqr_pot_on_a_later_street` (turn bet and call,
then river: the street's starting pot includes the turn bets), `eqr_pot_after_a_reraise` (the re-raiser's P),
`eqr_of_the_nuts_against_air_is_100_percent`, `eqr_under_icm_comes_from_chip_ev`.

## The fixture comparison (`scripts/compare_gtow.js`)

The tool no longer converts: it compares theta's own EQR with GTOW's. Its **EQR check** exits 1 when (a) theta's P
differs from GTOW's P (rebuilt from GTOW's node: pot, chips and the line), allowing GTOW's rounding of bet amounts
(0.5% of P, at most 0.25bb; two deep all-in lines differ by 0.06-0.12bb because GTOW rounds 31.1 / 36.5), or (b)
GTOW's own EQR is not its EV / (EQ x P) for a range total or a saved combo (up to the rounding of the saved EV and EQ,
4 decimals), or (c) a theta combo has an EQR with EQ 0 or none with EQ > 0. A combo with EQ 0 is `null` in theta and
0 in GTOW: counted as the same (29 such combos in range).

Run (theta = this branch's fast-test build, `THETA_THREADS=4`, `--force` to compare the rivers whose tree differs at a
deep node, as in `results/gtow_reference_2026-12-17/`):

    THETA_THREADS=4 node scripts/compare_gtow.js fixtures/gtow/postflop_lib_*.json fixtures/gtow/pushfold_lib_hu_5.125bb.json \
        --theta <theta> --out <dir> --force

Result (`compare_gtow.txt` / `.json` here): **EQR CHECK: pass**. P equal on every node and player (144 player-nodes at
32 river nodes of 6 boards); GTOW's EQR = its EV / (EQ x P) on 6,111 range totals and combos. Range EQR theta vs GTOW:

- all on-path nodes (132 player-nodes): median gap 0.50 points;
- where both solvers bring the same range to the node (range EQ within 1 point, 114): median 0.35, max 7.5 points;
  of them where a bet is outstanding (P is not the whole pot, 68): median 0.75, max 7.5 points (the EV gap there is
  within GTOW's 0.3%-of-the-pot accuracy; an EQR point is about 0.01 x EQ x P bb);
- the large gaps (up to 88 points) are deep raise lines where the ranges themselves differ (EQ 2-9 points apart),
  i.e. strategy differences before the node in rarely reached lines, not the definition.

The same run with main's build from before the change (`Qs8s3s` only) fails the check: theta reported no P, and its
range EQR where a bet is outstanding was 26 points from GTOW's (median, same-range nodes).

Bet-outstanding nodes with the same range in both solvers (board, node, player, P, whole pot, GTOW EQR %, theta EQR %,
EQ gap in points):

| Board | Node | Player | P | Whole pot | GTOW EQR | theta EQR | EQ gap |
|---|---|---|---|---|---|---|---|
| 6d5c4h | river R2.6 | BTN | 12.80 | 15.4 | 99.6 | 99.4 | 0.1 |
| 6d5c4h | river R34.35 | BTN | 12.80 | 47.1 | 37.0 | 37.4 | 0.0 |
| 6d5c4h | river X-R9.6 | BB | 12.80 | 22.4 | 80.9 | 81.3 | 0.1 |
| 6d5c4h | river X-R9.6-R20.2 | BB | 33.00 | 42.6 | 147.1 | 146.6 | 0.9 |
| 6d5c4h | river X-R9.6-R20.2 | BTN | 32.00 | 42.6 | 66.2 | 64.6 | 0.9 |
| 6d5c4h | river X-R9.6-R34.35 | BB | 47.15 | 56.8 | 150.7 | 150.8 | 0.0 |
| 6d5c4h | river X-R9.6-R34.35 | BTN | 32.00 | 56.8 | 48.9 | 48.8 | 0.0 |
| Ah9d4c | river R6.4 | BTN | 8.50 | 14.9 | 61.9 | 62.6 | 0.0 |
| Ah9d4c | river R36.5 | BTN | 8.50 | 45.0 | 36.8 | 36.1 | 0.0 |
| Ah9d4c | river X-R4.3 | BB | 8.50 | 12.8 | 59.6 | 58.9 | 0.0 |
| Ah9d4c | river X-R36.5 | BB | 8.50 | 45.0 | 53.3 | 52.7 | 0.0 |
| Ah9d4c | river R6.4-R22.4 | BB | 21.30 | 37.3 | 74.6 | 72.7 | 0.2 |
| Ah9d4c | river R6.4-R22.4 | BTN | 30.90 | 37.3 | 147.8 | 148.6 | 0.2 |
| Ah9d4c | river R6.4-R36.5 | BB | 21.30 | 51.4 | 29.5 | 27.6 | 0.8 |
| Ah9d4c | river R6.4-R36.5 | BTN | 45.00 | 51.4 | 154.3 | 153.0 | 0.8 |
| Ah9d4c | river X-R4.3-R36.5 | BB | 45.00 | 49.3 | 152.0 | 152.0 | 0.1 |
| Ah9d4c | river X-R4.3-R36.5 | BTN | 17.10 | 49.3 | 41.3 | 42.8 | 0.1 |
| Ah9d4c | river R6.4-R22.4-R36.5 | BB | 51.40 | 67.4 | 143.7 | 143.6 | 0.8 |
| Ah9d4c | river R6.4-R22.4-R36.5 | BTN | 53.30 | 67.4 | 86.8 | 89.0 | 0.8 |
| Ks7d2c | river R1.7 | BTN | 8.50 | 10.2 | 94.5 | 94.6 | 0.2 |
| Ks7d2c | river R36.5 | BTN | 8.50 | 45.0 | 42.1 | 41.3 | 0.1 |
| Ks7d2c | river X-R4.3 | BB | 8.50 | 12.8 | 71.3 | 71.2 | 0.0 |
| Ks7d2c | river X-R36.5 | BB | 8.50 | 45.0 | 68.9 | 63.7 | 0.6 |
| Ks7d2c | river R1.7-R10.6 | BB | 11.90 | 20.8 | 72.8 | 72.6 | 0.1 |
| Ks7d2c | river R1.7-R10.6 | BTN | 19.10 | 20.8 | 144.6 | 144.6 | 0.1 |
| Ks7d2c | river R1.7-R36.5 | BB | 11.90 | 46.7 | 57.2 | 53.3 | 0.0 |
| Ks7d2c | river R1.7-R36.5 | BTN | 45.00 | 46.7 | 165.5 | 166.1 | 0.0 |
| Ks7d2c | river X-R4.3-R9.9 | BB | 18.40 | 22.7 | 141.3 | 140.5 | 0.1 |
| Ks7d2c | river X-R4.3-R9.9 | BTN | 17.10 | 22.7 | 68.3 | 70.8 | 0.1 |
| Ks7d2c | river X-R4.3-R36.5 | BB | 45.00 | 49.3 | 151.6 | 151.7 | 0.2 |
| Ks7d2c | river X-R4.3-R36.5 | BTN | 17.10 | 49.3 | 42.9 | 40.0 | 0.2 |
| Ks7d2c | river R1.7-R10.6-R36.5 | BB | 46.70 | 55.6 | 149.3 | 149.3 | 0.2 |
| Ks7d2c | river R1.7-R10.6-R36.5 | BTN | 29.70 | 55.6 | 44.8 | 43.8 | 0.2 |
| Ks7d2c | river X-R4.3-R9.9-R31.1 | BB | 28.30 | 49.5 | 83.2 | 76.9 | 0.0 |
| Ks7d2c | river X-R4.3-R9.9-R31.1 | BTN | 43.87 | 49.5 | 141.5 | 143.5 | 0.0 |
| Ks7d2c | river X-R4.3-R9.9-R36.5 | BB | 28.30 | 54.9 | 83.5 | 76.0 | 0.6 |
| Ks7d2c | river X-R4.3-R9.9-R36.5 | BTN | 49.30 | 54.9 | 144.6 | 145.9 | 0.6 |
| Qs8s3s | river R6.4 | BTN | 8.50 | 14.9 | 75.2 | 74.4 | 0.2 |
| Qs8s3s | river R36.5 | BTN | 8.50 | 45.0 | 21.0 | 22.8 | 0.0 |
| Qs8s3s | river X-R8.5 | BB | 8.50 | 17.0 | 72.9 | 73.3 | 0.0 |
| Qs8s3s | river R6.4-R22.4 | BB | 21.30 | 37.3 | 64.6 | 67.3 | 0.6 |
| Qs8s3s | river R6.4-R22.4 | BTN | 30.90 | 37.3 | 149.5 | 148.0 | 0.6 |
| Qs8s3s | river R6.4-R36.5 | BB | 21.30 | 51.4 | 41.7 | 42.3 | 0.3 |
| Qs8s3s | river R6.4-R36.5 | BTN | 45.00 | 51.4 | 150.2 | 150.5 | 0.3 |
| Qs8s3s | river X-R8.5-R36.5 | BB | 45.00 | 53.5 | 150.7 | 150.9 | 0.1 |
| Qs8s3s | river X-R8.5-R36.5 | BTN | 25.50 | 53.5 | 59.9 | 58.6 | 0.1 |
| Qs8s3s | river R6.4-R22.4-R36.5 | BB | 51.40 | 67.4 | 146.5 | 147.3 | 0.8 |
| Qs8s3s | river R6.4-R22.4-R36.5 | BTN | 53.30 | 67.4 | 89.3 | 85.9 | 0.8 |
| QsQd5c | river R1.7 | BTN | 8.50 | 10.2 | 90.6 | 91.0 | 0.2 |
| QsQd5c | river R36.5 | BTN | 8.50 | 45.0 | 45.8 | 46.0 | 0.3 |
| QsQd5c | river X-R8.5 | BB | 8.50 | 17.0 | 59.1 | 59.5 | 0.2 |
| QsQd5c | river X-R36.5 | BB | 8.50 | 45.0 | 8.8 | 9.9 | 0.6 |
| QsQd5c | river R1.7-R7.7 | BB | 11.90 | 17.9 | 72.2 | 71.0 | 0.3 |
| QsQd5c | river R1.7-R7.7 | BTN | 16.20 | 17.9 | 136.8 | 137.6 | 0.3 |
| QsQd5c | river R1.7-R36.5 | BB | 11.90 | 46.7 | 78.2 | 77.5 | 0.2 |
| QsQd5c | river R1.7-R36.5 | BTN | 45.00 | 46.7 | 158.9 | 159.6 | 0.2 |
| QsQd5c | river X-R8.5-R36.5 | BB | 45.00 | 53.5 | 150.4 | 150.6 | 0.2 |
| QsQd5c | river X-R8.5-R36.5 | BTN | 25.50 | 53.5 | 65.5 | 63.0 | 0.2 |
| QsQd5c | river R1.7-R7.7-R36.5 | BB | 46.70 | 52.7 | 150.8 | 150.7 | 0.2 |
| QsQd5c | river R1.7-R7.7-R36.5 | BTN | 23.90 | 52.7 | 52.3 | 54.4 | 0.2 |
| Th9h6c | river R2.6 | BTN | 12.80 | 15.4 | 91.8 | 92.8 | 0.2 |
| Th9h6c | river R34.35 | BTN | 12.80 | 47.1 | 34.9 | 33.9 | 0.3 |
| Th9h6c | river X-R9.6 | BB | 12.80 | 22.4 | 81.0 | 81.3 | 0.2 |
| Th9h6c | river X-R34.35 | BB | 12.80 | 47.1 | 57.5 | 58.4 | 0.0 |
| Th9h6c | river R2.6-R34.35 | BB | 18.00 | 49.8 | 66.9 | 66.7 | 0.5 |
| Th9h6c | river R2.6-R34.35 | BTN | 47.15 | 49.8 | 161.4 | 160.3 | 0.5 |
| Th9h6c | river X-R9.6-R34.35 | BB | 47.15 | 56.8 | 151.0 | 150.7 | 0.4 |
| Th9h6c | river X-R9.6-R34.35 | BTN | 32.00 | 56.8 | 37.4 | 35.7 | 0.4 |

## The flop (Kevin, 2026-12-17: compare the flop too)

`compare_gtow.js --flop` solves each fixture's flop root (pot 6.1bb, 37.7bb behind, 40.125bb 8-max library, regular
0.125bb ante from the stack, BTN opens 2.3 and BB calls) from GTOW's two ranges at the flop root and compares the flop
root (BB to act), IP after the check and **BB facing the c-bet** (the BTN's most used size: b20 = 1.2bb on Ks7d2c,
Ah9d4c, Qs8s3s and QsQd5c; b55 = 3.35bb on 6d5c4h and Th9h6c), per combo (1326), per class and per range. GTOW's full
flop tree (BTN five sizes + all-in, turn five to six sizes, raises at every level) is 33-100 GB in theta, so to keep
each solve to a few minutes next to four other jobs the tree is cut (`--light --lighter --cap 3 --memory-mb 3500`,
about 2.9 GB, isomorphic):

- flop: BB check, donk b33 / all-in, raise vs the c-bet 33% / all-in; BTN **only the saved c-bet size and all-in**
  (GTOW's other four sizes left out), raise all-in;
- turn and river (every runout the same %): one bet size per player and all-in (turn BB 20%, BTN 20%; river the
  saved river's size), raises all-in only, the BB never leads; cap 3.

Tree differences the tool reports on every board: the BTN's four other flop sizes, and BB's second raise size facing
the c-bet (GTOW R5.9 vs b20, R10.4 vs b55). So the ranges reaching the c-bet node and the EVs below are those of a
simpler game: EV gaps 0.1-0.6bb per class are the tree, not the solver. Solves (theta fast-test build, `THETA_THREADS=4`,
load average 30-110 from other jobs): 64-484 s each, 150-283 iterations, exploitability 0.21-0.29% of the pot.

| Flop | Node | Player | P | GTOW EQR | theta EQR | GTOW / theta EQ | Range EV gap |
|---|---|---|---|---|---|---|---|
| 6d5c4h | flop root | BB | 6.10 | 97.9% | 99.2% | 51.0 / 51.0 | 0.04 |
| 6d5c4h | flop root | BTN | 6.10 | 102.2% | 100.8% | 49.0 / 49.0 | -0.04 |
| 6d5c4h | flop IP after check | BB | 6.10 | 85.8% | 82.0% | 48.2 / 45.3 | -0.25 |
| 6d5c4h | flop IP after check | BTN | 6.10 | 113.2% | 114.9% | 51.8 / 54.7 | 0.25 |
| 6d5c4h | flop OOP vs c-bet R3.35 | BB | 6.10 (pot 9.45) | 62.2% | 64.0% | 45.1 / 44.4 | 0.02 |
| 6d5c4h | flop OOP vs c-bet R3.35 | BTN | 9.45 | 149.1% | 146.8% | 54.9 / 55.6 | -0.02 |
| Ah9d4c | flop root | BB | 6.10 | 62.1% | 65.5% | 38.0 / 38.0 | 0.08 |
| Ah9d4c | flop root | BTN | 6.10 | 123.2% | 121.1% | 62.0 / 62.0 | -0.08 |
| Ah9d4c | flop IP after check | BB | 6.10 | 62.1% | 64.7% | 38.0 / 37.7 | 0.05 |
| Ah9d4c | flop IP after check | BTN | 6.10 | 123.2% | 121.4% | 62.0 / 62.3 | -0.05 |
| Ah9d4c | flop OOP vs c-bet R1.2 | BB | 6.10 (pot 7.30) | 66.5% | 64.7% | 37.5 / 37.7 | -0.03 |
| Ah9d4c | flop OOP vs c-bet R1.2 | BTN | 7.30 | 126.7% | 127.8% | 62.5 / 62.3 | 0.03 |
| Ks7d2c | flop root | BB | 6.10 | 77.2% | 79.3% | 42.6 / 42.7 | 0.06 |
| Ks7d2c | flop root | BTN | 6.10 | 117.0% | 115.4% | 57.4 / 57.3 | -0.06 |
| Ks7d2c | flop IP after check | BB | 6.10 | 77.2% | 78.4% | 42.6 / 42.2 | 0.01 |
| Ks7d2c | flop IP after check | BTN | 6.10 | 117.0% | 115.8% | 57.4 / 57.8 | -0.01 |
| Ks7d2c | flop OOP vs c-bet R1.2 | BB | 6.10 (pot 7.30) | 76.4% | 74.2% | 42.1 / 41.3 | -0.09 |
| Ks7d2c | flop OOP vs c-bet R1.2 | BTN | 7.30 | 126.3% | 126.8% | 57.9 / 58.7 | 0.09 |
| Qs8s3s | flop root | BB | 6.10 | 83.2% | 82.3% | 43.2 / 43.2 | -0.02 |
| Qs8s3s | flop root | BTN | 6.10 | 112.8% | 113.5% | 56.8 / 56.8 | 0.02 |
| Qs8s3s | flop IP after check | BB | 6.10 | 83.2% | 81.9% | 43.2 / 42.9 | -0.05 |
| Qs8s3s | flop IP after check | BTN | 6.10 | 112.8% | 113.6% | 56.8 / 57.1 | 0.05 |
| Qs8s3s | flop OOP vs c-bet R1.2 | BB | 6.10 (pot 7.30) | 82.2% | 78.0% | 43.6 / 42.5 | -0.16 |
| Qs8s3s | flop OOP vs c-bet R1.2 | BTN | 7.30 | 124.2% | 125.7% | 56.4 / 57.5 | 0.16 |
| QsQd5c | flop root | BB | 6.10 | 77.1% | 76.9% | 41.6 / 41.6 | -0.01 |
| QsQd5c | flop root | BTN | 6.10 | 116.3% | 116.5% | 58.4 / 58.4 | 0.01 |
| QsQd5c | flop IP after check | BB | 6.10 | 77.1% | 75.8% | 41.6 / 41.1 | -0.06 |
| QsQd5c | flop IP after check | BTN | 6.10 | 116.3% | 116.9% | 58.4 / 58.9 | 0.06 |
| QsQd5c | flop OOP vs c-bet R1.2 | BB | 6.10 (pot 7.30) | 78.3% | 71.7% | 41.4 / 40.7 | -0.20 |
| QsQd5c | flop OOP vs c-bet R1.2 | BTN | 7.30 | 124.5% | 127.5% | 58.6 / 59.3 | 0.20 |
| Th9h6c | flop root | BB | 6.10 | 86.0% | 86.7% | 44.1 / 44.1 | 0.02 |
| Th9h6c | flop root | BTN | 6.10 | 111.1% | 110.5% | 55.9 / 55.9 | -0.02 |
| Th9h6c | flop IP after check | BB | 6.10 | 85.9% | 81.9% | 44.1 / 41.0 | -0.26 |
| Th9h6c | flop IP after check | BTN | 6.10 | 111.1% | 112.6% | 55.9 / 59.0 | 0.26 |
| Th9h6c | flop OOP vs c-bet R3.35 | BB | 6.10 (pot 9.45) | 66.1% | 64.6% | 41.0 / 38.5 | -0.14 |
| Th9h6c | flop OOP vs c-bet R3.35 | BTN | 9.45 | 139.9% | 136.5% | 59.0 / 61.5 | 0.14 |

**EQR check on the flop: pass** (P equal on all 36 player-nodes; GTOW's EQR = its EV / (EQ x P) on every range total and
combo). Range EQR theta vs GTOW: median 1.5 points, max 6.6 (QsQd5c, BB facing the c-bet, where theta's BB range EV is
0.2bb lower in the cut tree). Facing the c-bet the BB's P is the flop's starting pot 6.1 (not the 7.3 / 9.45 in the
middle): over the whole pot theta's old EQR there read 16-35% lower (e.g. 6d5c4h 64.0% x 6.1 / 9.45 = 41%).
Per-combo EQR gaps (mean over the range, both players' EQ above 2%) are 3-16 points, from the cut tree's strategy
differences (EQ per combo is identical at the root: 0.00 points).
Output: `compare_gtow_flop.txt` / `.json` (the node reads), `compare_gtow_flop_solves.txt` (the solve log; its node comparisons are superseded: that run paired GTOW's sizes with theta's greedily, which put 6d5c4h's and Th9h6c's b55 c-bet on the wrong size; the tool now pairs equal sizes first, and `compare_gtow_flop.txt` is the re-read with `--reuse`; the river results are identical under the new pairing). Reproduce:

    THETA_THREADS=4 node scripts/compare_gtow.js fixtures/gtow/postflop_lib_*.json --theta <theta> --flop --no-river \
        --light --lighter --cap 3 --memory-mb 3500 --force --out <dir>       # --reuse reads the .cfr files again

**Class EQR in the fixtures is not GTOW's.** `poker-coach/tools/gtow_ref.js` wrote each class's `eqr` as EV / (EQ x the
whole pot) itself (GTOW's API sends per-combo and range EQR only), so at every bet-outstanding node the fixture's class
EQRs follow the whole pot while GTOW's own range totals follow P. compare_gtow.js now rebuilds GTOW's class EQR from the
class's EV and EQ with P; `fixtures/gtow/README.md` says so.

## Where EQR is hidden (the app)

"Hidden" = no EQR column, value, display option, tooltip part or legend; the API still returns `null`.

| Where | Before | Now |
|---|---|---|
| Preflop viewer: node header ("EQ x · EQR y"), hand panel, grid display menu (EQR heat), tooltips | shown (theta's own preflop EQR) | **hidden by default**; Settings > Advanced > "Show EQR before the flop" (off by default, `settings.preflopEqr`) shows it as before. EV and EQ always shown |
| Postflop node where no hand has EQR (ICM / bounties without a chip EV) | "EQR –" in the hand panel, "Ranges here", the combo table column | no EQR anywhere on the node (`nodeHasEqr()` in postflop.js; `viewHasEqr()` in rangeviewer.js) |
| Postflop node with EQR, one hand with EQ 0 | "–" | "–" (unchanged: GTOW sends 0 there) |
| Flop report table (root EQR) | OOP / IP EQR columns always | columns only when some flop has an EQR |
| Study summary EQR row | only when defined | unchanged; tooltip gives P |
| Help "EV, EQ and EQR" | whole-pot formula | P's definition, the facing-a-bet and re-raise examples, preflop hidden by default |

Screenshots (`shots/`, 1440x900, headless Chrome over the DevTools protocol, `results/gui_merge_2026-12-16/smoke/layout.mjs`'s
browser helpers):
- `before_postflop_facing_bet_*` / `after_postflop_facing_bet_*`: Ks7d2c4h9s river, pot 8.5, 33.4 behind, OOP checks,
  IP bets 4.25 (50%), OOP to act, grid on EQR. "Ranges here": OOP (facing) EQR **42% before, 64% after** (P 8.5
  instead of 12.75: EV 1.76, EQ 32.6%); IP 128% both (P = whole pot for the bettor here). Class EQRs rise the same way
  (AA 95% -> 143%).
- `before_preflop_viewer` / `after_preflop_viewer`: heads-up 10bb push/fold, chip EV, SB to act. Before: "EQ 50.0% ·
  EQR ..." and an EQR display option; after: "EQ 50.0%", no EQR option, no EQR text on the page.
  `after_setting_on_preflop_viewer`: the same with the advanced setting on (EQR back).

## Goldens re-recorded (GOLDEN_UPDATE=1; every difference checked to be EQR only)

A script compared each file's JSON before and after: every changed value is under an `eqr` / `hand_eqr` key, the new
`eqr_pot` object, or an EQR line of a text reply ("EQR (EV as a share of the pot / (equity x P)): OOP x (P p) ...").

- theta-api `tests/golden/expected/`: `postflop_solve_node.json` (97 values: bet-outstanding nodes' EQR, `eqr_pot`),
  `postflop_save_load.json` (39), `postflop_locks.json` (12), `postflop_exploit_trust_why.json` (6),
  `models_postflop.json` (4), `gui_misc_args.json`, `postflop_study_quiz_categories.json`, `postflop_turn_cards.json`,
  `postflop_upi.json` (2 each: the `eqr_pot` key and the text reply's EQR line).
- theta-api `tests/golden/formats.json`: the digests `cfr.read.load` and `cfr.read.nodes` (digests of node replies,
  which now carry `eqr_pot`); the written .cfr bytes and every other pin are unchanged.
- theta-cli `tests/golden/postflop_solve.txt` (the EQR line), `postflop_solve_json.txt` (the `eqr_pot` block only).
- Re-recording also rewrote `postflop_report.json` (key order only) and `files/model_v2.json` (timestamps only): both
  restored, the tests pass with the old files.

## Gates

- App, against this branch's server (`THETA_THREADS=4`): `results/gui_merge_2026-12-16/smoke/layout.mjs` **all 50
  view/size lines pass** (light only, ranges never scroll); `run.mjs` 29 of 30 pages pass, 0 runtime errors. One check
  of `w1-pushfold` expected "EQ x% · EQR –" in the preflop header and now checks that the header has EQ and no EQR
  (updated in `pages/w1-pushfold.mjs`). `w1-mc` fails one lock-command check on and off ("unlock all", "reset
  strategies" or "combos on the board", a different one each run, machine load average 10-25): the same page also
  fails "unlock all" against main's server and web files from before this change, so it is a timing flake of that
  page, not this change.
- Rust: the suite, doctests, `scripts/check-docs.sh` (every operation and command documented) and
  `scripts/check-arch.sh` (8 violations: 7 unsafe, 1 size, all in files this branch does not touch) are in the
  branch's report.
