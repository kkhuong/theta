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

After the merge with the two-player format and the day's landings (e2cb01021) the same comparison was made again, that head without the preflop part against this one: the same bytes, both rule sets. The nine crates' tests there: 233 programs, 3 failed (two compared the ids of
two solves, one asked for a net of three that no pot needed); corrected and run again.

## Lost settings

`theta-api/tests/preflop_files.rs` changes one setting of a file and opens it: rake (none, another share, cap or kind), a stack, the ante, who posts it, straddle, splash, a prize, FGS depth, the ICM method, a bounty, a stack at another table, the
steps of the continuation model, a milestone's target, how the button moves, a weight in a starting range. Each is refused (the tree cannot be played, or the fingerprint of the built hand is another) or said with both numbers.

## Amounts that are no round number of chips

The list keeps what was typed in full; the hand is played in up to a millionth of a chip. `preflop_files.rs` solves hands of 2 to 9 players with stacks like 19.875 and 7.3125 and an ante of 1/8, 1/7 and 1/3 of a blind (every player's, or the big blind's), typed in blinds (blind 1) and in chips
(blind 100, 700, 300; ante 100 in the last two), saves, opens, saves again and solves again from the file: the same bits each time.

The two typings against each other (3,000 deals, one thread, one seed):

| Ante | Strategies | EVs |
|---|---|---|
| 1/8 | the same bits (3 to 8 players) | the same bits |
| 1/7 | up to 7e-7 apart | up to 2.4e-7 blinds |
| 1/3 | four hands up to 2.7e-5 apart; two (2 and 4 players, general tree) up to 0.98 | up to 7e-7 blinds; the two: 0.055 and 0.19 |

Those two are not another game: the trees are the same, their amounts at most 3.3e-7 blinds apart, and the answers agree to 1e-6 up to 100 (2 players) and 1,000 deals (4 players). Then one sampled action falls on the other side, and from there every later deal differs. Moving the ante of the **same** typing by 0.00001 chips
does the same, and the distance is that of another seed:

| Players, deals | The two typings, EV | Ante moved by a hair | Another seed |
|---|---|---|---|
| 2, 3,000 | 0.055 | 0.028 | 0.079 |
| 2, 2,000,000 | 0.005 | 0.003 | 0.002 |
| 4, 3,000 | 0.19 | 0.059 | 0.19 |
| 4, 2,000,000 | 0.0045 | 0.0094 | 0.021 |

A third of a blind of 1 is not a whole number of millionths of a chip and 100 chips are, so the same bits cannot be promised there; the test asks for the same tree and for 1e-6 after 100 deals.

## Not covered

- GPUs: no solve of a GPU was compared. The list does not touch the kernels; the hand they get is the same.
- The checksum of groups made by rule on another system: `saves elsewhere` in CI opens `preflop-turn-by-rule.theta`; not run yet.

The merge with the three-player format (b69ea5c55 and later): `preflop_bits` before and after it, both rule sets, the same bytes. The three-player leaf net is named in `flop_values.nets.of_three` as that of two is.
