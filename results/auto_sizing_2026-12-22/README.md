# postflop_auto_sizing examples, 2026-12-22

Two demonstration runs of `postflop_auto_sizing` (branch theta-auto-sizing). The ranges are illustrative, made by hand:
they are NOT GTO Wizard ranges. Chip EV, 100bb, 8-max-style preflop, BB ante 1bb paid from the BB's stack (dead money,
in the pot). Units are bb.

| run | preflop | pot | eff. stack | board | preset |
|---|---|---|---|---|---|
| `btn_bb_srp_*` | BTN opens to 2.5, SB folds, BB calls | 6.5 (2.5 + 2.5 + SB 0.5 + ante 1) | 96.5 | Ks7d2c | `gtow_mtt8_100`, `srp` |
| `btn_bb_3bp_*` | BTN opens 2.5, BB 3-bets to 11, BTN calls | 23.5 (11 + 11 + SB 0.5 + ante 1) | 88 | Ks7d2c | `gtow_mtt8_100`, `3bp` |

The flop sizes are chosen; the turn and river keep small fixed menus so each rich flop tree fits this 18 GB Mac:
- 3-bet pot: turn b75 + all-in, river b75 + all-in, all-in raises, cap 3.
- SRP: turn b66, river b75, no turn or river raises, cap 2. The first try (turn and river b75 + all-in, cap 3) needed
  9.7 GB; the second (turn b66 + all-in, cap 2) 4.4 GB.

Settings for both: accuracy 1 % of the pot, at most 600 iterations, 3 threads, CPU (fast-test build, no GPU feature),
max 2 bet sizes and 1 raise size per slot (all-in always kept beside them), 2 rounds. `*_request.json` is the exact
call, `*_result.json` the output, and `autosz-*.err` the time and peak memory (`/usr/bin/time -l`).

## 3-bet pot (BB is the 3-bettor, OOP)

| slot | menu | kept (use in the simplified solve) |
|---|---|---|
| flop OOP bet (c-bet) | b10 b25 b50 b75 b100 b150 + all-in | b75 (52 %), b25 (48 %), all-in (0 %) |
| flop OOP raise (vs IP's stab) | r33 r55 r83 r120 + all-in | r33, all-in |
| flop IP bet (after OOP checks) | b10 b25 b50 b75 b100 b150 + all-in | b50, b25, all-in (IP bets rarely: 2.5 %) |
| flop IP raise (vs the c-bet) | r33 r55 r83 r120 + all-in | r33 (2 %), all-in |

- EV lost vs the rich tree: the 3-bettor loses 0.09bb (0.37 % of the pot). That is inside the two solves'
  exploitability (0.81 % rich, 0.83 % simplified).
- Nodes: rich 2.03 M, simplified 0.92 M.
- Time: the rich solve took 288 s, the simplified one 74 s; the whole run took 698 s at 1.27 GB peak.

## SRP

Not run to the end. The slimmed run (turn b66, river b75, cap 2) was stopped after 23 minutes at 2.3 GB to give the
build slot to another branch. Rerun it with:
`theta --json call postflop_auto_sizing "$(cat btn_bb_srp_request.json)"`.
