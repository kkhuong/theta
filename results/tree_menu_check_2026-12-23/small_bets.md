# Very small flop bets on monotone flops: 1.1bb and b15 (2026-12-23)

Follow-up to README.md. Program `tree_menu` (release build), drivers `run_small_bet.sh`, `run_b15.sh`; raw lines in
`raw/small_bet/`, `raw/b15/`; print them with `node show.mjs FILE`. ChipEV, **no ante**, no rake, `tree_study` ranges. Turn and
river b75 + all-in, flop raise 60 % + all-in, cap 2. Flop bets below 1bb are left out of every menu.

## 1.1bb: BTN vs BB single-raised pots (the BB may not lead with a size, so only the BTN's size varies)

BTN after the BB checks, free choice of 1.1bb / b33 / b75 / all-in, % of the time:

| flop | depth | 1.1bb | b33 | b75 | check | accuracy (% pot) |
|---|---|---|---|---|---|---|
| Kh7h2h | 40bb | 53.5 | 14.7 | 0.0 | 31.8 | 0.05 |
| Kh7h2h | 100bb | 54.0 | 28.3 | 0.8 | 17.0 | 0.1 |
| Qh8h5h | 40bb | 4.2 | 57.8 | 0.1 | 37.9 | 0.05 |
| Ah8h3h | 40bb | 4.1 | 46.9 | 0.2 | 48.9 | 0.05 |
| 7h6h5h | 40bb | 1.4 | 45.3 | 0.0 | 53.3 | 0.05 |
| Kh7d2c (contrast) | 40bb | 45.4 | 53.8 | 0.3 | 0.5 | 0.1 |

BTN's EV with one flop size only, % of the pot (40bb, 4.9bb pot, 0.05 % accuracy):

| flop | 1.1bb only | b33 only | b75 only |
|---|---|---|---|
| Kh7h2h | 61.35 | 61.24 | 60.81 |
| Qh8h5h | 60.39 | 60.59 | 59.93 |
| Ah8h3h | 61.65 | 61.80 | not run |
| 7h6h5h | 54.25 | 54.48 | not run |

BB's folds, % of the time, by flush cards held (none / one; two never folds), free-choice tree, 40bb: Kh7h2h vs 1.1bb 48 / 0,
vs b33 56 / 0, vs b75 70 / 27; Ah8h3h 46 / 0, 53 / 0, 70 / 23; 7h6h5h 24 / 0, 37 / 2, 68 / 12.

## b15 (and 1.1bb): 60bb 3-bet pots, BB 3-bettor first to act (18.5bb pot)

BB's flop action with RICH + b15 (0.1 %), and BB's EV in % of the pot per flop menu:

| flop | b15 | b25-b33 | b50+ | check | EV RICH + b15 | b15 only | b15 + b33 | 1.1bb + b15 + b33 + b75 |
|---|---|---|---|---|---|---|---|---|
| 7h6h5h | 66.5 | 25.2 | 0.1 | 8.1 | 52.33 | 52.87 | 52.96 | 52.96 |
| Ah9h4h | 46.4 | 14.7 | 10.4 | 28.6 | 53.63 | 53.66 | 53.88 | 53.87 |
| Kh7h2h | 34.3 | 25.3 | 17.0 | 23.5 | 54.73 | 54.66 | 54.97 | 54.97 |
| QhJh9h | 0.6 | 27.8 | 43.3 | 28.3 | 52.33 | 51.42 | 52.23 | 52.16 |

RICH without b15 on Kh7h2h: 54.75. The small menus also have a one-size turn and river, so their difference from RICH is
not the flop size alone. Times in the raw lines are noisy (runs shared the machine).
