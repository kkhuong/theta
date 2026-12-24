# The app has what the API has (2026-12-24, branch theta-app-parity)

Asked for by the owner: every feature of the CLI and the API in the app, the less used ones in an Advanced section; bunching on by
default in postflop solves whatever the payouts. Base: `theta-bunching-default` 6701c16d2, main, and `theta-continuation-seating`
3597513b2 (reviewed; the payout form needs its seating).

**Merge order:** not before `theta-2way-bunching-baseline` and `theta-3way-icm-baseline`. The app now sends bunching with tournament
payouts by default, and main's answers for that from a flop or turn are off until those two are in.

## The list
`before.md`: 90 operations, 1,123 arguments of their own (nested ones included): 243 missing, 8 partly there. Kept true by
`crates/theta-server/tests/app_coverage.rs` and its table. What a line proves: a module of the app builds an argument of that name.
It does not prove that the value reaches the server; the tests below do, for the screens done here.

## Postflop, 2-way
Payout models, everyone's stacks by seat, the other tables, bounties; bunching that asks who folded; the Advanced section; "Solved with".
Pictures: `postflop_form_before.png`, `postflop_form_after.png`, `postflop_form_after_phone_dark.png` (the app has one light theme, also
on a dark system), `postflop_who_folded.png`.

| Check | Result |
|---|---|
| 16 payout models from the form against the same question written by hand as an API call (`tests/payouts.rs`, a river, bunching on) | the same game values, strategy and iterations, all 16 |
| Every pair of Advanced settings on a river, each alone on a turn: what the form lets through is solved; what it stops is refused by the solver; what it greys out is refused or changes nothing | holds for all |
| 12 settings of the tree and the algorithm, each alone on a turn | each changes the answer |
| Page test `parity` (jsdom), Chromium at 1440x900, 1280x800, 390x844 | pass, no runtime errors |

Older page tests that fail the same way, with the same numbers, on the base version: `postflop` 5 checks, `sims` 2, `sims-reports` 1,
`exploit` 5, `simspre` 2 (they look for texts that were renamed since).

## Postflop, 3-way
A page of its own (`#/multiway`): the 2-way form's parts for three or four players, every payout model the 3-way solver has, bunching,
Advanced, nodelocks, save and open; the result on the Sims screen; hand-over from a preflop line. `threeway_form.png`,
`threeway_result.png`.

| Check | Result |
|---|---|
| 9 spots from the form (chip EV, rake and cap, bunching, ICM, tournament ICM, progressive KO, satellite, FGS, a nodelock) against the same call by hand (`tests/multiway_form.rs`, a river) | the same EVs, gains, strategy and iterations |
| Every Advanced setting alone, on a river and a turn | taken; what is greyed out changes nothing |
| Who acts and the pot at every decision read: 3 and 4 players, uneven stacks with side pots, across a river card | the page and the solver agree |
| Page test `multiway`; a preflop solve in Chromium with an open and two calls, handed over | pass |

Limits of the solver, which the page says: no equity and no EV per action; under tournament payouts every iteration is run (the
accuracy target counts in chip EV only). It has no continuation model and no target-stack satellites.

**Schema gap:** `postflop_solve_multiway` takes settings its published schema does not name (algorithm, low_memory, compress,
isomorphism, spike_guard, spike_grace, mccfr_samples, round_to, evaluator, detail_depth, lines, hand_evs, check_every). The page has
the useful ones, but the coverage test cannot see them.

## Found on the way
The Sims screen wrote "bb" behind the EVs of a tournament solve, which are in prizes (2-way ICM: "2366.61bb" for 2,366.61 of the
prize money). Fixed.

## Not checked
A GPU (none on this machine; the device choice is sent and reported, and fell back to the CPU). A saved preflop solve or GTO Wizard
tree as the source of the folds. 2-way flops and turns under every payout model; a 3-way flop.
## Independent review of the 2-way screen (at b83d8764, branch theta-app-parity-review)
Fixed there:
1. The eight new page modules were not in the server's embedded file list (`http.rs`): an installed app answers 404 and Postflop does not open. Two server tests failed for it.
2. `500,300,200` without spaces was read as one number (one prize of 500,300,200). The same for stacks and bounties.
3. The 8-max charts kept the old depth when the pot or the effective stack changed: 20bb behind was solved with the 100bb folds.
4. Both players' stacks larger than the effective stack went through: an all-in then busts nobody. Now an error at the field.
5. The answer to "Who folded?" could name a seat that the table does not have: Solve then did nothing, without a word.
6. List / by seat: stacks were lost and bounties went to other players. FGS to ICM went back to the old list.
7. Other tables and bounties that FGS, the continuation model or a target stack do not use: now said.
8. Practice kept the last spot's payouts, positions and settings; My Hands dropped the note on what the form cannot hold.
9. An opened file set "Equal suits once" to Off for every later spot; its positions fell back to BB and BTN (also after a dead small blind).
10. Continuation offered 4 players in a pot (the solver takes 3); "Action taken there" stuck out of the pane.

## Independent review of the 3-way page (at e650e31f, same branch, e650e31f merged in)
Fixed there:
1. Its four modules were not in the embedded file list either: 404 in an installed app.
2. A nodelock "as solved" took each hand class's average over its suits: on Kh7h2h5s9d it moved the BB's EV from 5.74 to 5.67. Suits that play differently are now written combo by combo.
3. A file made by API or CLI opened with other settings than it was solved with: bets rounded to 0.01 instead of whole chips, and an all-in nobody had.
4. The charts' depth did not follow the pot and the stacks; chip EV to ICM took the table of an earlier spot over the players' stacks.
5. "EV from here on" is the EV since the first decision (a fold after a bet of 6.75 shows about -6.75), as on the 2-way page.
