# Bunching on by default for every way into a postflop solve (2026-12-24, branch theta-bunching-default-everywhere)

**The condition on this branch is met.** It turns bunching on for spots with tournament payouts too, and needed `theta-2way-bunching-baseline` and `theta-3way-icm-baseline` in
main first (without them 2-way was wrong by up to 0.3 % of the pot's worth with `marginal`, 3-way as described in `../3way_icm_baseline_2026-12-24`). Both are in main 92a57877c,
which is merged here. `theta-3way-icm-gpu` is not: never merge it next to this branch without `theta-3way-icm-bunching` (its kernels read the reaches without the weights).

Bunching: the folded players' likely cards change how likely each hand and runout is. The default method is `marginal`, about 1.1x the time
(`../bunching_default_2026-12-24`).

## Who knows who folded, before and after

Every row marked "run" was called once on the old build (6701c16d2 with main) and again on the new one; the others were read from the code and are
covered by the tests named below.

| Way in | Before | Now |
|---|---|---|
| `postflop_solve`, both ranges `{"gtow"}` at one closed line; chip EV, ICM, tournament ICM, FGS, satellite, bounties (run) | on | on |
| `postflop_solve`, typed ranges (run) | off, with the reason | on with the new `seats`; without them off, and the reason says what to give |
| `postflop_report`, `postflop_auto_sizing` (run) | as their spot, said | the same, `seats` too |
| `postflop_patterns` (run) | as its spot, said only when on, and only inside the echoed spot | `bunching` in the answer and the text, at every level |
| `postflop_best_size` (run) | as its spot, never said | `bunching` in the answer and the text |
| `report_queue` | its report's arguments and answer | the same |
| App, typed spot (run in Chromium) | off until the folded players were picked | on: the charts by the form's positions; bad positions are asked for |
| App, "From preflop…" (run) | the range only | the range, its seat, and the line's folds when two players are left |
| App, flop opened from Preflop or Sims | on, the line's folds | the same |
| App, Auto sizes page (found here) | **the form's bunching was not sent** | sent, and shown with the result |
| My Hands, Practice (nine lines run) | off for limped pots, a fold after putting chips in, a dead small blind, U9 opening | on for all of them. Off when nobody folded, when everyone who folded had chips in or faced a 3-bet, or when a player sat before U9 |
| A My Hands spot that is off, opened in the form | a bare "none": read as the user's choice | `{"method": "none", "reason": ...}`: the form shows the reason |
| `postflop_solve_multiway` (run) | off; `{"gtow"}` ranges refused | on from three `{"gtow"}` ranges at one closed line, or `seats.in_pot` |
| App, 3-way page (came with `theta-app-parity`; run) | no bunching unless asked | on: the charts by the three positions, as the 2-way form |
| Nodelock re-solves, ladders, saved spots, fast packs | the solve's weights | the same (tests: re-solve, save and load, the pack's cache entry) |
| Play | no bunching | right: always two players, nobody folded (docs/reference/play.md) |
| Pio's algorithms, `theta-upi`, HRC mode | off, said | the same |
| Flops inside preflop solves | off | off: "What it would take" below |

Off by the user's choice stays off everywhere: asked, saved, opened again, re-solved.

## The rule (`spots/bunching.rs`, `Line` and `from_seats`)

One rule for the API, the reports, the app and My Hands. The charts (GTO Wizard, 8-max, chip EV, equal stacks, BB ante 1bb) know two things: what a seat folds
when folded to, and what it folds facing one open. So a folded seat gets

- before the first raiser or limper: its folds when folded to;
- behind the first raiser: its folds facing that open;
- behind a limper: its folds facing an open of the limper's seat (the charts have no limped pots; why: "Limped pots" below);
- behind a 3-bettor, or after putting chips in: nothing. Its cards stay random and the answer names it (`left_out`).

2 to 9 players, counted back from the BB; U9 uses U8's charts. The depth is the stack behind plus an even share of the pot. A pot of up to 2bb a player
counts as limped, from 5bb a player as 3-bet, unless `pot_type` says otherwise.

## How good are the folds?

