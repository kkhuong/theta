# Play as model: the parallel lock walk (2026-12-22)

> Made with the scaled fit, the only one until 2026-12-28. The default since then lets the hands that lose least by it fold first; bets are still scaled (docs/reference/models.md, results/model_fit_ev_2026-12-28); `fit: "scale"` gives these numbers again.

`Game::lock_player_with` (theta-postflop `model_lock.rs`), which fits and locks a player model onto every decision of
one player (`postflop_play_as_model`, theta-study `models::postflop::lock_model`), walked the tree on one thread: about
90 % of play as model's time. It now walks each deal's subtree on rayon's threads; the model function is `Fn + Sync`
and returns its rows plus a note, which `lock_model` tallies in walk order afterwards (free, by kind, evidence), so the
answer is unchanged. Test `serial_and_parallel_lock_the_same_bits`: paths, notes, lock rows and strategy-sum bits equal
to the one-thread walk (flop, reduced turn, reduced flop, with free decisions and a skip).

## Timing (noisy: daytime, machine shared with other agents, load average 15-17)

`cargo run --release -p theta-study --example model_lock_bench -- --repeats 3 --iterations 5`, run twice. Spot:
Ks7d2c, pot 610, stacks 3770 (GTO Wizard's 40bb BTN vs BB single-raised pot, MTTGeneral 40.125: 8-max, ante 0.125bb
from every player, taken from the stack; BTN opens 2.3bb, BB calls; ranges
results/compact_accuracy_2026-12-18/ranges_40bb_btn_bb.json), GTO Wizard-style menus (example header), suit-isomorphic
tree, 5 iterations solved first; IP plays the `station` preset, aggressor IP: 483,354 decisions locked. M3 Pro, 11 cores.

| threads | runs (s) | median |
|---|---|---|
| 11 | 14.57, 9.62, 9.04, 15.83, 6.93, 6.77 | 9.3 |
| 1 (the serial walk's time) | 37.33, 33.11, 35.81, 34.61, 32.87, 38.80 | 35.2 |

Raw: raw/lock_bench.jsonl. About
3.8x on all cores, about 4.4x without each pass's first call (median 8.0 s) (the first call's walk also touches the rows for the
first time). A true before (the old serial code) was built but its build folder was removed in a disk cleanup before
it ran; the one-thread time of the new walk stands for it (the new walk also drops a token-list copy and a reach copy per
decision, so the old code was if anything slower). A quiet night-window A/B (`bench.sh lock --quiet`) was not run.
