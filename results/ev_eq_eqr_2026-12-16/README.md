# EV, EQ and EQR in the app (2026-12-16, slot a)

Kevin's request: show EV, EQ and EQR the way GTO Wizard users expect, computed by the server (theta-postflop,
theta-preflop) and only displayed by the app.

## Definitions (as implemented)

- **EQ:** a hand's raw equity against the opponent's range at the node, weighted by the opponent's reach there, with
  card removal: its share of the pot if the rest of the board is dealt with no more betting. Postflop it is theta's
  existing `calc_eq_node` equity (`theta_cards::equity::equity_vs`, every runout enumerated); preflop the exact
  two-way table (heads-up) or three-way table (two opponents) against the opponents' ranges at the decision.
- **EV:** theta's existing per-hand EV, unchanged: Pio's `calc_ev` convention, the chips the hand ends with from the
  pot minus every chip it puts in from the root of the spot. It is **not** the share of the current pot once a player
  has put chips in since the root: then theta's EV = pot share − $I$ ($I$ = the player's chips since the root).
  GTO Wizard's EV is the pot share. At the root, and for a player who has put nothing in since, they agree.
- **EQR:** $\mathrm{EQR} = \dfrac{\mathrm{EV} + I}{\mathrm{EQ} \times \mathrm{pot}}$, pot = everything in the middle at
  the node. `null` where EQ is 0 or the hand cannot reach the node. Range and class values: EV, EQ averaged with
  weights reach x matchups; the range's EQR is its pot-share EV over (its EQ x pot) (bluffs with no equity that win
  the pot raise it; it is not the plain mean of the hands' EQRs).
  Worked example: pot 10, 40% EQ (fair share 4), pot-share EV 3.2: EQR $= 3.2/4 = 80\%$. After that player bets 5
  into 10, the node's pot is 15 and theta's EV is the pot share − 5; EQR adds the 5 back.
- **Under ICM / bounties (postflop):** EV in payout units (unchanged) and, beside it, the **chip EV** of the same
  strategies (`chip_ev`, chips = bb); EQR is taken from that chip EV (`eqr_note` says so).
- **Preflop:** the pot-share EV is the EV against folding mixed by the strategy (under chip EV folding keeps the
  stack behind). So EQR needs chip EV and a decision whose first action is a fold; under ICM / FGS / satellites
  `eqr` is `null` with a `note` (there is no chip EV of the same strategies). EQ against three or more opponents is
  not computed (`note`).

## Where it shows

| View | What |
|---|---|
| Postflop hand panel (hover / pin a class) | the class's EQ and EQR for the player to act (and chip EV under ICM); next line: the other player's EV, EQ, EQR with the same class |
| Postflop grid display menu | **EQR** heat (diverging around 100%, 0% to 200%) beside EV and Equity |
| Postflop per-combo table | EQ, EV, EQR columns (Chip EV under ICM), sortable, in the CSV |
| Postflop "Ranges here" | each range's EV · EQ · EQR (ICM: EV $ (chip EV bb) · EQ · EQR) |
| Best response / Why grids | the hand panel keeps each class's EQ / EQR |
| Study this node, Summary | EV and EQR rows for both players |
| Flop report table | OOP EQR and IP EQR at the root (sortable, CSV) |
| Preflop node header, hand panel, grid | the range's EQ · EQR, each class's EQ / EQR, the EQR display |
| Help | topic "EV, EQ and EQR" (formula, worked example, ICM and preflop rules), linked from the postflop page |

## API fields added (additive; nothing else changed)

