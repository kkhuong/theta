# Theta against GTO Wizard in multiway pots (2026-12-29)

**Theta and GTO Wizard agree on every 3-way river, and on the common spots of an 8-player all-in-or-fold table with up to four players in the pot. On 3-way turns they are up to 0.9 % of the pot apart. No wrong number was found in Theta, so nothing in the solver was changed. One hang was found, in `solve_branch` on nearly impossible lines (not fixed yet).**

| What | Compared | Result |
|---|---|---|
| 3-way rivers after a flop and a turn | 10 rivers, all three players | EVs at most 0.04 % of the pot apart |
| 3-way turns | 11 turns | flop checked: 0.05 to 0.21 % of the pot apart; flop bet and called twice: 0.13 to 0.93 % |
| Before the flop, 8 players, all-in or fold, ICM | 178 spots, 103 of them reached 0.1 % of the time or more | those 103: 0.3 points apart on average, 3.5 at most |
| Random rivers against a calculator that shares no code with Theta | 18,981 on the CPU (2 to 4 players), 3,303 on a Mac's GPU (3 players); chips and ICM, unequal stacks, side pots | no disagreement: EV and best-response gain within 0.02 % of the pot |

GTO Wizard solves at most three players after the flop (it refused trees of 4, 5 and 6 on this date) and up to nine before it. Theta takes up to four after the flop.

## Not covered