`crates/theta-api/examples/bunching_folds_check.rs`. Theta solves the preflop game itself (Monte Carlo, BB ante 1bb in every spot), which gives the ranges in the pot and what
every other seat really folded: the right folds. The flop is solved without bunching, with the charts by the seats, and with the right folds, each with `marginal` to about 0.3 %. Each
answer is then read in the game with the right folds (`separable`, 4 million deals): what perfect opponents gain there, the mean of the two players, % of the pot (tournaments: of what
the pot is worth to each). The last column is the solve's own gap, so the charts cost what they lose beyond it. A few hundredths mean nothing. Sizes: 33 % on the flop, 75 % on turn and river, and all-in;
hands under 3 % in the ranges in the pot are left out. Raw: `raw/folds_priced.csv`.

| Spot | Flop | None | Charts | Right folds | Gap of the right one |
|---|---|---|---|---|---|
| Chip EV: 8 players, 10bb, BTN vs BB | 9d9c5s | 0.30 | 0.15 | 0.17 | 0.17 |
| Chip EV: 8 players, 20bb, BTN vs BB | Kh7d2c | 0.77 | 0.32 | 0.26 | 0.26 |
| Chip EV: 8 players, 40bb, CO vs BB | 8h7h4c | 1.57 | 0.37 | 0.30 | 0.29 |
| Chip EV: 8 players, 40bb, U8 vs BB | QhJh7c | 0.43 | 0.25 | 0.24 | 0.23 |
| Chip EV: 8 players, 100bb, BTN vs BB | Ah8d3c | 1.22 | 0.37 | 0.29 | 0.29 |
| Chip EV: 6 players, 25bb, BTN vs BB | 7h6d4c | 1.17 | 0.30 | 0.26 | 0.26 |
| Chip EV: 6 players, 25bb, LJ vs BB | QhJh7c | 0.39 | 0.23 | 0.27 | 0.27 |
| Chip EV: 9 players, 30bb, BTN vs BB | KhKd5c | 1.12 | 0.33 | 0.27 | 0.27 |
| Chip EV: 9 players, 30bb, U9 vs BB | Kh8h4h | 0.61 | 0.33 | 0.29 | 0.29 |
| Chip EV: 8 players, 12-60bb, CO vs BB | 7h6d4c | 2.41 | 0.39 | 0.28 | 0.27 |
| Chip EV: 8 players, 12-60bb, LJ vs BB | AsJd6s | 0.79 | 0.33 | 0.27 | 0.27 |
| Chip EV: 3-bet pot, 8 players, 40bb, CO vs BTN | Ts6d2c | 0.72 | 0.35 | 0.27 | 0.27 |
| Chip EV: 3-bet pot, 8 players, 40bb, HJ vs CO | Ah8d3c | 0.69 | 0.37 | 0.28 | 0.27 |
| Tournament: bubble, 25 left, 24 paid, 25bb each, CO vs BB | Ah8d3c | 1.35 | 0.57 | 0.28 | 0.28 |
| Tournament: the same bubble, U8 vs BB | 9h9d4c | 0.86 | 0.32 | 0.27 | 0.27 |
| Tournament: final table, 9 players, 9-52bb, CO vs BB | 7h6h3h | 1.06 | 0.44 | 0.29 | 0.28 |
| Tournament: the same final table, LJ vs BB | Td9d4s | 0.77 | 0.34 | 0.28 | 0.28 |
| Tournament: final table, 6 players, 12-55bb, BTN vs BB | Kh7d2c | 0.60 | 0.27 | 0.28 | 0.28 |
| Tournament: the same final table, HJ vs BB | 8h4h2c | 0.41 | 0.32 | 0.30 | 0.30 |
| Tournament: satellite, 8 players, 5 seats, 14-32bb, HJ vs BB | Qs7d3d | 0.57 | 0.33 | 0.29 | 0.28 |

**The charts were never worse than no bunching in a raised or 3-bet pot**, and always better, tournament or not: they lose at most 0.29 % more than the right folds (the bubble, CO vs BB, where
everyone folds more than the chip EV charts say), usually under 0.1 %; without bunching it is 0.1 to 2.1 %. So they stay on by default for every payout model. A solved preflop hand's
own folds come first wherever the spot was opened from one.

Two smaller questions: a 6-handed table is about as well served by 6-handed as by 8-handed charts (0.30 against 0.29, 0.23 against 0.31); U9 modelled with U8's folds
beats leaving it random (0.33 against 0.38). A 3-bet pot treated as a raised one, with chart folds behind the 3-bettor, is much worse (0.60 and 0.68 against 0.35 and 0.37).

