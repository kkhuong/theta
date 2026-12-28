# Player models (stream W27 "models", 2026-12-15)

> Made with the scaled fit, the only one until 2026-12-28. The default since then lets the hands that lose least by it fold first; bets are still scaled (docs/reference/models.md, results/model_fit_ev_2026-12-28); `fit: "scale"` gives these numbers again.

GTOpen-style player models for theta (github.com/MatthewPDingle/GTOpen, Apache-2.0; docs/using_gtopen.md,
docs/model_evidence.md, docs/player_types.md, docs/technical_reference.md read for behaviour only; theta's own code).
Reference: [docs/reference/models.md](../../docs/reference/models.md). Task guide: docs/USAGE.md §19.

Every number below was produced by `run.sh` in this folder (release build in `target-models`, `THETA_CACHE=off`,
2026-12-15, M3 Pro); the JSON outputs sit next to it. Chip EV everywhere, no rake.

## What was built

| Item | Operation / place | Tests |
|---|---|---|
| Profiles: create, edit, copy, delete, list, presets (station, nit, maniac, reg), evidence per number | `model_list`, `model_get`, `model_save`, `model_copy`, `model_delete`; `theta models list\|show\|copy\|delete\|save` | `models::tests::create_edit_copy_delete`, `presets_are_valid` |
| A model from VAULT (read-only), one player or the population, filters | `model_from_vault`; `theta models vault` | `vault_model_matches_a_direct_count` |
| Models on preflop seats (locked reads, least-EV-loss fill, equilibrium fallback) | `nash` `models` | `models_lock_the_seat_and_hit_the_numbers`, `classify_spots` |
| Preflop trust the read (restricted Nash response) + sweep | `nash` `models.trust`, `preflop_trust`; theta-core `nash::rnr` | core and API `trust_one_is_the_locked_solve_and_zero_the_unlocked`, `readout_orders_the_levels`, `sweep_trades_exploit_for_safety` |
| Play as model (every decision of a postflop player) | `postflop_play_as_model`; `postflop_locks` `model`; `postflop_trust` reads it; theta-postflop `solver::model_lock` | `play_as_model_locks_and_trust_reads_it`, `fit_hits_the_numbers`, `kinds_of_decisions` |
| Report against a player model | `postflop_report` `villain_model` | `report_against_a_player_model` |
| GUI | Models page (`O`), Preflop "Player models" section + side panel box with trust / Sweep, Postflop "Play as model" box, model chip first in the locks bar opening trust the read | by eye (no browser here) |

## Anchors (tests)

- theta-core `nash::rnr` (heads-up 6bb, ante 0.1bb each (`regular`, from the stack), SB can complete, 200
  iterations): trust 1 equals the locked solve and trust 0 the unlocked solve, every strategy of every decision equal
  to the last bit with Fictitious Play; EVs within 2 % of a pot with CFR+ (whose early random updates share one
  generator with the free type).
- theta-api `models::preflop` (heads-up 20bb, BB ante 1bb posted by the big blind before the blind, from the stack;
  tree 2.5bb opens, all-in re-raises, flats allowed; 300 iterations): `nash` with the SB model locked and with trust 1
  give identical strategies and EVs; trust 0 and no model give identical strategies and EVs.
- Postflop (river below, 400 iterations): `postflop_trust` at 1 against a play-as-model lock gives the locked solve's
  OOP value within 0.05 chips.
- VAULT: the population's first-in decisions on the button (2,438) and its folds facing exactly one flop bet, counted by
  SQL on VAULT's `actions` table, equal the model's counts and shares (|Δ| < 0.001); the database file's modification
  time is unchanged.

## E1. Preflop trust the read, heads-up 20bb

Settings: stacks 20 / 20 bb, blinds 0.5 / 1, **ante 1bb paid by the big blind (BB ante), posted before the blind, from
the stack** (`ante_type: bb_ante_first`), chip EV, tree `simple` with 2.5bb opens and all-in re-raises, flats
`[1, 1, 0]`, Fictitious Play, 400 iterations per level (equilibrium pre-solve 400). SB plays the preset, BB is the
hero. `preflop_trust` sweep, warm-started. BB's EV in bb (start equity 20, so 19.54 = −0.46 bb). Time: 0.5-0.8 s for
the whole 7-level sweep.

| SB model | trust | vs the read | vs the mixture | vs adapting SB | worst case |
|---|---|---|---|---|---|
| nit | 100 % | 20.253 | 20.253 | 17.320 | 17.320 |
| nit | 90 % | 20.230 | 20.161 | 19.543 | 19.512 |
| nit | 50 % | 20.228 | 19.886 | 19.545 | 19.542 |
| nit | 0 % | 20.227 | 19.545 | 19.545 | 19.544 |
| station | 100 % | 20.108 | 20.108 | 17.320 | 17.320 |
| station | 90 % | 20.080 | 20.019 | 19.470 | 19.462 |
| station | 50 % | 20.063 | 19.803 | 19.543 | 19.543 |
| station | 0 % | 20.061 | 19.544 | 19.544 | 19.544 |
| maniac | 100 % | 19.883 | 19.883 | 19.104 | 19.104 |
| maniac | 90 % | 19.875 | 19.834 | 19.466 | 19.466 |
| maniac | 50 % | 19.851 | 19.694 | 19.538 | 19.537 |
| maniac | 0 % | 19.830 | 19.544 | 19.544 | 19.544 |
| reg | 100 % | 19.989 | 19.989 | 18.714 | 18.714 |
| reg | 90 % | 19.955 | 19.891 | 19.316 | 19.316 |
| reg | 50 % | 19.906 | 19.724 | 19.542 | 19.542 |
| reg | 0 % | 19.899 | 19.544 | 19.544 | 19.544 |

All levels are in the JSON (`e1_hu20_sb_<model>.json`). Read: against a nit SB the full exploit earns +0.70 bb a hand
over equilibrium (20.253 vs 19.545 at equilibrium against everyone) but loses 2.2 bb when the SB adapts; at 90 % trust
it keeps 97 % of the gain against the read (20.230) and its worst case is back within 0.03 bb of equilibrium.
Equilibrium itself already beats the nit read by +0.68 (20.227): most of what the read is worth comes free here,
because a 20bb heads-up nit who folds 84 % of buttons simply gives the blinds away.

What the models play (SB's decisions, share of the range reaching them; `nodes` in the result):

| model | first in: raise / limp / fold | limp, raised: all-in / call / fold | vs 3-bet (all-in): call / fold |
|---|---|---|---|
| equilibrium | 15.9 / 84.1 / 0 | 100 / 0 / 0 | 53.3 / 46.7 |
| nit | 12 / 4 / 84 | 10 / 32 / 58 | 35.3 / 64.7 (the preset's 15 % 4-bet has no 4-bet here: shares renormalised) |
| station | 12 / 18 / 70 | 5 / 60 / 35 | 62.0 / 38.0 |
| maniac | 40 / 15 / 45 | 25 / 35 / 40 | 53.9 / 46.1 |

## E2. Six-handed push/fold, 12bb, a maniac on the button

Stacks 12bb each, blinds 0.5 / 1, **ante 0.125bb from every player (regular), from the stack**, chip EV, push/fold,
300 iterations, max 3 in a pot. BU = maniac preset (pushes 40 % first in vs 37.1 % at equilibrium; calls a shove
35.7 % in every vs-open spot: the preset's 25 % call and 30 % raise, the raise impossible facing an all-in, renormalised
with the fold). 8 of the BU's 8 decisions are modelled. EVs in bb (start 12):

| seat | LJ | HJ | CO | BU | SB | BB |
|---|---|---|---|---|---|---|
| equilibrium | 12.065 | 12.112 | 12.168 | 12.228 | 11.852 | 11.574 |
| BU maniac, locked | 12.142 | 12.181 | 12.223 | 12.000 | 11.870 | 11.585 |
| BU maniac, trust 50 %, hero BB | 12.103 | 12.146 | 12.196 | 12.121 | 11.859 | 11.576 |

*Corrected 2026-12-24: until then an ante of 0.125 with a big blind of 1 was played as 0.13. The numbers here are the exact hand's (the same
settings, bunching effect off as in 2026-12-15); none moved by more than 0.002bb, and the button's first-in jam went from 37.6 % to 37.1 % of the time. The
`e2_*.json` files are the runs of 2026-12-15 (`results/fine_amounts_2026-12-24`).*

The maniac's button loses 0.23 bb a hand; the earlier seats gain most (they push into a button that calls too
wide). Time 3.0 s locked, 4.2 s with trust (pre-solve included). Trust readout for BB at 50 % (`e2_6max12_bu_maniac_t50.json`):
vs read 11.578, vs mixture 11.576, vs adapting 11.574; no worst case (six players).

## E3. Play as model on a river

The W23 river: board Ks9d5c2h2d, pot 20, stacks 40, river bets 50 / 100 %, raise 100 %, cap 2; OOP AA-22,AK-A8,KQ-K9,
QJ,JT,T9,98; IP AA-22,AK-A8,KQ-KT,QJ,JT,T9,87s; accuracy 0.2 % of the pot, at most 600 iterations. IP plays the preset,
`aggressor: ip` (IP's bet after a check is a c-bet). 5 IP decisions locked (1 c-bet, 2 facing a bet, 2 facing a
raise). Postflop numbers have no ante: the pot is given.

| IP model | IP after a check (check / bet 50 % / bet 100 %) | IP facing a pot bet (fold / call / all-in) | OOP value: equilibrium → vs the model |
|---|---|---|---|
| station (c-bet 55 %, size 50, fold to bet 33 %, raise 5 %) | 45 / 55 / 0 | 33 / 62 / 5 | 10.03 → 12.22 |
| nit (70 %, 60, 70 %, 4 %) | 30 / 70 / 0 | 70 / 26 / 4 | 10.03 → 17.38 |
| maniac (85 %, 85, 40 %, 20 %) | 15 / 0 / 85 | 40 / 40 / 20 | 10.03 → 16.82 |

The frequencies are the model's numbers to the third decimal: the scale fit hits them exactly, on the nearest size.

Trust the read sweep (`postflop_trust` sweep, hero OOP), OOP's EV in chips:

| IP model | trust | vs the read | worst case | vs adapting IP |
|---|---|---|---|---|
| station | 100 % | 12.27 | 5.61 | 6.49 |
| station | 90 % | 12.25 | 7.45 | 7.60 |
| station | 70 % | 11.95 | 8.77 | 8.90 |
| station | 50 % | 11.38 | 9.83 | 9.90 |
| station | 0 % | 10.86 | 10.00 | 10.04 |
| nit | 100 % | 17.42 | 1.75 | 2.51 |
| nit | 70 % | 16.18 | 6.39 | 6.47 |
| nit | 50 % | 14.92 | 8.44 | 8.50 |
| nit | 0 % | 11.69 | 10.01 | 10.04 |
| maniac | 100 % | 16.88 | 1.83 | 2.44 |
| maniac | 70 % | 16.30 | 6.98 | 6.99 |
| maniac | 50 % | 15.30 | 8.59 | 8.61 |
| maniac | 0 % | 10.62 | 10.01 | 10.04 |

On a river the exploits are big (a nit who folds 70 % to a pot bet) and so is the risk: at half trust OOP keeps 37 %
(station), 56 % (nit) and 75 % (maniac) of the gain against the read over trust 0, and gives up 0.2, 1.6 and 1.4 chips
of the worst case.

## E4. VAULT population models

`model_from_vault` on our VAULT database (8,043 hands played 2026-10-20 to 2026-12-13; journal mode delete, opened with
`immutable=1` because the sandbox could not create SQLite's lock files beside it). Every opponent, every stack depth
(the all-in shares include short stacks; use `min_bb` / `max_bb` for a depth). `min_n` 20.

| filter | hands | decisions | numbers measured | samples |
|---|---|---|---|---|
| all | 8,043 | 56,208 | 271 | 405,252 |
| mtt, SAT | 5,409 | 36,061 | 234 | 261,973 |

First in (all; raise / all-in / limp, n): EP 13.3 / 3.8 / 2.0 % (5,798), LJ 15.1 / 5.2 / 2.2 (4,182), HJ 16.7 / 6.7 / 2.3
(4,166), CO 19.4 / 8.7 / 2.1 (3,526), BTN 23.3 / 12.2 / 4.0 (2,438), SB 17.4 / 22.5 / 23.7 (1,482); usual open 2.0bb
(SB 2.65). BB facing an open: fold 59.1, call 34.0, 3-bet 2.0, all-in 4.9 % (4,459). Facing a 3-bet: fold 48.9, call
43.4 % (1,218). Flop: c-bet 68.6 % (1,502), fold to a bet 52.0 % (1,760), raise a bet 12.6 %, lead 8.4 %, stab 35.0 %,
usual bet 33 % of the pot; turn c-bet 52.6 %, fold to a bet 53.1 %; river fold to a bet 58.1 % (501), usual bet 57 %.

## Settings to reproduce

    results/models_2026-12-15/run.sh target-models/release/theta target-models/release/theta-server

## Not done / limits

- Postflop models are per kind of decision and street, not per hand class or board texture; preflop models fill hands
  from the equilibrium's EVs (a model gives frequencies, not ranges).
- Preflop models and trust need the enumerated engine (push/fold and raise/call/limp trees); the Monte Carlo engine
  refuses them.
- The GUI was checked for syntax only (no browser in this stream): see "check by eye" in the stream report.
