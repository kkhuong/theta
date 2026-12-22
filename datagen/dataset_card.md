---
license: unknown
pretty_name: Theta leaf-net flop values
tags:
  - poker
  - game-theory
size_categories:
  - 100K<n<1M
configs:
  - config_name: mix-1
    data_files: "data/flop-leaf/2p/chip/mix-1/**/*.jsonl.zst"
  - config_name: mix-2
    data_files: "data/flop-leaf/2p/icm/mix-2/**/*.jsonl.zst"
  - config_name: mix-3
    data_files: "data/flop-leaf/2p/chip/mix-3/**/*.jsonl.zst"
  - config_name: mix-4
    data_files: "data/flop-leaf/2p/icm/mix-4/**/*.jsonl.zst"
  - config_name: mix-5
    data_files: "data/flop-leaf/2p/chip/mix-5/**/*.jsonl.zst"
---

# Theta leaf-net flop values

Training data for the leaf nets of [Theta](https://github.com/kkhuong/theta), an open-source poker solver: exact
flop solves with 2 players to the flop of randomly drawn spots, each labelled with every hand class's postflop value relative to
checking down. Licence: to be decided (planned: CC BY 4.0 once the first mix is validated).

## What kind of data

Every mix says what kind of data it is, and every record, shard header and folder repeats it: `net` (flop-leaf),
`pot_players` (players who see the flop, whatever the table size), `table_size` (seats dealt preflop, or any),
`payoff` (chip, icm, fgs, value-curve), for ICM `players_left` and how the other stacks are drawn, `game` (mtt,
cash, any; hu only for heads-up matches), the ante structure, SPR range, tree, solver, device policy, accuracy
target and label schema. Train a net only on its own kind: `theta datagen validate --net flop-leaf/2p/chip` refuses
the rest.

<!-- mixes:start -->
| Mix | Name | Folder | Net | Players in the pot | Table size | Payoff | Players left | Game | SPR | Status | Records | Target |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 0 | legacy | (older lines, not in this dataset) | flop-leaf | 2 | any | per-line | - | any | 0.6-15.0 | closed | - | - |
| 1 | p2-chips-v1 | `data/flop-leaf/2p/chip/mix-1/` | flop-leaf | 2 | any | chip | - | any | 0.6-15.0 | proposed | 0 | 200,000 |
| 2 | p2-icm-v1 | `data/flop-leaf/2p/icm/mix-2/` | flop-leaf | 2 | any | icm | 3-9 | mtt | 0.6-15.0 | proposed | 0 | 200,000 |
| 3 | p2-chips-v2 | `data/flop-leaf/2p/chip/mix-3/` | flop-leaf | 2 | any | chip | - | any | 0.6-15.0 | proposed | 0 | 200,000 |
| 4 | p2-icm-v2 | `data/flop-leaf/2p/icm/mix-4/` | flop-leaf | 2 | any | icm | 3-9 | mtt | 0.6-15.0 | proposed | 0 | 200,000 |
| 5 | gtopen-hu-import | `data/flop-leaf/2p/chip/mix-5/` | flop-leaf | 2 | 2 | chip | - | cash | 0.0-1000.0 | proposed | 0 | 0 |
<!-- mixes:end -->

## Records

One JSON object per line (zstd-compressed JSON lines). Fields: `schema` (1), `mix`, `mix_sha256`, `n` (the spot
number), `block`, `slot`, `of`, `tags` (above), `spot` (the drawn spot, for the redraw check), `inputs` (the
complete spot: everything the solve read), `labels` (`delta`, `weight`, `checkdown`: two rows of 169 values, out of
position first; `delta` = postflop value minus check-down value and `checkdown` in shares of the pot, `weight` the
class's combo weight on the board), `accuracy` (`target_pct`, `reached_pct` = exploitability in % of the pot,
`iterations`, `retried`), `solve_sha256`, `code` (`version`, `git`), `device`, `precision`, `gpu_refused`,
`machine` (a machine class), `started`, `finished`. A record with `skipped` (the reason) and no `labels` is a spot
that could not be labelled: skip it.

`inputs` (format theta-flop-spot-v1) is enough to solve the spot again without Theta's generator, its seed or
mixes.json: `board`, `pot_bb`, `behind_bb` (both players' chips behind), `ante`, `range_format` and `ranges` (out of
position, in position), `tree` (bet sizes per street, all-in, raise cap, solve target and iteration limit),
`accuracy_target_pct`, `retry_max_iterations`, `payoff` (`kind` chip or icm; for icm the prize `ladder` per place,
`players_left` and `stacks_bb` of every player, the two in the pot first; `bounties`), `rake` (cash only). Ranges in
`class169` form are `CLASS:WEIGHT,...` over the 169 hand classes (every combo of a class not blocked by the board
has its class's weight); `combo1326` (`COMBO:WEIGHT,...`) is reserved for mixes that draw per combo.

Every shard starts with a header in a zstd skippable frame (its kind, tags, mix and numbers); ordinary zstd readers
skip it. `theta datagen validate` checks a shard (header, schema, tags, mix, reserved numbers, block, redraw,
inputs, finite labels, accuracy); `theta datagen draw --mix M N` redraws spot N.

The pot is 10 big blinds of dead money postflop (no blinds or antes on the flop). Recipes are frozen: datagen/mixes.json
in the Theta repository, each with the SHA-256 of its recipe.

## Layout

`data/NET/Pp/PAYOFF/mix-M/block-B/slot-K/ofS-FIRST-LAST-COUNT.jsonl.zst` (e.g. `data/flop-leaf/2p/icm/mix-2/...`):
block B's slot K of S, every number from FIRST to LAST in steps of S. Blocks: 0 the maintainer's Mac, 1 Runpod, 2
Colab, 3 and up collaborators. Numbers 9,000,000-9,099,999 are reserved for evaluation and never appear. `status/`
holds the workers' status files (the fleet page), `control/` stop files.
