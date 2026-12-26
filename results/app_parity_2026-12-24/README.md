# The app has what the API has (2026-12-24, branch theta-app-parity)

Asked for by the owner: every feature of the CLI and the API in the app, the less used ones in an Advanced section; bunching on by
default in postflop solves whatever the payouts. Base: `theta-bunching-default` 6701c16d2, main, and `theta-continuation-seating`
3597513b2 (reviewed; the payout form needs its seating).

**Merge order:** not before `theta-2way-bunching-baseline` and `theta-3way-icm-baseline`. The app now sends bunching with tournament
payouts by default, and main's answers for that from a flop or turn are off until those two are in.

## The list
`before.md`: 90 operations, 1,123 arguments of their own (nested ones included): 243 missing, 8 partly there. `after.md`: of 1,160 names
(the merges and `load.runouts` added some), 970 are in the app, none is missing or partly there, 190 are left out with a reason each. Kept true by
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

Older page tests that looked for texts renamed since (`postflop`, `sims`, `sims-reports`, `exploit`, `simspre`, `w3-tournament`) are
repaired. CI did not show them because it loads the start page only (`scripts/app-smoke.sh`); every page runs in `integrate.sh`'s web tier
or with `APP_SMOKE_PAGES=all`. Proposed: that call as a CI step for changes under `web/app`.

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

## Preflop
All three setups (Quick MTT, Tournament, Cash) have the Advanced section; the Tournament form has satellites with bubble cash or a target
stack, and the continuation model as a choice; player models have the iterations of their first solve; "Solved with" says what a hand was solved with.
`preflop_advanced.png`, `preflop_payouts.png`, `preflop_setup_phone.png`.

| Check | Result |
|---|---|
| 11 payout models from the Tournament form against the same hand written by hand as an API call (`tests/preflop_settings.rs`, 3 players, exact engine) | the same EVs and strategy; all 11 also run on Monte Carlo |
| Every setting alone and every pair, on 6 hands (exact and Monte Carlo, push or fold and full trees, chip EV, ICM, a field) and with the flops valued | what the form lets through is solved; what it stops or greys out is refused or changes nothing |
| 12 settings alone | each changes the answer |
| Page test `preflop-advanced`; `w1-mc`, `w1-pushfold`, `tourney`, `w3-cash`, `w3-mtt`, `preflop` | pass |

`load` got `runouts` (boards per showdown): without it a hand solved with another number went on with 8 when it was sampled further.
A blank "Max bet", "Bet steps" or "Smallest bet" in the Cash form was sent as a cap of 0, which the solver refuses; blank is now no cap.

