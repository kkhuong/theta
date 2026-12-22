# Learning from GTOpen (stream W23 "gtopen", 2026-12-14 night)

GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0) was read (docs/using_gtopen.md, docs/technical_reference.md,
web/js/browse.js, why.js, trust.js, my_hands.js, hand_*.js, reports.js, best_size.js, version.js; crates/solver/src
reasons.rs, rnr.rs, fit.rs; crates/server/src why.rs) for behaviour only. Nothing was copied: every feature below is
theta's own code, credited to GTOpen in the file headers where the idea came from it.

## What theta already had

Strategy / EV / equity grid displays; per-combo (sub-grid) display; keyboard grid navigation (arrows, Enter pins,
Esc, 1-9 isolate); a single study filter by category / bucket / draw; least-EV-loss frequency locks; flop reports by
texture (high card included) on 13 or 44 flops; hand-history import and push/fold review (`review_hands`);
breadcrumb steps back to a decision; PCFR+ and other CFR variants; per-player exploitability; suit isomorphism.

## What was built (operations, GUI, tests)

| Item | theta-api operation | GUI | tests |
|---|---|---|---|
| Exploit view (best response, no re-solve) | `postflop_exploit` | Grid view: Best response (B); "Best response" in the older-solve line | `exploit_view_finds_the_station_exploit`, `best_response_view_dominates_average` |
| Trust the read (RNR) + sweep | `postflop_trust` | Trust the read box: slider, Solve, Sweep, chart | `trust_one_is_the_locked_solve_and_zero_the_unlocked`, `sweep_trades_exploit_for_safety`, `trust_sweep_trades_exploit_for_safety` |
| WHY (exact split of a bet's gain) | `postflop_why` | Grid view: Why (W), WHY lines with preview / pin, size tiles | `river_parts_add_up`, `turn_parts_add_up_on_a_reduced_tree`, `why_parts_add_up_to_the_action_evs` |
| Lock chips, undo / redo, older-solve banner, re-solve | `postflop_locks` details, `postflop_lock` max_iterations 0, `postflop_resolve` | locks bar, Ctrl+Z / Ctrl+Shift+Z, Re-solve | `lock_polish_freeze_scale_and_details`, smoke |
| Freeze earlier decisions | `postflop_lock` freeze_line | checkbox | same |
| Fit methods: least EV loss / scale / least exploitable | `postflop_lock` fit ev / scale / exploit (incentives + dual ascent) | Set frequencies dialog | `least_exploitable_fit_hits_the_number_and_gives_away_least` |
| Height modes, combo columns, filters with exclude / suits / hover preview, blockers | (client side, from postflop_node) | grid toolbar, Hand categories tab, Blockers tab | smoke |
| Reports by hand class, compare, best size, 47 / 95 / 184 / 1755 flops | `postflop_report` (by_class, flops1755, subsetN), `postflop_best_size` | Flop report dialog | `report_by_class_subsets_and_best_size`, flopsets `counts` |
| My hands | `my_hands` (uses Play's `play::review::grade`) | My hands page (M) | `reviews_preflop_and_postflop_decisions`, smoke |
| Restart note, breadcrumb branching | `/api/server` binary_newer | top note, ▾ on past steps | smoke |

## Measurements

Trust the read, river Ks9d5c2h2d (pot 20, stacks 40, bets 50/100 %, raise 100 %, cap 2; OOP AA-22,AK-A8,KQ-K9,QJ,JT,
T9,98; IP AA-22,AK-A8,KQ-KT,QJ,JT,T9,87s; IP locked to check behind after OOP checks; 300 iterations a level,
`crates/theta-postflop/src/rnr.rs` test `sweep_trades_exploit_for_safety`): OOP's EV

| trust | vs the read | worst case | vs the adapting villain | trust-game exploitability (chips) |
|---|---|---|---|---|
| 100 % | 10.28 | 3.59 | 3.59 | 0.0012 |
| 50 % | 10.00 | 8.40 | 8.41 | 0.0034 |
| 0 % | 9.59 | 8.67 | 8.67 | 0.0034 |

Half trust keeps 85 % of the exploit's gain over equilibrium (10.00 vs 10.28 / 9.59... gain 0.41 of 0.69) and almost all
of the safety (worst case 8.40 vs 8.67). p = 1 equals the locked solve and p = 0 the unlocked one to f32 noise (test).

WHY on a river (same spot, 400 iterations): parts add up to EV(bet) - EV(check) of the node's own action EVs within
1e-3 for every hand (`check.max_parts_minus_gain`); 227 opponent pieces.

Stochastic rounding: `results/stochastic_rounding_2026-12-14/README.md`.
Leaf net: `results/leafnet_2026-12-14/README.md`.
