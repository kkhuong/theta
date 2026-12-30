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
  - config_name: mix-6
    data_files: "data/flop-leaf/2p/icm/mix-6/**/*.jsonl.zst"
  - config_name: mix-7
    data_files: "data/flop-leaf/2p/chip/mix-7/**/*.jsonl.zst"
  - config_name: mix-8
    data_files: "data/flop-leaf/2p/icm/mix-8/**/*.jsonl.zst"
---

# Theta leaf-net flop values

Training data for the leaf nets of [Theta](https://github.com/kkhuong/theta), an open-source poker solver: exact
solves of drawn spots, each with every hand's value, best response and check-down value, and
every decision before the next card. Licence: to be decided (planned: CC BY 4.0 once the first mix is validated).

## What kind of data

Every mix says what kind of data it is, and every record, shard header and folder repeats it: `net` (flop-leaf),
`start` (the street the spot starts on), `source` (invented, tournament, live), `visibility`, `pot_players` (players who
see the flop, whatever the table size), `table_size` (seats dealt preflop, or any),
`payoff` (chip, icm, fgs, bounty, ...), for ICM `players_left` and how the other stacks are drawn, `game` (mtt,
cash, any; hu only for heads-up matches), the ante structure, SPR range, tree, solver, device policy, accuracy
target and label schema. Train a net only on its own kind: `theta datagen validate --net flop-leaf/2p/chip` refuses
the rest.

<!-- mixes:start -->
| Mix | Name | Folder | Net | Players in the pot | Table size | Payoff | Players left | Game | SPR | Status | Records | Target |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 | p2-chips-v1 | `data/flop-leaf/2p/chip/mix-1/` | flop-leaf | 2 | any | chip | - | any | 0.6-15.0 | proposed | 0 | 200,000 |
| 2 | p2-icm-v1 | `data/flop-leaf/2p/icm/mix-2/` | flop-leaf | 2 | any | icm | 3-9 | mtt | 0.6-15.0 | proposed | 0 | 200,000 |
| 3 | p2-chips-v2 | `data/flop-leaf/2p/chip/mix-3/` | flop-leaf | 2 | any | chip | - | any | 0.6-15.0 | proposed | 0 | 200,000 |
| 4 | p2-icm-v2 | `data/flop-leaf/2p/icm/mix-4/` | flop-leaf | 2 | any | icm | 3-9 | mtt | 0.6-15.0 | proposed | 0 | 200,000 |
| 6 | p2-icm-v3 | `data/flop-leaf/2p/icm/mix-6/` | flop-leaf | 2 | any | icm | 2-2000 | mtt | 0.6-15.0 | proposed | 0 | 775,000 |
| 7 | p2-chips-v3 | `data/flop-leaf/2p/chip/mix-7/` | flop-leaf | 2 | any | chip | - | any | 0.6-15.0 | proposed | 0 | 125,000 |
| 8 | p2-invented-v3 | `data/flop-leaf/2p/icm/mix-8/` | flop-leaf | 2 | any | icm | 3-9 | mtt | 0.6-15.0 | proposed | 0 | 100,000 |
<!-- mixes:end -->

## Records

One JSON object per line (zstd-compressed JSON lines), schema 3. A record has:

- `requires`: what a reader must know to read it right, e.g. `["start:flop", "players:2", "payoff:icm"]`. Pass a record over
  when a word is new to you. Fields you do not know may be left alone.
- `mix`, `mix_sha256`, `n`, `block`, `slot`, `of`, `tags`: which recipe drew it and its number.
- `inputs`: the game, in the list of settings a saved `.theta` file holds: board, hands by weight, pot, stacks, bets, blinds, the ante and who
  pays it, rake, prizes with every stack left and the method that values them, folded players where their cards count. Nothing is
  left to a default. The folded players' cards are random unless `bunching` names a method.
- `beside`: seats, each player's own stack, who folded what, where the spot comes from, the draw and the tournament around it.
- `run`: algorithm, averaging weight, storage, target and stop rule, and what the pot is worth to each player (`pot_worth`).
  `inputs` and `run` are enough to solve the spot again without Theta's generator, its seed or mixes.json.
- `outputs`: per player and combo `ev`, `checkdown`, `br` (best response), `snap` (EV halfway) and, under prizes, `chip_ev`;
  `decisions` (every decision before the next card: frequencies and the EV of every action); totals, gains,
  `exploitability_pct`, the curve of checks, `converged`, and `solved_with`: the settings the solved game had.
- `error` in place of outputs when the solve failed. A solve that stopped above its target has `converged: false`. Leave both
  out of training; they are kept so that the data is not biased towards easy spots.
- `code`: version, commit, the solver's id (a hash of its sources), target, processor features, compiler; `label_version`:
  labels of one version come from solvers that give the same answers. `outputs.fingerprint` names the game that was built.
- `sha256`: of the line without this field.

Arrays are base64, little-endian: f32 values (NaN outside the range), u16 frequencies in 1/65,535, u16 weights of folded ranges in
1/10,000. Combos: card = rank * 4 + suit (2c = 0, 2d, 2h, 2s, ..., As = 51); combo (hi > lo) = hi * (hi - 1) / 2 + lo; outputs
list only the combos the board leaves (1,176 on a flop). Values are chips (the big blind is `inputs.big_blind`); under prizes chips of a
pot-sized swing: prize = v * (win - lose) / pot + lose, with `win` = `run.pot_worth.won_by[p][p]` and `lose` = `won_by[the next player][p]`. A value is what the player ends
with less what was behind at the start of the spot, so the pot belongs to nobody until it is won.

Every shard starts with a header in a zstd skippable frame (kind, tags, mix, numbers, count, SHA-256 of its lines, and what every
field means); ordinary zstd readers skip it. `theta datagen validate` checks a shard and works its totals out again;
`theta datagen export` turns records into the class values and features Theta's nets train on.

The pot is 10 big blinds of dead money postflop, the blinds and the ante in it; each record says what they were. No bet is below one big blind and no raise
below the last bet or raise, all-in for less apart (`inputs.tree.caps.min_bet`). A recipe is frozen once its mix is open: datagen/mixes.json
in the Theta repository, each with the SHA-256 of its recipe.

## Layout

`data/NET/Pp/PAYOFF/mix-M/block-B/slot-K/ofS-FIRST-LAST-COUNT.jsonl.zst` (e.g. `data/flop-leaf/2p/icm/mix-2/...`):
block B's slot K of S, every number from FIRST to LAST in steps of S. Blocks: 0 the maintainer's Mac, 1 Runpod, 2
Colab, 3 the checks of the repository, 4 and up collaborators. Numbers 9,000,000-9,099,999 are reserved for evaluation and never appear. `status/`
holds the workers' status files (the fleet page), `control/` stop files.
