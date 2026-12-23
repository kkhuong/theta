# GTOpen's cold-hero restart for partly locked villains (2026-12-22)

When a player model leaves some of the villain's decisions free, or a read is trusted below 1, the spot is solved again
by iterating. Before, that re-solve went on from the equilibrium's regrets (`restart_averaging(10)`: every regret kept,
averages cleared, DCFR clock at 10). GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0, crates/solver/src/warm.rs
`restart_after_locks`, `Kept::forgot`) restarts the hero cold when a player model is on: his regrets speak for the
equilibrium, and he finds his answer to the read sooner from nothing. Theta's `Game::restart_cold_hero(hero)`
reimplements it: the hero's regrets 0, every strategy sum 0 except locked rows, clock 0; the modelled player keeps his
regrets where he is free. Used by `postflop_play_as_model` (model with free decisions) and at each `postflop_trust`
level below 1.

## Setup

`cargo run --release -p theta-postflop --example cold_hero -- river turn` (and `flop --ref-target 0.1 --ref-max 2000`).
Ranges: GTO Wizard's 40bb BTN vs BB flop ranges (MTTGeneral 40.125: 8-max, ante 0.125bb from every player, taken from
the stack; BTN opens 2.3bb, BB calls; results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json). Spots (example
header): river Ks7d2c4h9s (pot 850, stack 1000, 33/75/125 % bets), turn Ks7d2c4h (pot 850, stack 3650, 50/100 % turn,
33/75 % river), flop Ks7d2c (pot 610, stack 3770, one size per street); raises 60 %, all-in, cap 3; suit-isomorphic.
Each spot solved to 0.3 % of the pot; then IP plays a model (a third of every bet, raise and call moved to check or
fold): `partial` leaves the decisions facing a raise free; `trust` is the model everywhere at trust 0.7;
`trust_after_br` is that after the hero's exact best response to the model (as the reports' villain_model runs it).
OOP solved again to 0.5 % of the pot (play as model's default accuracy), warm vs cold, from the same equilibrium. Hero
EV error: against a long cold reference solve. Iterations are exact; seconds are noisy (daytime, machine shared).

## Results (raw/river_turn.jsonl)

| spot | case | warm: iterations, final expl. % pot, hero EV error % pot | cold: iterations, expl., EV error |
|---|---|---|---|
| river | partial | 30, 0.289, 0.566 | **10**, 0.084, **0.125** |
| river | trust 0.7 | 40, 0.290, 0.655 | **20**, 0.166, **0.112** |
| river | trust after BR | 30, 0.417, 0.336 | **20**, 0.166, **0.112** |
| turn | partial | 50, 0.379, 0.734 | **20**, 0.147, **0.140** |
| turn | trust 0.7 | 70, 0.366, 0.814 | **50**, 0.356, **0.259** |
| turn | trust after BR | 80, 0.473, 0.127 | **50**, 0.356, 0.259 |

Cold needs 1.5-3x fewer iterations to the same accuracy in every case and stops at a lower exploitability; its hero
EV is nearer the reference in five of six (trust after the best response: 0.26 vs 0.13 % of the pot, both well inside
the 0.5 % target). The river spot is small (the equilibrium took 50 iterations); the turn is the meaningful one. Unit
test: `model_lock::tests::cold_hero_restart_forgets_only_the_hero` (cold 10 vs warm 20 iterations on a test river, EV
nearer a 3000-iteration solve). Golden changes: models_postflop (re-solve 40 iterations, was 62) and
postflop_exploit_trust_why (trust EVs).

Why: warm regrets are large and point at the equilibrium strategy; DCFR has to unlearn them before the hero moves to
his exploit, and the average restarted at clock 10 keeps that slow path in it. From zero, the hero's regret matching
follows the values against the read from the first iteration.

A re-solve stopped short (cancelled or out of iterations) leaves the hero's strategy as a partial re-solve from
nothing: the run says so (`cold_restart_warning`) instead of restoring the old strategy (a copy of the hero's regrets
and every strategy sum would cost up to the tree's size again in memory).

Flop: not measured. The flop run (reference to 0.1 %, up to 2000 iterations) gave no line in 1 h 40 min on the shared
machine and was stopped to free memory for the gate; the turn and river decide the default.