### Limped pots

Here the charts were worse than nothing. The charts have no limped pots, and the first rule gave every folded seat its folds from an unopened pot. 6 players, 25bb, BB ante 1bb, the limper
against the BB, % of the pot lost:

| Limper | Flop | None | First rule | Seats behind the limper random | Now: as facing an open | Right folds |
|---|---|---|---|---|---|---|
| LJ | Kh7d2c | 0.61 | **0.76** | 0.61 | 0.33 | 0.28 |
| CO | 9s8d3c | 0.93 | 0.57 | 0.60 | 0.39 | 0.29 |
| BTN | Qs7s3s | 0.95 | | | 0.42 | 0.29 |
| HJ | 8h8d3c | 1.00 | | | 0.38 | 0.29 |

The rule came from the first two; the other two were run after it. (With LJ limping everyone who folded sat behind, so "random" is no bunching.) In `raw/folds_priced.csv` the LJ and CO rows
"charts" are the first rule and "vs an open" the present one; the BTN and HJ rows "charts" are the present one. Only 25bb with 6 players was measured.

## Where the cheap method itself goes wrong: narrow folds

`marginal` weighs each live hand alone. Folds that hold cards both live players need make pairs of hands impossible that it still counts: Kh7d2c5s9h, AK,88
against KQ,66, KK folded, 1.5 pots behind: OOP's EV 78.3 of 100 shown, 67.8 true (found by the review of `theta-clear-errors`).

**The measure** (`theta_cards::bunching::misdealt_share`): over the pairs of live hands, how often each comes by the marginal weights against how often with the
cards the two take from each other; half the sum of the differences is the share of all deals on the wrong pairs. About 1 ms from tables the method has already
counted. 3 players: the sum over the three pairs.

**Against the truth** (`raw/narrow_random.csv`, 15,285 random spots: 14,055 2-way rivers and some turns, solved with `marginal` and read in the `exact` game, 8,632 of them rivers under
tournament ICM; 1,230 3-way rivers read with every live hand weighed together, `three_way_random.rs`; 0.5, 1.5, 4 and 8 pots behind; % of the pot, or of what the pot is worth):

| Share | 2-way: spots | EV off, median / 95 % / worst | Hidden gain, 95 % / worst | 3-way: spots | EV off, median / 95 % / worst |
|---|---|---|---|---|---|
| 0-0.2 % | 5,379 | 0.01 / 0.05 / 0.3 | 0.02 / 1.0 | 132 | 0.02 / 0.11 / 0.2 |
| 0.2-0.5 % | 3,041 | 0.05 / 0.24 / 1.5 | 0.17 / 1.6 | 208 | 0.07 / 0.23 / 0.6 |
| 0.5-1 % | 2,176 | 0.13 / 0.52 / 2.8 | 0.49 / 9.1 | 153 | 0.14 / 0.69 / 2.3 |
| 1-2 % | 1,753 | 0.25 / 1.08 / 7.1 | 1.10 / 21.3 | 197 | 0.32 / 1.13 / 2.7 |
| 2-5 % | 1,313 | 0.51 / 2.39 / 14.7 | 3.57 / 47.3 | 318 | 0.69 / 2.55 / 12.0 |
| 5-10 % | 298 | 1.23 / 6.39 / 22.6 | 12.44 / 65.6 | 136 | 1.88 / 6.56 / 13.3 |
| 10-100 % | 95 | 2.51 / 18.74 / 28.0 | 42.26 / 76.7 | 86 | 3.58 / 18.24 / 40.5 |

The EV error is about the share itself in 95 spots of 100, whatever the payouts. What a perfect opponent gains beyond the figure shown is usually smaller and at times many times larger.

**Real lines** (`raw/narrow_real_lines.csv`): 495 lines that reach a flop with two players in the saved 8-max chart trees at 10, 15, 20, 25, 40, 60 and 100bb (BB ante 1bb), raised,
3-bet, 4-bet and limped, a random flop and river each, with the line's own folds, Theta's charts, and the charts 6-handed: 2,610 measurements.

| Folds | Measurements | Median share | 95 % | Largest |
|---|---|---|---|---|
| the line's own | 990 | 0.27 % | 0.33 % | 0.52 % |
| Theta's charts, 8-handed | 986 | 0.26 % | 0.33 % | 0.37 % |
| Theta's charts, 6-handed | 634 | 0.18 % | 0.24 % | 0.27 % |