The settings of the exact flop solves were measured once (a flop solve takes half a minute of a core, so the test only checks that the hand
is taken): 2 players, 6bb, one flop. Of 14, 11 change the EVs alone; `max_spots`, `target_pct` and `three_way` do not on that hand (it has
one 2-way pot, 20 iterations end before the target, and there is no third player).
## Flop reports
Advanced (a player model with trust, the raise against a lead, device, solve again, Best size's player and sizes) and Patterns, a screen
for `postflop_patterns`. `report_patterns.png`, `report_advanced_phone.png`.

| Check | Result |
|---|---|
| Every setting from the dialog against the arguments written by hand, solved on 3 flops of a small spot (`tests/report_settings.rs`) | taken; model, player, trust and lead raise change the report; device and "solve again" do not; "last raiser" is only checked for being taken |
| Best size with own sizes for IP; patterns at the flop, turn and river level | solved |
| Page tests `report-advanced` (new), `report` | pass |

## The other pages
Advanced in Auto sizes, My hands, Play, Play as model and the VAULT dialog; bonuses on actions; Settings > This computer; "Solve further"
for 3-way spots; the last single fields. `settings_this_computer_phone.png`.

| Check | Result |
|---|---|
| Every setting as the page sends it, taken by the server (`tests/page_settings.rs`) | all taken; the ones of My hands and the bonus are also seen to change the answer, for the others only that they are taken |
| VAULT settings | only checked up to the missing database: no VAULT database here |
| Page tests `page-settings` (new), `autosizing`, `play`, `w5-shell`, `w5-myhands`, `models`, `w4-tools`, `hands` | pass (`hands` takes 200 s here and runs out of time when the machine is busy, on the base version too) |

## After the review
Merged: the review's fixes (`theta-app-parity-review` 987e70c0) and the one bunching section of `theta-bunching-default-everywhere`
4b304302. Its open list:

| Item | Now |
|---|---|
| A. Bets rounded to whole big blinds | every form in bb sends `chip_unit` 0.01 (the owner's decision); an opened spot keeps its own unit, or the server's rule shown as a blank field |
| B. Charts of the wrong table size | the charts are the table's (6 seats: 6-handed) |
| C. The line named the asked depth | it names the chart used (23bb: the 25bb chart) |
| D. Exact bunching on a flop | can be chosen; the tooltip says it is many times slower there |
| E. Errors of the solver at their field | not done: `theta-clear-errors` gives the server's errors a field and a sentence, and marks the field; every field here has the API's name |
| F. A progressive KO with a player with nothing behind | their bounty is counted |
| G. A range that is a file | left blank and said; Solve asks for it |
| H. Cut off at 1100 px | seat table and search field narrower |
| Labels | as proposed |
| Coverage test | fails for a new value of a choice too; `settle` and the rake are listed one by one; the reason for `check_every` corrected |

The continuation model gets nothing new (the owner's decision, 2026-12-24): its numbers have no fields on the preflop form.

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

## Independent review of the preflop, report and smaller screens (at 9c4c4ebf, branch theta-app-parity-review-2)
Fixed there:
1. A saved ICM spot after a dead small blind, without the button in the pot (CO against BB), opened as BTN against BB and was solved with the button's stack: IP's value 34.36 as solved, 28.76 solved again. On the 3-way page such a spot could not be solved again. A regression of the merge.
2. Auto sizes solved satellite, FGS and continuation spots as chip EV without a word (ICM was refused).
3. Preflop: a look at FGS or Continuation, or a target stack typed and cleared, set players left to the table for good (120 to 9), so ICM went on without the field. It comes back now.
4. Nine players and a dead small blind: the solver refused the seats ("seats.players: 2 to 8").
5. The Continuation button stood 37 px outside the preflop pane at 1440 px; "Stack before the flop" outside the postflop pane at 1100 px.
6. The page test of Auto sizes read the page before the run had started.

## Found by the whole suite and fixed
1. A limped pot without the BB in it could not be solved with the default bunching ("the 10bb table has no 'first BB'"), 2-way or 3-way. Nobody folds the BB to a limp, so its cards stay random now, and the form's line says so.
2. A 3-way file that asked for exact or separable bunching opened without a word. The 3-way solver always counts it as marginal: the page says it when the file is opened.

The review's open points, done after it:

| point | now |
|---|---|
| Limped pot without the BB | solves; the BB's cards stay random (above) |
| Auto sizes left the Postflop form's Advanced settings out without a word | the page names the ones it does not use |
| A report's player model stayed for every later spot | it goes when the positions change |
| My Hands: "22" as a flop range is 22% | the help line says so |
| 25 of 28 settings "Not used" on a push/fold hand | where most of a form's settings have no effect, one button shows them |
| Auto sizes page test: 28.7% against 28.6% | the two screens round a 28.65 differently; the test allows 0.1 |
| Bounties like 212.5 cut at 1100 px | the column is wider |

In HRC mode a 3-way solve with bunching but no named method opened again without bunching, so its values changed (found by the whole suite after the merge of the exact-by-itself rule). A solved spot keeps its bunching now, in both modes. In HRC mode narrow folds give the warning and are not solved exactly by themselves.
