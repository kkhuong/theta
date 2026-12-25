# What the fold-bias fix touches

The list the standing order of 2026-12-24 asks for (`theta/CLAUDE.md`, "Before changing the solver, write down what the change
touches"). It was written during the work, not before its first edit: the order came when the engine part stood. "Gap" marks what the
list itself brought up.

The change: bunched showdowns keep the plain tables' weights; each decision after a fold weighs its actions, the fold too, by what the
players who folded left in the deck (`nash/tilt.rs`).

## Places

| Place | Could go wrong without an error | Noticed by |
|---|---|---|
| Solve pass, `Solver::compute_evs` | a side of a decision left without the tilt: the old bias | `a_fold_and_a_call_know_the_same_folders`, `tests/dealt.rs` |
| Totals (`ev`, `node_ev`), per class (`hand_evs`), best response, exploitability | one of them with other weights: the reported accuracy is not that of the solve | `values_at_every_node_agree` (class values averaged give the node's), `a_best_response_earns_its_gain` (the reported gain is what the best response really earns) |
| Three ranges in a pot (`Triple`, `Showdown3`): plain weights, tilted at the decisions. **Gap:** the first tests had two in a pot only | folders ignored there, or counted twice (a third player who folded after a raise is in the three ranges, not a folder) | the same tests, now with 3-way hands |
| Who counts as a folder. **Gap:** decided twice, `folders_of` (tables) and the tilt's walk | the table and the tilt disagree | one function now, `Solver::folds_at`; `the_tilt_knows_the_tables_folders` |
| How tilted shares are formed. **Gap:** written three times (classes, totals, arrival) | EVs and node weights drift apart | one function now, `Tilt::weighed` |
| `hand_evs_of`, `response_evs`, `node_weight` (theta-study's range plots, sums of reach x weight). **Gap:** the hands' own weights left out what the folders do to them, the node values did not | a plot's curve does not end at the node's EV | `values_at_every_node_agree` (found the gap: 5 % off after a big blind's fold) |
| `hand_evs_at`, `action_evs` (hand details, exports, library, player models, saves) | nothing of their own: they read `hand_evs` | `values_at_every_node_agree`, the `nash_eq_eqr` and `gui_nash_session` goldens |
| Nodelocks, `set_strategy`, `set_class_strategy`, trust the read: strategies change without an iteration | the tilt stays that of the old strategy | `a_lock_moves_the_tilt` |
| `iterate(1)` in a live session against `iterate(n)` | the refresh at the end of a call changes the run | `one_by_one_is_the_same_solve` |
| Threads | the tilts are computed side by side | `one_by_one_is_the_same_solve` (1 and 3 threads) |
| Metal kernel `preflop.nash` (`nash3.metal`) and its CPU twin | none: they get the plain three-way updates, no table or tilt; both are applied on the CPU to whatever device's results. Raise trees with bunching are refused as before | `the_gpu_is_handed_plain_work` (runs without a GPU); on the Mac `bunched_whole_solves_match_the_cpu`, `bunched_flushes_match_the_twin_bit_for_bit` |
| CubeCL | no kernel for this engine | - |
| FGS and its kernels (`ThresholdSolver`) | none: they value the next hands by their own push/fold ranges, without folders' cards, and give the ends their payoffs | `fgs_batch`, the `nash_fgs_depth1` golden, `folders_with_every_payoff_in_fine_amounts` |
| Amounts finer than a hundredth of a chip, the TDA's re-open rule | none: a fold is a fold, no amount enters a weight | `folders_with_every_payoff_in_fine_amounts` |
| ICM, tournament ICM, bounties, satellites, continuation tables | none: payoffs only. The continuation tables' own solver has bunching off | goldens, `folders_with_every_payoff_in_fine_amounts` |
| Monte Carlo, realization, leaf nets | none: every seat is dealt a hand; no code of theirs changed | their fixtures and goldens keep their bits |
| `bunching.from_preflop` and the `bunching` operation | read strategies, never weights | `postflop_bunching`, `saved_bunching` golden |
| `reached`, "not a strategy" (`rare.rs`) | a product of plain frequencies, as documented: not this formula, unchanged | `nash_rare_lines` golden |
| EQ and EQR (`eqr.rs`) | EQ is by the plain tables, the EV beside it with the folders: so before, unchanged. Open | - |
| Saves, solve cache, live sessions | an old answer passed off as a new one | none possible: README, "Old answers"
| Memory (`memory_bytes`), which picks the GPU's class | the tilts add to it (a few % of a tree): near a size limit a measured class could be another, and `auto` then takes the CPU | `tune` golden |

## Must not change

HRC mode, solves with bunching off, hands without a folder before a decision, heads-up: the same bits as the base
(`heads_up_is_unchanged`, `off_again_is_plain`, the HRC fixtures `nash_fixtures`, and the comparison in the README). Monte Carlo: the same bits.

## The same formula twice, still

- `co(a, b)`, how often two classes are dealt together, is summed from the two-way table in four places (`update_uncontested_pair`,
  `add_plain`, `fill_blocked`, `Tilt::new`).
- `bunching::single_weights` and the tilt's walk both multiply the folders' single factors (the walk one folder at a time). Held
  together by `the_tilt_knows_the_tables_folders`.
- Unchanged and older: `reached` in `rare.rs` and the plain EQ in `eqr.rs` each have their own idea of how often a hand arrives.