- **Whole flops.** GTO Wizard's two flops were read, but Theta's side was not solved: 7 GB and about 5.7 hours for 9♥7♥4♣, 11.6 GB and about 9.4 hours for K♠7♦2♣ (Theta's own estimate, M3 Pro, 16-bit).
- **Five and more players in a pot.** Every spot of the 8-player table where four are all-in already is reached less than 0.1 % of the time.
- **4-way flops and turns** have no second opinion here. 4-way rivers do: the calculator.
- **3-way after the flop under ICM** against GTO Wizard: only ChipEV was compared. The random rivers include ICM.
- One turn and two rivers of the plan, and three all-in-or-fold tables of six players: GTO Wizard's request limit ended the reading.

## The 3-way spot

8 players, 40bb each, ChipEV, big blind ante 1bb. LJ opens to 2bb, BTN and BB call: 7.5bb in the pot, 38bb behind. GTO Wizard's preflop ranges, given to Theta combo by combo.

| Street | Bet | Raise |
|---|---|---|
| Flop | 50 % of the pot | 66 %, all-in |
| Turn, river | 75 % | 66 %, all-in |

Sizes are rounded to 0.1bb in both. GTO Wizard adds an all-in as a first bet when stacks are short for the pot: it did with 34.2bb behind a pot of 18.9bb and did not with 38bb behind 7.5bb. Theta was given the same.

Two flops, K♠7♦2♣ and 9♥7♥4♣; "checked" is X-X-X on the flop, "bet, called twice" is LJ betting 3.8bb and both calling. The rivers come after a turn all three check.

### Rivers

EV in bb, GTO Wizard / Theta.

| River | Flop | Pot | BB | LJ | BTN | Largest gap, % of the pot | Most anyone gains: GTOW / Theta |
|---|---|---:|---:|---:|---:|---:|---:|
| K♠7♦2♣ 5♥ J♣ | checked | 7.5 | 2.420 / 2.419 | 3.118 / 3.120 | 1.962 / 1.961 | 0.02 | 0.020 / 0.044 |
| K♠7♦2♣ 5♥ J♣ | bet, called twice | 18.9 | 8.685 / 8.685 | 5.730 / 5.731 | 4.485 / 4.484 | 0.01 | 0.019 / 0.047 |
| K♠7♦2♣ A♦ 4♠ | checked | 7.5 | 2.272 / 2.271 | 2.977 / 2.977 | 2.252 / 2.252 | 0.00 | 0.014 / 0.049 |
| K♠7♦2♣ A♦ 4♠ | bet, called twice | 18.9 | 6.304 / 6.303 | 7.890 / 7.887 | 4.706 / 4.710 | 0.02 | 0.021 / 0.043 |
| K♠7♦2♣ 7♥ T♦ | checked | 7.5 | 2.306 / 2.305 | 2.772 / 2.772 | 2.422 / 2.422 | 0.01 | 0.022 / 0.048 |
| K♠7♦2♣ 7♥ T♦ | bet, called twice | 18.9 | 9.915 / 9.914 | 4.006 / 4.005 | 4.979 / 4.981 | 0.01 | 0.023 / 0.045 |
| 9♥7♥4♣ 2♠ K♦ | checked | 7.5 | 2.611 / 2.612 | 2.755 / 2.755 | 2.134 / 2.133 | 0.01 | 0.015 / 0.047 |
| 9♥7♥4♣ 2♠ K♦ | bet, called twice | 18.9 | 6.172 / 6.179 | 7.999 / 8.000 | 4.729 / 4.721 | 0.04 | 0.010 / 0.045 |
| 9♥7♥4♣ K♥ 3♠ | checked | 7.5 | 2.746 / 2.746 | 2.656 / 2.656 | 2.098 / 2.098 | 0.01 | 0.012 / 0.049 |
| 9♥7♥4♣ K♥ 3♠ | bet, called twice | 18.9 | 7.675 / 7.677 | 6.027 / 6.028 | 5.198 / 5.195 | 0.01 | 0.018 / 0.044 |

- The calculator works both programs' strategies out itself. It gets GTO Wizard's own EVs within 0.0015bb and Theta's to the last digit shown.
- "Gains": the most any player could add by changing strategy alone, % of the pot. Both are close to an equilibrium; Theta was stopped at 0.05 %.
- How often each action is taken by the first three decisions: at most 1.5 points apart.

### Turns

EV in bb, GTO Wizard / Theta. Theta deals every river; its river menu includes the all-in bet.

| Turn | Flop | Pot | BB | LJ | BTN | Largest gap, % of the pot | The same with GTOW's turn play forced |
|---|---|---:|---:|---:|---:|---:|---:|
| K♠7♦2♣ 5♥ | checked | 7.5 | 2.17 / 2.16 | 2.95 / 2.94 | 2.38 / 2.40 | 0.21 | 0.15 |
| K♠7♦2♣ 7♥ | checked | 7.5 | 2.42 / 2.41 | 2.90 / 2.90 | 2.18 / 2.19 | 0.12 | 0.19 |
| K♠7♦2♣ A♦ | checked | 7.5 | 1.48 / 1.46 | 3.66 / 3.66 | 2.37 / 2.38 | 0.15 | 0.21 |
| K♠7♦2♣ 5♥ | bet, called twice | 18.9 | 6.70 / 6.53 | 5.12 / 5.22 | 7.08 / 7.16 | 0.93 | 0.69 |
| K♠7♦2♣ 7♥ | bet, called twice | 18.9 | 10.15 / 10.02 | 3.22 / 3.31 | 5.53 / 5.57 | 0.69 | 0.48 |
| K♠7♦2♣ A♦ | bet, called twice | 18.9 | 4.86 / 4.85 | 6.45 / 6.49 | 7.59 / 7.55 | 0.25 | 0.31 |
| 9♥7♥4♣ 2♠ | checked | 7.5 | 2.64 / 2.63 | 2.63 / 2.64 | 2.23 / 2.23 | 0.15 | 0.17 |
| 9♥7♥4♣ 8♦ | checked | 7.5 | 2.92 / 2.91 | 2.19 / 2.19 | 2.40 / 2.40 | 0.05 | 0.20 |
| 9♥7♥4♣ K♥ | checked | 7.5 | 2.33 / 2.33 | 2.98 / 2.98 | 2.19 / 2.19 | 0.08 | 0.07 |
| 9♥7♥4♣ 2♠ | bet, called twice | 18.9 | 3.71 / 3.66 | 7.42 / 7.45 | 7.78 / 7.79 | 0.25 | 0.19 |
| 9♥7♥4♣ K♥ | bet, called twice | 18.9 | 5.11 / 5.09 | 5.96 / 5.97 | 7.82 / 7.84 | 0.13 | 0.09 |

**Where the gap comes from.** The last column forces GTO Wizard's turn strategy on all three players in Theta (nodelocks on every turn decision read; lines past the fourth action are free), so only the values of the rivers differ. The gap stays about as large: 0.07 to 0.21 % after a checked flop, 0.09 to 0.69 % after a bet one. So it is mostly not the turn play but what the rivers are worth.

- Theta's side is stable: K♠7♦2♣ 5♥ (bet), the largest gap, moves by 0.01bb when solved about nine times more exactly (gains of 0.17 %, then 0.02 % of the pot).
- Theta's rivers equal GTO Wizard's own river solves (above).
- **Likely cause, not proven:** GTO Wizard estimates the rivers when it solves a turn and does not deal them out. Its method is not visible from outside.

## How many rounds are needed

There were three kinds of gap, and more rounds close only the first.

| Gap | What closes it |
|---|---|
| Action frequencies on lines that come up 0.01 % of the time or more | **More rounds:** 1,000 instead of 300 |
| Before the flop: a spot the Monte Carlo hardly ever deals | **Deals aimed at that spot** (`solve_branch`), not more deals of the whole hand |
| EVs of 3-way turns, up to 0.9 % of the pot | Not rounds: see Turns |

**3-way rivers**, four of them, against GTO Wizard. The last four columns: points between the two programs' action frequencies, mean / largest, by how often the line comes up.

| Rounds | Most anyone gains, % of the pot | Largest EV gap, % of the pot | Lines over 1 % of the time | 0.1 to 1 % | 0.01 to 0.1 % | rarer |
|---:|---:|---:|---:|---:|---:|---:|
| 100 | 0.43 | 0.154 | 1.6 / 8.8 | 3.0 / 25.9 | 8.8 / 37.4 | 18.2 / 77.1 |
| 300 | 0.065 | 0.035 | 0.4 / 3.2 | 0.8 / 3.7 | 2.7 / 18.5 | 12.3 / 70.1 |
| 1,000 | 0.0085 | 0.013 | 0.2 / 0.9 | 0.4 / 2.8 | 1.0 / 5.8 | 10.0 / 84.7 |
| 3,000 | 0.0013 | 0.014 | 0.2 / 0.9 | 0.5 / 3.4 | 0.8 / 5.9 | 8.9 / 74.2 |
| 10,000 | 0.0011 | 0.014 | 0.2 / 1.2 | 0.5 / 3.7 | 0.8 / 5.7 | 9.7 / 71.5 |

- **EVs are done first:** after 300 rounds they are within 0.04 % of the pot. Theta's default stop (`target_exploitability` 0.3 % of the pot) comes sooner, between 100 and 300 rounds: good for EVs to about 0.15 %, not for frequencies.
- **To study frequencies, use 1,000 rounds or more** (`iterations` 1000, `target_exploitability` 0.01). More than that changes little.
- **Lines rarer than 0.01 % do not settle on GTO Wizard's numbers with any number of rounds tried:** still about 10 points apart. Hardly any chips depend on them, so many strategies are equally good for the players' EVs. Do not read either program's frequencies there as the answer. A single line can still come close: K♠7♦2♣ 7♥ T♦, BB bets, LJ raises, BTN jams (0.001 % of the time), the BB folds 73.9 % after 1,000 rounds and 91.5 % after 10,000; GTO Wizard 91.3 %.

**3-way turn**, K♠7♦2♣ 5♥ (bet), against the BB's 6.70bb in GTO Wizard:

| Most anyone gains, % of the pot | 0.17 | 0.07 | 0.02 |
|---|---:|---:|---:|
| BB's EV in Theta, bb | 6.516 | 6.523 | 6.526 |

**Before the flop, Monte Carlo:** go by the visits to the spot, not by the deals of the solve (table below). From 10,000 visits on, the gaps are 0.3 points on average.

## Before the flop: up to four players in the pot

The satellite of 2026-12-28: 8 players left, four equal prizes, stacks 45.5 / 10 / 12.5 / 3.67 / 9.27 / 1.63 / 12.55 / 7.4bb (first to act to BB, before posting), ante 0.125bb each, plain ICM, all-in or fold. GTO Wizard's run of that day against Theta's Monte Carlo engine (200 million deals, two seeds), which has no limit on players in a pot.

How often a player goes in, points apart, in the 103 spots reached 0.1 % of the time or more: mean 0.31, largest 3.5. By players all-in already: none 7 spots, one 28, two 55, three 13.

The three spots more than 2 points apart:

| Spot | GTO Wizard | Theta, two seeds |
|---|---:|---:|
| BTN (1.63bb), HJ all-in, CO folds | 49.1 | 45.2, 46.0 |
| BB, HJ all-in and BTN calls | 44.9 | 48.4, 47.1 |
| BTN, LJ all-in, HJ and CO fold | 65.7 | 63.1, 64.1 |

The second was worked out from scratch (`tools/judge.mjs`: own hand ranking, side pots and ICM, folded cards counted). Theta's gain of a call over a fold is right within the noise for every hand printed (AA $56.1 against $57.4 ± 1.8, JTs $7.8 against $9.3 ± 1.7, 72o -$7.9 against -$7.7 ± 0.8). The hands the programs disagree on are close decisions.

**The other 75 spots are not a strategy, and Theta says so.** They are reached less than 0.1 % of the time; the answer carries `not_a_strategy` and where the line left the solution. The gaps there go up to 44 points:

| Theta's visits to the spot | Spots | Mean gap | Largest |
|---|---:|---:|---:|
| under 1,000 | 17 | 19.4 | 44.4 |
| 1,000 to 10,000 | 36 | 2.1 | 6.3 |
| 10,000 and more | 125 | 0.3 | 3.5 |

The largest: U8 jams, LJ, CO and BTN call, SB folds, BB to act. GTO Wizard's BB calls 0.5 % of the time, Theta shows 45 % after 84 visits in 200 million deals. The calculator prices every hand it could deal often enough as a clear fold, so GTO Wizard is right. Theta shows hands without an average yet as every action equally often.

**Closed with `solve_branch`.** It deals only hands that reach the chosen decision. The same spot, after 40 million deals of the whole hand:

| Deals aimed at the spot | BB goes in |
|---:|---:|
| 0 | 48.1 % (158 of 169 hands still at the starting 50 %) |
| 100,000 | 0.1 % |
| 1,000,000 | 0.0 % |
| 10,000,000 | 0.1 % |
| *GTO Wizard* | *0.5 %* |

It takes the ranges that lead there as they are, and those are rare lines too: BTN's call before it is 14 % in Theta and 44 % in GTO Wizard. To settle a whole line, aim deals at its decisions one after another, the last one last. Done below.

**The same for every rare spot.** 100,000 aimed deals for each marked decision with under 10,000 visits, from the top of each line down (78 runs, two seeds):

| 75 marked spots, points from GTO Wizard | Mean | Largest |
|---|---:|---:|
| Before | 5.61 | 43.1 |
| 100 million more deals of the whole hand | 4.64 | 41.0 |
| After the aimed deals | 1.84 | 47.4 |
| After, without the line U8 all-in, LJ and HJ or CO call (68 spots) | **0.16** | **0.7** |

On that line GTO Wizard has not finished: it has the BTN call 44 to 49 % with hands that lose money against its own ranges. Worked out from scratch, folding all but AA is right there, and Theta now folds about 99 %.

The test also found that `solve_branch` can hang when several players hold practically only AA. That, the full table and what to build: `docs/design/finish_rare_spots_2026-12-29.md`.

**Not to be mixed up with** the BB behind HJ's all-in and BTN's call (table above), a common spot. There the exact engine called 56.0 % of the time because it left the folded cards out of three-way all-ins. That was a bug, fixed the same day (`results/bunching_3way_2026-12-29/`): 45.7 % now, GTO Wizard 44.9 %.

## The calculator

`tools/river_check.mjs` takes a finished river of 2 to 5 players and works out every player's EV and best-response gain. It has its own hand ranking, betting rules, side pots, tree walk and ICM, and takes nothing from Theta but the strategy. It also checks who acts and what is in the pot at every decision.

- For three players in chips it sums quickly and was compared with a plain count of every deal: the same to 1e-7.
- It notices faults (`tools/sens.mjs`): a board card of another suit moves the EV by 5.3 % of the pot, 5 % less in the pot 1.9 %, call and fold swapped at one decision 3.1 %, one combo left out of a range 0.07 %.
- Largest difference from Theta in all random rivers: 0.017 % of the pot (four players, chips; Theta's reported numbers are rounded and in single precision on the GPU).

## Files and how to run it again

Theta 33333542c, M3 Pro. `THETA=<program>` and `MW_OUT=<folder>` choose the program and where results go.

| Script in `tools/` | Does |
|---|---|
| `random_rivers.mjs SEED MS`, `random_rivers_sum.mjs` | random rivers against the calculator; `DEVICE=gpu_only` for the GPU |
| `compare.mjs RAW river` | the river table |
| `lock.mjs RAW NAME` | one turn, free and with GTO Wizard's turn play forced (`RJ=1`: river all-ins) |
| `rounds.mjs RAW NAMES`, `rounds_table.mjs` | the table of rounds |
| `sweep.mjs`, `sweepcmp.mjs` | aimed deals for every rare spot; the versions compared |
| `judge_seat.mjs LINE DEALS` | as `judge.mjs` for any seat |
| `stuck.mjs`, `raise2.mjs` | the ranges of a spot that hangs; cost on a table with raises |
| `branch.mjs CALL` | deals aimed at one rare spot |
| `rare_river.mjs RAW NAME` | rare lines at 1,000, 10,000 and 60,000 rounds |
| `satcmp.mjs RAW SEED1 SEED2`, `visits.mjs SEED1` | the 8-player table; gaps by visits |
| `judge.mjs LINE DEALS` | the last player's call or fold after all-ins, from scratch |
| `flop.mjs RAW dry\|fd [est]` | a whole flop: the estimate, or the solve |

`rivers.jsonl` and `turns.txt` are the results behind the tables. GTO Wizard's full data is not in this public repository; it is kept privately in `poker-coach/reports/multiway_gtow_2026-12-29/` (3-way) and `poker-coach/reports/sat_8left_4seats_2026-12-28/gtow/` (8 players).

## After a change to the multiway solver

Run `random_rivers.mjs` for a minute on each device (no line may be `bad` or `err`), then `compare.mjs RAW river`: every river should stay within 0.05 % of the pot.
