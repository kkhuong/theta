# A hand before the flop is built from one list, and its file holds it (2026-12-26)

Why: a preflop `.theta` file held the tree and every number, but the hand itself only in HRC's words, and the reader filled in the rest from the program of the day: the
rules (fixed or HRC's), the way tournament ICM is computed, the kind of ante, the bounty's factor, two of FGS's and three of the continuation model's numbers. `caller_extra`, `seat_sizes` and `check_nodes` were
written nowhere. The format is to stay after the first public release. The fields: `docs/reference/theta-format.md`; the rule: `docs/reference/saves.md`.

## Where a hand was set up, and where now

| Before | Now |
|---|---|
| `theta-api/src/nash.rs` `prepare`, `nash/preview.rs` `run`: the call read twice | `nash/called.rs`, once |
| `nash.rs` (enumerated), `nash/montecarlo.rs` (whole hand; postflop calculation): each made its solver from the call | `theta-save/src/setup.rs`, from the list |
| `theta-hrc/src/settings.rs` `hand_of`, `subtree_of`, `abstraction_config`: from HRC's words, gaps filled | the same functions, from the list; HRC's words for HRC's files only |
| card groups of a saved hand: `nash/args.rs` twice, `nash/branch.rs` | `theta_hrc::settings::card_groups` |
| `theta-api/src/models.rs`: trust set beside the models | `theta-study/src/models/preflop.rs` |

`scripts/check-setup.sh` now finds hands before the flop too. Left with a table of their own, solving nothing: `bubble_factors`, hand histories. The tuning races and the GPU checks keep theirs on purpose.

## What was compared

`theta-api/tests/preflop_bits.rs`: 38 kinds of solve (push or fold to the general tree, 2 to 9 players, every payoff model, rake, antes, straddle, splash, caps, card tables, groups by rule from flop, turn and river, a player all-in before
the flop, a leaf net, nodelocks, a script, both engines), solved, opened and dealt on, every number at full precision, by the fixed rules and by HRC's: byte for byte the same as the program before the change. One thread, one seed, CPU,
Linux x86-64.

Time: the first use of a card table in a process now checks its SHA-256: 0.85 s for the two tables of 16,384 groups together, 4 cores. The solves and openings themselves: no difference seen (single runs, not a benchmark).

## Lost settings

`theta-api/tests/preflop_files.rs` changes one setting of a file and opens it: rake (none, another share, cap or kind), a stack, the ante, who posts it, straddle, splash, a prize, FGS depth, the ICM method, a bounty, a stack at another table, the
steps of the continuation model, a milestone's target. Each is refused or said with both numbers. Not noticed, as no value depends on it: how the button moves, without FGS.

## Not covered

- GPUs: no solve of a GPU was compared. The list does not touch the kernels; the hand they get is the same.
- The checksum of groups made by rule on another system: `saves elsewhere` in CI opens `preflop-turn-by-rule.theta`; not run yet.
- `postflop: realization` with exact solves is in no file of the tests (minutes); its settings are in the list as the leaf net's are.
