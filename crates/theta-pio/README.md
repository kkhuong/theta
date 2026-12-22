# theta-pio

PioSOLVER compatibility for theta (layer 2 of [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)): the UPI command
interpreter, `.cfr` read / write, PioSOLVER's own solving walks and rounding, Pio's preflop tables. It sits on top of
the postflop engine (theta-postflop) and translates at its edges; the engine never depends on it. Was the crate
`theta-upi` plus the Pio code that lived inside the engine, until refactor phase 3 (2026-12-16,
[docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md)).

The program keeps its name: **`theta-upi`** (`src/main.rs`; one UPI command per line on stdin, replies on stdout), and
`theta upi` / the API operation `upi` run the same interpreter. Usage: [docs/USAGE.md](../../docs/USAGE.md) ("Any Pio
command"); the commands themselves: `help` in the program.

## Modules

| Module | What |
|---|---|
| `session` | `Session`: the UPI interpreter (`execute`), its settings, the solver thread (`go`), and `with_game` for callers that drive the engine directly (theta-api's fast DCFR spots) |
| `game` | `PioGame`: theta's `Game` (derefs to it) with the state Pio compatibility keeps beside the tree |
| `walk` | PioSOLVER's walks as hiros-rs reproduced them: `v4_small` (`auto`), `v4_large`, `pio_cfr`, `original_pio` (`PioGame::iterate_*`), their partial solves at a node (`*_run_at`, `*_partial_at`), the MES stop gap, and the per-node helpers of the UPI commands (`set_strategy` packs, `set_equal_strats`, line quotients, lock copies, `set_combo_lock`) |
| `cfr` | `.cfr` files (`dump_tree` / `load_tree`) |
| `street0`, `preflop` | Pio's preflop (street-0) trees and tables |
| `pf_tables` | Pio's preflop count tables (`examples/gen_pf_tables.rs` writes them; `re/bin/pf_tables.dat`) |
| `pio_mem` | Pio's node sizes (`build_tree` / `estimate_tree` memory, Pio's formula) |
| `river_order` | Pio's river showdown order (strength positions, lock scatter) on theta-cards' evaluator |
| `avx_approx` | Intel `vrcpps` / `vrsqrtps` in portable code, for the walks' bit-exact updates |
| `pio_cats` | Pio's hand-category words |
| `iso` | Pio's suit isomorphism of a postflop board: `iso_profile`, `suit_iso` (combo classes and their f32 scale), the card swaps of a dealt turn / river (`dealt_card`, `scatter_range`, `scatter_lock_bytes`); was theta-cards' `iso::board` (refactor phase 6) |
| `equity` | `equity_vs`: every combo's equity against one range in `calc_eq`'s order (f32, Pio's flop doubling of the weight line); was theta-cards' `equity` |
| `board` | `parse_board_pio`, Pio's `set_board` token (upper-case rank, lower-case suit); was in theta-cards' `cards` |

## The boundary with the engine

The engine's node types hold no Pio fields. What Pio compatibility keeps per tree is in `PioGame`:

- per decision, keyed by `ActionNode::id` (the decision's depth-first number): the combo-lock bytes
  (`combo_lock_node`, 1326 bytes, river in strength order) and the `v4_small` / `v4_large` rows (`PioNode`), one slot
  each behind its own lock, so the walks (which visit every decision once, on several threads) take the slot of the
  decision they visit;
- per node, keyed by its path of child indices: `MARKED` and `DEAD_BRANCH` (`mark_node`, `kill_branch`);
- `suit_iso`, the build-time switch of the suit-class average.

The state is stamped with `Game::tree_stamp`: a game whose tree was rebuilt since (`expand_isomorphic`, a new build)
reads as having none, as the engine's nodes dropped it before.

What theta's own kernels must honour is engine state, set from here: a combo lock is also the engine's frozen hands
(`ActionNode::set_frozen`, in the game's hand order: `walk::set_combo_lock` translates the bytes), incentives are the
engine's (`ActionNode::set_incentives_row`), the whole-node lock is `ActionNode::locked`. A decision's regrets and
strategy sums are the engine's arena rows; their action-major shape is Pio's per-node layout, so `pio_cfr` and
`original_pio` read and write them directly and nothing is copied at the boundary. The walks use the engine's f64
terminal values (`theta_postflop::solver::{fold_values, showdown_values, deal, add, both_values, Rake}`).

## Tests

- `tests/golden.rs`: fixed UPI scripts under every algorithm, byte for byte (`THETA_GOLDEN_RECORD=1` re-records,
  only for a change the owner agreed to). `show_regrets` under pio_cfr appends `output.txt` to the session's output
  folder: Pio's working folder by default, each test's temporary folder in the tests (`Session::set_output_dir`).
- `tests/iso_agree.rs`: Pio's board suit classes (`iso::suit_iso`) against HRC's canonical forms (theta-cards'
  `iso`) on every flop, every turn and 50,000 rivers (was theta-cards' test).
- `walk::tests`: the walks and their helpers (moved from theta-postflop's solver with the walks).
- `session` and `cfr` unit tests: the commands and the file format.
