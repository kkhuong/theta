# Bunching on by default for every way into a postflop solve (2026-12-24, branch theta-bunching-default-everywhere)

**This branch must not reach main before `theta-2way-bunching-baseline` and `theta-3way-icm-baseline` are both there.** It turns
bunching on for spots with tournament payouts too, and those solves are wrong without the two fixes: 2-way by up to 0.3 % of the pot's worth
with `marginal` (up to 40 % with `separable`), 3-way as described in `../3way_icm_baseline_2026-12-24`. The branch it builds on,
`theta-bunching-default`, has the same condition. Merged here so far: `theta-3way-icm-baseline` c3a4134f7. Not yet: the 2-way fix.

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

RESULTS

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

NOTDONE