`postflop_node` (and every op that returns its report: `postflop_solve`'s root, locks, exploit, study, models):
each player's `values` {`ev`, `eq`, `eqr`, under a payout model `chip_ev`}; at a decision each `grid` cell's `eqr`
(and `chip_ev`); with `hands: true` each hand's `eqr` (and `chip_ev`), each player's `hand_eqr` (1326),
`hand_chip_ev` (payout model) and `class_values` (per class of both players: `combos`, `ev`, `eq`, `eqr`, `chip_ev`);
`eqr_note` under a payout model; one more text line (EQR of both ranges). `postflop_report` rows: `oop.eqr`,
`ip.eqr`. `nash` / `load`: `detail` takes `"eq"` (per preflop decision an `eq` object: `opponents`, `pot`, `eq`,
`eqr`, `range` {eq, ev, eqr}, `note`); the app asks for it.

Known inconsistency left alone (existing numbers must not move): the older range-level `players.*.ev` /
`players.*.equity` of `postflop_node` weight hands by reach² x matchups wherever the reach is not 0/1, i.e. at nodes
after the root (`equity` always, `ev` under chip EV: the weight rows of `calc_ev` / `calc_eq_node` already hold the
reach and are multiplied by it again), and the grid cells' `ev` / `equity` by reach alone. On a heads-up river the
two ranges' EVs at any node must add up to the starting pot (theta's EV counts every chip put in since the root as
spent). Golden `postflop_solve_node` (pot 20): after OOP bets 10 and IP shoves, old `ev` −1.721 + 28.036 = 26.32,
new `values.ev` −2.879 + 22.879 = 20.00; after OOP checks, old 8.396 + 11.267 = 19.66, new 8.733 + 11.267 = 20.00.
Fixing the old fields would move existing numbers (goldens), so it is left for Kevin to decide. The new `values` use reach x matchups (at the root its EV is the game value,
tested). The app's "Ranges here" now shows `values`.

## Code

- `crates/theta-postflop/src/eqr.rs`: `eqr`, `hand_eqr`, `values` (the postflop definitions; unit tests).
- `crates/theta-preflop/src/eqr.rs`: `node_eq` (preflop EQ against one or two ranges with the exact tables, pot-share
  EV, EQR; unit tests against `preflop::class_equities` and `rangetools::class_equity`); `spot::class_reach`.
- `crates/theta-api/src/postflop.rs` (`player_view`, `node_report`, `node_text`), `src/nash/detail.rs` (`eq`),
  `crates/theta-study/src/postflop.rs` (report rows).
