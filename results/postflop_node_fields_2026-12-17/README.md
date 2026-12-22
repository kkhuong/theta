# postflop_node: players.*.ev / players.*.equity counted the reach twice (2026-12-17, slot a)

Branch `theta-small-fixes`. Only reported fields change: strategies, exploitability and every other field of
`postflop_node` (`values`, `class_values`, `hand_*`, `eqr_pot`, the action EVs) are unchanged.

## What was double counted

`players.<who>.ev` and `players.<who>.equity` (the range's EV and equity, also printed in the node text, and the
"before / after" of a lock in `postflop_lock`) were the mean of the hands' EV / equity weighted by
`range[i] * m[i]`, where `m` is the weight row of the engine's reader (`calc_ev` / `calc_eq_node`: already reach x
matchups). So the reach entered twice (squared): a range whose hands arrive with different reach (after any action,
or a range with weights such as `JJ:0.5`) got the wrong mean, the more mixed the strategy the further off. At the root
of a solve with whole-weight ranges the reach is the same everywhere, so the two agree there. Under a payout model
(ICM, bounties) the row is relative to the reach (`w / r`) and the product was right.

The newer `players.<who>.values.ev` / `.eq` (theta_postflop::eqr, behind EQR) always weighted by reach x matchups
once. The old fields now are those same numbers (`range_values.ev` / `.eq` in `player_view`); no chips were
double counted, the reach was. Meaning of the fields is unchanged: theta's EV (the chips the range ends with from the
pot, minus every chip it put in since the root of the spot; the pot-share EV is that plus `invested`, used by EQR) and
raw equity. The web app reads `values` and the per-class values only, so it already showed the right numbers;
nothing in `theta-server/web` reads `players.*.ev` / `players.*.equity`.

## Before / after

Spot: river, board Ks9d5c2h2d, pot 20, stack 40, OOP `AA-22,AK-A8,KQ-K9,QJ,JT,T9s,98s`, IP
`AA-22,AK-A8,KQ-KT,QJ,JT,T9s,87s`, bets river `50,100`, raise `100`, accuracy 0.2, 400 iterations, 2 threads
(fast-test build). **Ante structure: none** (a postflop spot given by its pot and stack; the pot has no ante in it
to separate; no rake). With no rake the two ranges' EVs must add up to the 20 of the starting pot.

| Node | Player | old ev | new ev | old equity | new equity |
|---|---|---|---|---|---|
| after `check` | OOP | 8.3963 | 8.7334 | 0.47955 | 0.48547 |
| | IP | 11.2666 | 11.2666 | 0.51453 | 0.51453 |
| | sum | 19.663 | 20.000 | | |
| after `bet 50` (IP to act) | OOP (the bettor, 10 in) | 14.5244 | 13.1403 | 0.67941 | 0.62256 |
| | IP | 6.8597 | 6.8597 | 0.37744 | 0.37744 |
| | sum | 21.384 | 20.000 | | |
| after `check, bet 50` (OOP to act) | OOP | 5.1025 | 5.7665 | 0.35396 | 0.36699 |
| | IP (the bettor) | 14.4876 | 14.2335 | 0.66136 | 0.63301 |
| | sum | 19.590 | 20.000 | | |

(Root: unchanged, 10.1179 / 9.8821, equity 0.52758 / 0.47242. The player to act at a node had the correct number
already when his own reach was uniform; the player whose reach was cut by his earlier actions did not.)

## Hand-checkable spot (test `range_ev_and_equity_weight_reach_once`)

River, board AsKd7c4h2s, pot 10, no betting (a check-down), OOP `AA,JJ:0.5` (3 combos win, 6 combos at reach 0.5
lose), IP `QQ`. Every combo faces the same 6 QQ, so OOP's EQ is the weighted share of winning combos 3 / (3 + 3) = 0.5
and EV 5 (half the pot of 10); IP 5 and 0.5. The old code gave OOP 3 / 4.5: EQ 2/3, EV 6.667 (the test fails on
the old code with exactly that). The second test (`old_fields_equal_values_at_every_node`) checks the fields equal
`values` and the EVs add up to the pot at five nodes of the spot above.

## Goldens re-recorded (the owner approved the fix)

Only the reported `players.*.ev` / `players.*.equity` and what is read from them changed: `golden_api` (`postflop_solve_node`,
`postflop_locks`, `postflop_report`, `postflop_save_load`, `postflop_turn_cards`, `postflop_exploit_trust_why`,
`models_postflop`: the node fields, the node text line, the lock before / after EV, and the turn-card and report rows that
average them), `golden_formats` (`cfr.read.load` / `cfr.read.nodes`, `files/model_v2.json`) and `golden_cli`
(`postflop_solve_json`). No strategy, exploitability, action EV, `values`, `class_values`, `hand_*` or `eqr_pot` value
changed. The old fields' position in the JSON object is kept.