**What Theta does**: over 0.5 % for each pair of players in the pot (1.5 % 3-way) the answer, the text, reports, best size, patterns, My Hands and the app say that the EVs can be off by about that much,
and that the exploitability does not see it. With the folds Theta gives by itself this never happened; it takes folds typed by hand or read from a file. One
place decides (`ON_NARROW` in `spots/bunching.rs`), set to `Exact` (the owner's choice): 2-way turns and rivers over the limit are solved with `exact`, unless the caller names a method; flops and 3-way pots warn.
The method is settled before the estimate, which counts its time, its weights and its tables. On a flop with folded ranges typed by hand the limit is 0.2 % (`NARROW_SHARE_TYPED_FLOP`): of 50 random typed
spots between 0.2 and 0.5 % some were off by up to 1.17 % of the pot (EV) and hid a gain of up to 1.24 %. With the charts' folds marginal was within 0.06 % of the pot of exact on flops (both from the
independent reading of this branch).

**What `exact` costs** (`bunching_exact_time.rs`, 4-core x86, six folded seats, time per iteration against no bunching; counting first takes about 2 s):

| Hands of each player | River | Turn | Flop |
|---|---|---|---|
| about 60 | 6-7x | 4-5x | 2-3x (19 MB) |
| about 155 | 19-20x | 13-16x | 7-9x (113 MB) |
| about 300 | 38-45x | 31x (18 MB) | |
| about 700 | 113-126x | 60-79x (92 MB) | |

The old estimate (0.4 x the smaller number of hands) was 2 to 8 times too high; it is now fitted by street.

**`marginal` costs more than 1.1x on x86 CPUs now.** `../cpu_speed_2026-12-23` gave solves without bunching a faster river walk that solves with weights do not take. Against
it `marginal` is 1.35x on flops, 1.8x on turns, 2.2x on rivers per iteration; with that walk off it is 0.98-1.17x (`raw/exact_time_old_river_walk.csv`). On Apple silicon that
walk is off by default. Teaching the river walk the marginal weights (one factor a hand at each terminal) would bring it back; not done here.

## What it would take inside preflop solves

Not built; from reading the code.

- **Realization** (`nash` with `postflop: realization`): `realize::spots` already walks the tree with every seat's reach and keeps only the players in the pot. Keeping
  the folded ones too gives the right folds of that very solve, better than any chart. Then: the folded ranges in `Spot` and `FlopRequest`; `set_bunching` in
  `theta-postflop`'s `realize::solve_flop_evs_with`, for the solve and for its check-down (the table is their difference); each flop weighted by how likely it is with
  those folds; the folded ranges in the realization cache's key. Counting costs 0.1-0.25 s a flop with more than three folded players
  (`../bunching_default_2026-12-24`), for each end, flop and round.
- The Monte Carlo solver deals every seat, so its all-ins and check-downs have the effect already; only the flop solves lack it.
- **Leaf nets**: trained on flops without folded players, and their inputs do not hold the folds. They need new training data with folded ranges drawn from
  real lines, new inputs (the live hands' weights, or the folds' share per rank) and a new training run.

## Not done

- **Limped pots** at other depths and table sizes, and limped pots that were raised. The limit from which a pot counts as 3-bet (5bb a player) is a guess, not measured; `pot_type` overrides it.
- **3-way pots**: the charts' folds were not priced there, only the method's own error.
- **The CPU river walk** does not know the marginal weights (above): a decision for the owner of that walk.
- **Metal and CUDA**: no kernel of the merged tree has run on a real card. Both sides changed the subtree kernels (`gpu_subtree.rs`, `gpu_cubecl.rs`, `gpu/bounds.rs`): marginal bunching on trees with
  nodelocks and the seven-row permutation table is what to run first. The cost of `marginal` on Apple silicon has to be measured again if its river walk is turned on.
- Bunching inside preflop solves: only written down, above.
- The prices above were measured before main tied suit twins in solves with marginal weights (dbd9beeed) and were not run again: every strategy was read in the finest game there, so a
  solve that had gone wrong would have shown a large loss, and none did.

In HRC mode, bunching without a named method keeps `marginal` with the warning on narrow folds; it never switches to `exact` by itself.
