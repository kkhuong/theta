# Bunching on by default for every way into a postflop solve (2026-12-24, branch theta-bunching-default-everywhere)

**This work needs `theta-2way-bunching-baseline` and `theta-3way-icm-baseline`** (both on main since 2026-12-24). It turns
bunching on for spots with tournament payouts too, and those solves are wrong without the two fixes: 2-way by up to 0.3 % of the pot's worth
with `marginal` (up to 40 % with `separable`), 3-way as described in `../3way_icm_baseline_2026-12-24`. The branch it builds on,
`theta-bunching-default`, has the same condition.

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
| App, 3-way | there is no 3-way page | the same; `foldArgs` and `bunchingLabel` (`postflopform.js`) are ready for one |
| Nodelock re-solves, ladders, saved spots, fast packs | the solve's weights | the same (tests: re-solve, save and load, the pack's cache entry) |
| Play | no bunching | right: always two players, nobody folded (docs/reference/play.md) |
| Pio's algorithms, `theta-upi`, HRC mode | off, said | the same |
| Flops inside preflop solves | off | off: "What it would take" below |

Off by the user's choice stays off everywhere: asked, saved, opened again, re-solved.

## The rule (`spots/bunching.rs`, `Line` and `from_seats`)

One rule for the API, the reports, the app and My Hands. The charts (GTO Wizard, 8-max, chip EV, equal stacks, BB ante 1bb) know two things: what a seat folds
when folded to, and what it folds facing one open. So a folded seat gets

- before the first raiser, or in a limped pot: its folds when folded to;
- behind the first raiser: its folds facing that open;
- behind a 3-bettor, or after putting chips in: nothing. Its cards stay random and the answer names it (`left_out`).

2 to 9 players, counted back from the BB; U9 uses U8's charts. The depth is the stack behind plus an even share of the pot. A pot of up to 2bb a player
counts as limped, from 5bb a player as 3-bet, unless `pot_type` says otherwise.

## How good are the folds?

Measured with `theta-api/examples/bunching_folds_check.rs`: a preflop game solved by Theta gives the right folds of a line; the flop is solved with
each way of guessing them, and every answer is read in the finest game (`separable`, 4 million deals, the right folds). The table of all its spots was not kept; the case that changed the rule was:

### Limped pots

LJ limps, the BB checks, Kh7d2c, 25bb, chip EV; what perfect opponents gain, % of the pot, the mean of the two players:

| Folds given to the solve | Lost |
|---|---|
| none (no bunching) | 0.61 % |
| the charts' folds of an unopened pot, for the seats behind the limper (the first version) | 0.76 % |
| the charts' folds facing the limper's open (**now**) | 0.33 % |
| the right folds, of that very preflop solve | 0.28 % |

The charts have no limped pots, so the seats behind a limper fold as they do to its open.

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

**What Theta does**: over 0.5 % for each pair of players in the pot (1.5 % 3-way) the answer, the text, reports, My Hands and the app say that the cheap method can be off by about that much,
and that the exploitability is against the approximate model. The method is settled before the estimate, which counts its time, its weights and its tables. With the folds Theta gives by itself this never happened; it takes folds typed by hand or read from a file. One
place decides (`ON_NARROW` in `spots/bunching.rs`): set to `Exact` (the owner's choice, on), 2-way turns and rivers over the limit are solved with `exact` and flops and 3-way pots still warn.
On a flop with folded ranges typed by hand the limit is 0.2 % (`NARROW_SHARE_TYPED_FLOP`): of 50 random typed spots between 0.2 and 0.5 % some were off by up to 1.17 % of the pot (EV) and hid a gain
of up to 1.24 %. With the charts' folds marginal was within 0.06 % of the pot of exact on flops (both from the independent reading of this branch).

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

- Flops inside preflop solves (above).
- A flop, or a 3-way pot, with folds too narrow for `marginal` keeps it and warns: exact is too slow from a flop, and there is none for three players.
- A spot whose file names `marginal` opens in the app's form as "On (fast)", which leaves narrow turns and rivers to the program; the form has no setting for "marginal and nothing else".
- The charts are 8-max chip EV with equal stacks: with other antes, stacks or a tournament the folds are those of the nearest chart.