- App: `postflop.js`, `rangeviewer.js` (EQ / EQR line, the other player's line, EQR display), `study.js`, `report.js`,
  `preflop.js`, `solve.js` (asks `detail: [..., "eq"]`), `help.js`, `app.css` (`.hd-eq` only).

## Tests

- `crates/theta-api/tests/eq_eqr.rs`: EQ of every hand of both players against brute-force enumeration (wins 1,
  ties 1/2, every river card, card removal) at a river root, after a check and after a bet, and at a turn root and
  after a bet, plus the ranges' EQ (reach x matchups); EQR's definition per hand / class / range at four nodes
  including after a bet and a raise; the root range EV equals the game value; a hand-built river (AA against air,
  OOP bets the pot, IP folds) where OOP's EQR is exactly 100% and IP's is blank; ICM: EQR from chip EV; preflop:
  HU push/fold EQ equals the two-way table against the other player's reach at both decisions and EQR equals the EV
  vs fold mixed by the strategy over (EQ x pot) for every class; 3-handed EQ equals the three-way table, and under
  ICM EQR is null with its note.
- Goldens (below), the jsdom smoke (below).

## Goldens

Updated deliberately (new fields only): `gui_misc_args`, `models_postflop`, `postflop_exploit_trust_why`,
`postflop_locks`, `postflop_report`, `postflop_report_queue`, `postflop_save_load`, `postflop_solve_node`,
`postflop_study_quiz_categories`, `postflop_turn_cards`, `postflop_upi`. Proof that no existing number moved: the
whole `golden_api` suite was run on the new code with the new keys (`values` with an `eqr`, `eqr`, `chip_ev`,
`class_values`, `hand_eqr`, `hand_chip_ev`, `eqr_note`) and the new text line stripped before normalising
(a temporary patch, not committed): every case matched the old recordings, except two cases where the strip itself
removed lines from texts that are not postflop node texts (`saved_hand_histories`, `tracker_import`; both pass
unchanged without the strip). Also re-recorded: `golden_formats` pins `cfr.read.load` and `cfr.read.nodes`
(digests of `postflop_load` / `postflop_node` replies; with the same keys stripped the old pins match, checked with
a temporary patch), `golden_cli` `ops_json` (the `detail` schema now lists `eq`), `postflop_solve` (the EQR text
line) and `postflop_solve_json` (only added lines), and `docs/operations.md` (generated). New case: `nash_eq_eqr` (the `detail: ["eq"]` call shape: HU push/fold chip EV with
the GUI's view arguments, 3-handed chip EV, 3-handed ICM, a small Monte Carlo tree).

## Timings

`postflop_node` over HTTP, release builds, A/B in one window (`nodetime_ab.mjs`: the same flop spot solved on both
servers, calls alternating, which side goes first alternating, medians of 40): base = main at c480a92 (before), new =
this branch on b11efb0. Spot: Kh7d2c SRP-like ranges, pot 5.5, stack 97.5, flop b33 / turn b75 / river b75, no
raises, 150 iterations, 4 threads; nodes: the flop root, a turn decision (x, x, 5s), a river decision (x, x, 5s, x,
x, 9h). The machine was shared and loaded (load average 25-40 on 11 cores), so single-digit % differences are noise.

| Node | hands | chip EV base | chip EV new | ICM base | ICM new |
|---|---|---|---|---|---|
| flop root | no | 431 ms | 437 ms (+1%) | 402 ms | 566 ms (+41%) |
| flop root | yes | 525 ms | 559 ms (+7%) | 533 ms | 693 ms (+30%) |
| turn | no | 31.6 ms | 30.6 ms (−3%) | 33.9 ms | 59.7 ms (+76%) |
| turn | yes | 33.5 ms | 31.8 ms (−5%) | 30.9 ms | 45.7 ms (+48%) |
| river | no | 19.0 ms | 19.8 ms (+4%) | 10.3 ms | 12.1 ms (+18%) |
| river | yes | 15.7 ms | 18.2 ms (+15%) | 11.5 ms | 13.8 ms (+20%) |

Chip EV: no cost beyond noise (EQ was already computed per view; EQR and the class values are arithmetic over the
1326 rows; a first version scanned the 1326 hands once per class and cost about 2 ms on the river; now one pass).
Under ICM each view also walks the tree once per player for the chip EV that EQR needs (the payout EV walk was
already there): about +150 ms at a flop root, +15-25 ms on the turn. Solves are untouched (everything is computed
when a node is read). Preflop `detail: ["eq"]` (all nodes of a 3-handed push/fold tree, two-way and three-way
tables) ran in 0.4 s for the whole call in a fast-test build.

## Gates (2026-12-17)

Full suite (nextest, fast-test, 1137 tests): all pass after the golden re-records above, except `theta-cli::tune
quick_profile_within_budget...`, which took 123 s against its budget while the machine's load average was 70-87 and
passed alone afterwards (72.6 s); doctests pass; `scripts/slot.sh verify a` clean; theta-check river_polar /
river_srp / turn_srp PASS; check-docs passes; check-arch: the same report as main (b11efb0).

## Screens

Headless Chrome over the DevTools protocol (`shots.mjs`) against the release server, 1440 px, dark theme (the
app's current default here), in `shots/`:

- `postflop_river_strategy_panel.png`: river Ks9d5c2h2d, OOP checked, IP to act, AA pinned: the hand panel's
  "EQ 94.6% · EQR 135%" and the other player's line "OOP AA · EV +27.39 bb · EQ 94.1% · EQR 146%"; "Ranges here":
  "EV 8.71 bb · EQ 48.6% · EQR 90%" under the OOP range.
- `postflop_river_eqr_display.png`: the grid in the EQR display: value hands teal above 100% (AA 135%, KK 151%,
  22 159%), bluff catchers near 100%, JTs / JTo orange (96%).
- `postflop_river_combo_table.png`: the per-combo table with EQ, EV, EQR columns sorted by EV, and the Study
  summary's new EV and EQR rows (OOP 90%, IP 110%).
- `postflop_river_icm.png`: the same spot under ICM (50/30/20, a 30bb third stack): AA "EV +37.99 $", "chip EV
  +24.34 bb · EQ 94.1% · EQR 129%"; the OOP range "EV 34.93 $ (chip EV 10.07 bb) · EQ 52.8% · EQR 95%".
- `preflop_hu_pushfold.png`: heads-up 10bb push/fold, chip EV: the header "EQ 50.0% · EQR 61%" and AA's
  "EQ 85.2% · EQR 272%" (EV +3.48 bb against folding over 85.2% of a 1.5bb pot: a jam wins far more than the pot it
  starts with).

Smoke (jsdom, `results/gui_merge_2026-12-16/smoke`): `postflop` (20 checks: the EQ / EV / EQR columns and numbers,
both ranges' EV · EQ · EQR, the hand panel and the other player's line on QQ, the EQR display, the help link, an ICM
river with EV $ / Chip EV / EQR columns and chip EV in the range line), `report` (OOP / IP EQR columns with numbers),
`w1-pushfold` (3-handed ICM: "EQ x% · EQR –" in the header), `preflop`, `exploit`: all pass.
