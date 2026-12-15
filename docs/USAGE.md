# Using theta

The task guide: what you can do with theta and how, for people and for AI agents. Every task shows the command line
and, where it helps, the JSON an agent or the HTTP API sends. Details live in the reference pages linked from each
section.

- **People:** the `theta` command, or the GUI (`theta-server`, then open the address it prints).
- **AI agents and programs:** [agents.md](agents.md) (MCP, CLI, HTTP, conventions), then
  [operations.md](operations.md) (every operation and its arguments, generated from the code).

Sections marked *(in progress)* describe features being built; their arguments may still change.

## Contents

1. [Start](#1-start)
2. [Conventions](#2-conventions)
3. [Ranges and equity](#3-ranges-and-equity)
4. [ICM, bubble factors and tournament structures](#4-icm-bubble-factors-and-tournament-structures)
5. [Preflop solving](#5-preflop-solving)
6. [Payout models: ChipEV, ICM, MTT ICM, FGS, bounties, satellites](#6-payout-models)
7. [Cash games: rake, straddles, bet caps](#7-cash-games)
8. [Multiway Monte Carlo with postflop play](#8-multiway-monte-carlo-with-postflop-play)
9. [Heads-up postflop solving](#9-heads-up-postflop-solving)
10. [Multiway postflop solving](#10-multiway-postflop-solving)
11. [GTO Wizard ranges](#11-gto-wizard-ranges)
12. [Saved hands, exports and analysis](#12-saved-hands-exports-and-analysis)
13. [Hand histories](#13-hand-histories)
14. [GUI, HTTP API and MCP server](#14-gui-http-api-and-mcp-server)
15. [Speed: threads and memory](#15-speed-threads-and-memory)
16. [Versions and updates](#16-versions-and-updates)
17. [Troubleshooting](#17-troubleshooting)

## 1. Start

    cargo build --release                       # target/release/theta, theta-server, theta-upi, theta-data
    theta --help                                # commands for people
    theta ops                                   # every operation (what the API, MCP and GUI call)
    theta --json call eval '{"cards":"AsKsQsJsTs2c3d"}'      # -> {"strength":7462}

Every feature is an **operation**: JSON arguments in, one JSON object out. The CLI's short commands (`theta nash`,
`theta icm`, ...) are front ends to the same operations; `theta call <operation> '<json>'` (or `@file.json`) runs any
operation directly. Add `--json` for machine-readable output.

## 2. Conventions

- **Amounts are in chips** (stacks, blinds, ante, sizes, ChipEV results). Under ICM, FGS and bounty models, EVs are in
  the unit of the payouts (payouts 50/30/20 give EVs that add up to 100).
- **Seats** are listed in action order ending with the blinds: `[..., CO, BTN, SB, BB]`; heads-up `[SB, BB]`. Stacks
  are before posting.
- **Ranges:** `"22+, A2s+, KTo+"`, spans `"K8o-K2o"`, weights `"76s:0.5"`, single combos `"AsKd"`. See section 3.
- **Cards and boards:** rank then suit, no spaces: `"AsKd"`, board `"As9c7h"`.
- **Actions** (preflop solver): `F` fold, `X` check, `C<chips>` call, `R<chips>` raise *to* that total for the street.
  A decision is named by the actions before it: `"[]"` is the first, `"[R1200, C1150]"` after a raise and a call.
- **Hand classes:** 169 per-hand arrays use cell order `pair = 14*rank`, `suited = 13*high + low`,
  `offsuit = 13*low + high`, ranks 2=0 .. A=12 (22 is 0, AA is 168). Per-combo arrays have 1326 entries, cards
  `rank*4 + suit` (c d h s), combo `hi*(hi-1)/2 + lo` (the same order as GTO Wizard's).

## 3. Ranges and equity

    theta range "22+, A2s+, KTo+"                   # size (% and combos) and canonical notation
    theta call range '{"range": "", "fill": 0.15}'   # the top 15% of hands by HRC's ranking
    theta equity "TT+, AQs+" "22+, A2s+, KTo+"       # all-in equity, with card removal
    theta equity "TT+" "AKs, AKo" "22+, ATs+"        # three ranges
    theta equity "TT+" "22+" --by-hand               # equity of every hero hand class

Operations: `range` (size, notation, `fill`), `equity`, `eval` (seven-card strength, 1 to 7462: `theta eval AsKsQsJsTs2c3d`).

Range syntax (HRC and Pio): classes `AKs`, `AKo`, `AA`; `+` (`ATs+`, `77+`), spans (`K8o-K2o`, `22-55`), weights
`hand:0.5`, combos `AsKd`, an empty string for no hands. GTO Wizard text (`AA:1,AKs:0.5,AsKd:0.25`) also works
(section 11). Saved range libraries: `theta ranges <file>` / operation `saved_ranges`; organise them with
`library_edit`.

Reference: [structures, ranges and exports](reference/structures-ranges-exports.md).

## 4. ICM, bubble factors and tournament structures

    theta icm --stacks 5000,3000,2000 --payouts 50,30,20      # Malmuth-Harville ICM
    theta bubble --stacks 5000,3000,2000 --icm 50,30,20       # bubble factors and risk premiums
    theta structures                                          # built-in payout structures
    theta structure "50,30,20"                                # check one; prints the equity model

Operations: `icm`, `bubble_factors`, `bubble_export` (CSV/JSON of the bubble grid), `structures`, `structure`,
`mtt_stacks` (generate the other tables' stacks for MTT ICM).

## 5. Preflop solving

`nash` solves a hand for a Nash equilibrium.

    theta nash --stacks 1500,1200,490 --blinds 100,50 --icm 50,30,20     # push/fold, exact
    theta nash --stacks 2500,2500,2500,2500 --blinds 100,50,10 --help    # all options

- **Push/fold** (default): the exact enumerated engine, up to three players per pot.
- **Raise/call/limp trees:** `tree: {"type": "simple", "preflop_sizes": ["2.2bb", "3x", "all-in"]}`, HRC's general
  configuration, or a tree script (`tree: {"type": "script", "source": "..."}`; see
  [solver reference](reference/solver.md), "Tree scripts"). `tree_preview` shows the tree without solving;
  `sizing_notation` checks size texts.
- **Antes:** `ante`, with `ante_type` `regular` (everyone), `bb-ante-first` or `bb-blind-first` (BB ante; which is
  posted first matters when the BB is short).
- **Locks:** `steps: [{"lock": {"node": "", "action": "R1200", "range": "22+, A2s+"}}, {"iterate": {...}}]` locks a
  range and re-solves.
- **Results:** each player's EV and, for every decision, each action's frequency and range. Keep results small with
  `nodes: {"depth": 0}` or `nodes: {"open": [...], "depth": 1}`; per-hand EVs with `detail: ["evs"]`.

Worked JSON examples: [agents.md](agents.md), section 7.

## 6. Payout models

Every solver (preflop, Monte Carlo, postflop) values the end of a hand with the same `equity` object:

| Model | JSON | Use |
|---|---|---|
| ChipEV | `{"model": "chip_ev"}` (default), optional `"rake": {"fraction": 0.05, "cap": 3, "type": "no_flop_no_drop"}` | cash games, early tournament |
| ICM | `{"model": "icm", "payouts": [50, 30, 20]}` | one table, final tables, sit and gos |
| MTT ICM | `{"model": "mtt_icm", "payouts": [...], "other_stacks": [...]}` | one table of a bigger field |
| FGS | `{"model": "fgs", "payouts": [...], "depth": 2}` | ICM after simulating the next hands (blinds moving) |
| Knockout bounty | add `"bounty": {"type": "knockout", "amount": 5}` | flat bounties |
| Progressive knockout | add `"bounty": {"type": "progressive", "bounties": [...], "factor": 0.5}` (factor defaults to 0.5) | PKOs: half paid, half added to the winner's bounty |
| Satellite | `{"model": "satellite", "seats": N, "seat_value": X, "extra": [bubble cash...]}`: ICM with flat payouts (`theta_core::satellite::payouts`); with `other_stacks` (and `other_bounty`) the whole field as `mtt_icm`; `bounty` as above | satellites |
| Milestone satellite | `{"model": "satellite", "seats": N, "seat_value": X, "extra": [...], "milestone": {"target": chips}}`: a stack that reaches the target (in chips) wins a seat at once and leaves; the remaining seats go to the others under ICM. One table only for now (no `other_stacks` or `bounty`); saved hands store it in theta's own format, which HRC cannot open | a seat for reaching a chip target |

CLI: `--icm 50,30,20`, `--satellite SEATS,SEAT_VALUE[,EXTRA...]` (e.g. `theta nash --stacks 1500,1200,490 --blinds 100,50 --satellite 2,100,10`), `--bounty 5`, `--pko 10,20,5 --pko-factor 0.5`, `--mtt-others ...`, `--fgs 2`, `--fgs-next-level depth,bb,sb[,ante]`, `--moving-button`; see `theta nash --help`.
FGS depth rules: `fgs_depth`. FGS's order of work and speed: §15 ("FGS and ICM, batched"). Satellite assumptions: `crates/theta-core/src/satellite.rs`.

## 7. Cash games

    theta nash --cash wa-1-3 --stacks 300,300,300,300,300,300 ...    # Washington $1-$3 preset
    theta nash ... --rake 0.05,3 --rake-type nfnd                    # 5% up to 3 chips, no flop no drop

- **Rake:** `rake: {fraction, cap, type}` with type `no_flop_no_drop` (`nfnd`), `gg_network` (`gg`) or `full`.
- **Straddles:** `straddle`: `off`, `single`, `double`, `button`.
- **Bet caps** (live rooms): `max_bet` (largest bet or raise increment), `max_bet_total`, `max_raises_per_street`,
  `bet_increment`, `min_bet`.
- **Presets:** `wa-1-3` (Washington $1-$3: $1 steps, $300 max bet, bet + 3 raises, 10% rake up to $5, no flop no
  drop) and `wa-3-5-10`. Every value a preset sets can be overridden. Presets live in `crates/theta-api/src/cash.rs`.
- Postflop: `postflop_solve` takes the same `rake`, `caps` and `cash` (`theta postflop solve ... --cash wa-1-3`,
  `--rake 0.1 --rake-cap 5`, `--max-raises 3`); section 9 says what the engine applies today.

Reference: [solver reference](reference/solver.md), "Cash games with bet caps".

## 8. Multiway Monte Carlo with postflop play

`engine: "monte_carlo"` solves any number of players per pot, preflop and (with `postflop`) after the flop, as HRC
does: hands are grouped into card-abstraction buckets (`abstraction: "1024,256,256"` for flop, turn, river) with
simple postflop bet rules.

    theta call nash '{"stacks":[2000,2000,2000,2000,2000,2000,2000,2000],"big_blind":100,"small_blind":50,"ante":13,
      "tree":{"type":"simple","preflop_sizes":["2bb","3x","all-in"]},"postflop":{"type":"basic"},
      "engine":"monte_carlo","iterations":100000000,"save":"spot.hrcz","nodes":{"depth":0}}'

- `iterations` is dealt hands (100M takes a few minutes on all cores), `threads` (0 = all cores), `seed` for repeatable
  single-thread runs, `estimate_only: true` to see the memory needed first.
- Results vary by about one point per action at 100M hands.
- `runouts` (CLI `--runouts`, default 8): a showdown after the last decision's street (an all-in before the flop, a
  pot the tree checks down) is valued over the dealt board and 7 more boards drawn from the cards nobody holds. The
  same game in expectation with less noise: on the 8-max 20bb Octopi benchmark the same distance to a 100M-deal
  reference takes 1.45-1.9x fewer deals (1.2-1.5x less time; the key frequencies vary across seeds at 10M as much as
  with 1 runout at 30M), in push/fold about 3x fewer (2x less time); each deal costs 15-50% more CPU.
  `runouts: 1` is HRC's sampler; HRC mode (`THETA_COMPAT=hrc`) and postflop calculations always use 1.
  Reference: [solver reference](reference/solver.md), "Several runouts per showdown"; `results/mc_cache_2026-12-14.md`.
- A repeated `nash` (same arguments and seed) is answered from the solve cache (section 15, "Solve cache").
- `save` writes a `.hrcz` (HRC's format), or theta's `.theta` when the path ends in `.theta` or has no extension;
  `load`, `subtree_from`, `line_stats`, `bunching` and the exports read both (section 12, "Save formats").

**Exact postflop values instead of buckets** (`postflop: {"type": "realization"}`, CLI `--postflop realization`):
**Experimental:** on the 8-max 20bb ChipEV benchmark it is still further from Octopi than the bucket model (mean
gap 2.72 points per action with 6 averaged, smoothed rounds, 2.66 with 8 against the bucket model's 1.43; BB defends 53-60 %
against Octopi's 66-69 %), although the exact postflop values are right (BB realizes 0.72 vs a CO open, as in the
referee) and theta's BB is then close to a best response to its own ranges (results/realize2_2026-12-14). Use the
bucket model (`basic`) for study. How it works: the tree has no betting after the flop, and a pot that two players see the flop of with chips behind is valued by
exact heads-up postflop solves (theta-postflop) with the ranges the preflop solution brings there: each hand class gets
its postflop EV minus its check-down EV as a share of the pot (its equity realization). The preflop solve runs,
the values are computed from its ranges, and it runs again, `rounds` times, then the final `iterations` deals. Works
with a tree script too (its postflop functions are then not used).

    theta --json call nash '{"stacks":[20,20,20,20,20,20,20,20],"big_blind":1,"small_blind":0.5,"ante":0.125,
      "tree":{"type":"script","source":"..."},"engine":"monte_carlo","iterations":100000000,
      "postflop":{"type":"realization","flops":8,"rounds":2,"round_iterations":50000000}}'
    theta nash --engine mc --tree-script octopi.js --postflop realization --postflop-settings '{"flops":8}' ...
    # best settings so far (results/realize2_2026-12-14, about 50 min at 20bb on the M3 Pro):
    #   {"flops":8,"rounds":6,"average":true,"smooth":0.5,"max_spots":8,"round_iterations":30000000}

- Settings: `flops` per spot (default 8, drawn by weight from 44 flop classes; 44 = all), `rounds` (2),
  `round_iterations` (deals before each table computation; default `iterations`), `bets` (postflop tree of the
  solves: `{"flop":[33],"turn":[75],"river":[],"raise":[],"allin":true,"cap":2}` by default, % of the pot),
  `target_pct` (2) / `max_iterations` (60) per solve, `min_frequency` (0.002) and `max_spots` (16): the
  most frequent heads-up ends solved per round, the rest take the mean table of their kind; `damping` (0: each
  round's table is `(1 - damping) * new + damping * previous`); `average` (false; true: each round's table is the
  average of all rounds' so far, round r weighted r, and each round solves another draw of flops, so the average
  covers more of the 44: the fixed point of "tables from ranges, ranges from tables"); `smooth` (0-1, default 0:
  shrink each solved table toward a least-squares fit on hand features, equity against the opponent's range, pair,
  suited, ranks and gap, which removes part of the flop sample's per-class noise); `bets.donk` (leads of the player
  out of position on the turn and river; default the street's sizes); `floor` (0.002: every combo gets a postflop
  value), `cache_dir` (default `~/.cache/theta/realize`; a repeat run with the same hand, tree, model and settings
  reads the solves and skips them; with `average` or `smooth` it still samples each round, about 20 s; `rounds` is
  not part of the key, so a run with more rounds reuses the earlier rounds and solves only the new ones; `""` for no
  cache).
- Convergence: each round's line (and `realization.rounds[].change`, `frequency_moved`) says how far the tables moved
  (root mean square per class, share of the pot) and how much the ends' frequencies moved (% of deals) since the
  previous round.
- The output has `realization.rounds[]`: per end its players, pot, SPR, frequency, where its table came from
  (`solved`, `cached`, `kind mean`, `kind mean (multiway)`, `check-down`), and per player the check-down and postflop
  share of the pot and `R`.
- Pots of three or more players take the mean tables of the solved heads-up ends (out of position or last to act,
  by stack-to-pot ratio). Chip EV is exact; with ICM or bounties the pot share is applied in the model's units.
- Cost: one exact solve per flop per solved end, about 8-13 s per flop at 20bb on the M3 Pro (two flops at a time, about 0.7 GB each,
  each on every core): 8 ends x 8 flops is about 18 minutes per round; the check-down sampling itself is fast
  (50M deals in about 30 s). Results: `results/realize_2026-12-14`. Details: `crates/theta-realize/README.md`.

Reference: [solver reference](reference/solver.md), "Monte Carlo engine" and "Card abstractions".

## 9. Heads-up postflop solving

Exact heads-up postflop solving (no card abstraction), Pio-style trees, theta-postflop's DCFR engine. Every front end
has it: operations `postflop_solve`, `postflop_node`, `postflop_lock`, `postflop_locks`, `postflop_save`,
`postflop_load`, `postflop_close` and `upi` (CLI `theta postflop ...` and `theta upi`, HTTP, MCP).

**Solve** (`postflop_solve`): board (flop, turn or river), `pot`, effective `stack`, the two ranges, bet sizes, and
when to stop. The result has a `handle`: the solved tree stays in memory (server, MCP) until `postflop_close`.

    theta postflop solve --board Kh7d2c5s --pot 100 --stack 150 \
      --oop "AA,KK,AK,KQs,QJs,JTs,T9s,98s,76s" --ip "QQ-88,AQ,KQ,KJs,QJs,JTs" \
      --bet 50 --raise a --accuracy 1 --save turn.cfr

    theta --json call postflop_solve '{"board":"KcQd7h4s2c","pot":100,"stack":100,"oop_range":"KK,65s","ip_range":"QQ",
      "bets":{"river":{"bet":"100","raise":""}},"accuracy":0.5,"max_iterations":1000}'

- **Ranges:** Pio text (`"AA,KK:0.5,AhKh"`, or 1326 weights in Pio's hand order), HRC notation (`"22+, A2s+, KTo+,
  76s:0.5"`), `{"gtow": {...}}` (GTO Wizard, section 11) or `{"combos": [1326 weights]}`.
- **Bet sizes** (`bets`), like Pio's tree builder: per street (`flop`, `turn`, `river`) for both players, and per player
  (`oop`, `ip`) to override: `bet` (% of the pot), `raise` (% of the pot after calling), `donk` (OOP leading into the
  previous street's aggressor); `"a"` adds an all-in, `""` none. Default `bet "33,75"`, `raise "60"`. Also `cap`
  (bets + raises per street), `allin_threshold` (Pio's add-all-in threshold). CLI: `--bet`, `--raise` for every
  street, `--bets JSON` for the rest.
- **Stopping:** `accuracy` (exploitability in % of the pot, default 0.5), `max_iterations` (1000). `threads` (0 = every
  core), `memory_mb` (refuse a tree that needs more). As an HTTP job (`POST /api/jobs/postflop_solve`) the progress has
  `iterations`, `exploitability_pct` and `ev` after every check; cancelling returns the tree as it is.
- **Result:** `game_value` (each player's chips of the pot), `exploitability` / `exploitability_pct`, `best_response`,
  `iterations`, and `root`: the node report below.
- **Algorithm:** `algorithm: "theta"` (default) is theta's fast DCFR kernel; `"auto"`, `"v4_small"`, `"pio_cfr"`, ...
  are PioSOLVER's algorithms as theta-upi emulates them (the same numbers as the `theta-upi` program).
- **Memory: the suit-isomorphic tree** (`isomorphic`, default true, algorithm `"theta"` only): a turn or river card
  whose suit is interchangeable with a lower one (same board ranks in both suits, both ranges symmetric under the swap)
  is not built; it is read through its twin with the suits swapped. Same results as the full tree (game values,
  exploitability, every node and hand, every card), less memory: a monotone flop about a third of the full tree, a
  two-tone flop about 60 %, a rainbow flop the same (peak RSS through `theta postflop solve`, 75 % + all-in, BB defend
  vs BTN open: Ks7s2s 1.92 -> 0.36 GB, Ks7s2h 1.92 -> 0.74 GB, Kh7d2c 1.38 -> 1.19 GB; `results/iso_api_2026-12-14.md`). The tree stays reduced while you read nodes (`postflop_node`) and under a lock
  that treats suits alike (e.g. hand classes at a flop node). It is expanded to the full tree (the full tree's memory
  from then on) by a lock on one runout or one that treats suits differently (`AhKh` but not `AdKd`, or a frequency
  lock that splits a class), by `save` / `postflop_save` (the `.cfr` holds every card) and by a `upi` command that
  reads nodes in the spot's session. The estimate (`estimate_only`, the memory limit) counts the tree that is built:
  `memory_bytes` is the isomorphic tree's, `memory_bytes_full_tree` the full one's; the result's `isomorphic` (and
  `tree.isomorphic`) says whether the spot's tree is still reduced. `isomorphic: false` builds the full tree from the
  start (the Pio algorithms always do).
- **Payout models:** `equity` takes exactly `nash`'s JSON (section 6): `chip_ev` (with `rake`), `icm`, `mtt_icm`,
  `fgs`, `satellite`, each with `bounty` (`knockout`, `progressive`). `table` gives the stacks: `stacks` (OOP's and
  IP's chips behind, default `stack` each), `other_stacks` (players not in the hand; they keep their stacks), and
  `big_blind` / `small_blind` / `ante` for FGS. Seat order for a progressive bounty's `bounties`: OOP, IP, others.
  Every terminal's end state is valued once by theta-core (the same valuation as preflop) and the engine solves the
  general-sum game; values are then in payout units (`units: "payouts"`), and `gain` gives each player's
  best-response gain. Assumption: each of the two players starts the hand with its chips behind plus half the pot.

      theta --json call postflop_solve '{"board":"KcQd7h4s2c","pot":100,"stack":100,"oop_range":"KK,65s","ip_range":"QQ",
        "bets":{"river":{"bet":"100","raise":""}},"equity":{"model":"icm","payouts":[50,50]},
        "table":{"stacks":[100,100],"other_stacks":[150]}}'

  On that bubble IP calls the all-in clearly less than under chip EV, a knockout bounty of 0 is the same as ICM, and a
  40 bounty makes IP call wider (tested in `crates/theta-api/tests/postflop_solver.rs`). Node, action and hand EVs
  (`postflop_node`) are in the model's units too (`ev_units: "payout"`), like game values, gains and strategies
  (`units: "payouts"`). Exploitability is then reported as a % of `pot_value`, what the pot is worth in $
  (half of each player's value of winning it over losing it), and `accuracy` stops on that.
- **Exact sizes:** Pio puts whole chips in the pot. theta does too while that keeps every size within 3%; otherwise
  (small pots in bb, e.g. 75% of a pot of 10) it builds the tree in hundredths of a chip, so the bet is 7.50 and its
  token `b7.50`.
- **Rake and live caps:** `rake: {fraction, cap, type}` (a postflop pot is always raked, fold or showdown),
  `caps: {max_bet, max_bet_total, max_raises_per_street, bet_increment, min_bet}` (theta-core's semantics: sizes above
  a cap become the cap, all-in only within it) and `cash: "wa-1-3"` / `"wa-3-5-10"` as in section 7.

- **Bunching** (`bunching`): the cards of the players who folded before the flop are not random (folded hands are
  weaker, so high cards stay in the deck a little more often). Name the folded players' folding ranges and every
  terminal is weighted by their chance of holding none of its cards (theta kernel only):

      theta --json call postflop_solve '{"board":"Kh7d2c5s9h","pot":550,"stack":1800,"oop_range":"...","ip_range":"...",
        "bunching":{"default":"8max","in_pot":["BTN","BB"],"depth_bb":20}}'
      "bunching":{"folded":[{"seat":"U8","range":"22-55,A2s-A8s,..."},{"seat":"SB","range":{"classes":[169 weights]}}]}
      "bunching":{"from_gtow":{"file":"full_8max_20bb.json","line":"F-F-F-F-F-R2-F-C"},"method":"exact"}
      "bunching":{"from_preflop":{"file":"hand.hrcz","node":"3","action":1}}

  `default: "8max"` takes theta's table (GTO Wizard custom trees, 8-max ChipEV, equal stacks, BB ante 1bb, 10-100bb):
  seats before the opener (the first of `in_pot`) folded when folded to, seats after it folded facing the open.
  `from_gtow` reads every `F` of a saved GTO Wizard line with the range that folds there; `from_preflop` every fold on
  the line of a solved preflop hand (`nash`'s save or a viewer save, `node` / `action` as the `bunching` operation),
  each folding range the product of that player's strategies along the line. `method`: `separable`
  (default; about 5x the time per iteration, error ~0.5% of the effect), `marginal` (~1-1.5x, ~5% of the effect on
  the weights, within 0.002bb of separable in every solve measured: the choice for flop roots), `exact` (a weight
  per hand pair and board, river and turn roots; refused over 2 GB). `counting`: `auto` (exact up to three folded
  players, 4 M sampled deals beyond), `exact` (groups of three), `{"groups": g}`, `{"samples": n}`. The estimate and
  the run report `bunching` (folded seats, method, counting, memory, build time). BTN vs BB at 20bb moves the BB's EV
  by about +0.04bb on a K-high river (`results/bunching_2026-12-14.md`). `postflop_solve_multiway` takes the same
  `bunching` (always the marginal model). Details: [theta-postflop's README](../crates/theta-postflop/README.md#bunching).

**Read any node** (`postflop_node`): by action line or Pio path.

    theta --json call postflop_node '{"handle":"pf1","line":"check, bet 50, call, Ah"}'
    theta postflop node turn.cfr --line "x, x, Ah, bet 75"

Line items: `x`/`check`, `c`/`call`, `f`/`fold`, `bet 33` / `raise 60` (the size nearest that % of the pot),
`b120` (Pio token: to 120 chips invested since the start), `allin`, a card at a chance node; or a Pio path
`r:0:c:b50:c:Ah`; `""` is the root. A decision reports who acts, `pot`, `to_call`, `actions` (label, `frequency`,
`ev`, size), `grid` (per hand class of the player to act: `combos`, `strategy` in action order, `ev`, `equity`,
`action_ev`), and both players' `combos`, `ev`, `equity` and per-class range. `hands: true` adds every hand. A
chance node lists the `cards`. EVs are Pio's: chips won from the pot minus chips put in after the start of the spot.

**Node locking** (`postflop_lock`) locks a decision, solves again (the rest of the tree adapts; as a job with
progress) and returns `before` / `after` game values and `compare` (each action's frequency and EV, each player's EV
at the node, before and after):

    theta --json call postflop_lock '{"handle":"pf1","line":"","strategy":{"all":[0,1]}}'           # every hand: 2nd action
    theta --json call postflop_lock '{"handle":"pf1","line":"","strategy":{"KK":[1,0],"AhKh":[0.5,0.5]}}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","ranges":{"bet 100":"KK","check":"65s"}}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","frequency":{"action":"bet","frequency":0.3}}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","strategy":{"KK":[0,1]},"partial":true}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","unlock":true}'
    theta --json call postflop_locks '{"handle":"pf1"}'
    theta postflop lock turn.cfr --line "" --strategy '{"all":[0,0,1]}' --save turn-locked.cfr

- `strategy`: action frequencies (in `postflop_node`'s action order) per `all`, hand class (`AKs`, `AK`, `QQ`) or hand
  (`AhKh`), the more specific winning; or `combos`: all 1326 x actions numbers.
- `ranges`: a range per action; `frequency`: one action's overall frequency, filled by EV as GTO Wizard does (the
  hands with the highest EV of that action over their best alternative take it first).
- `partial: true` locks only the hands named (Pio's `combo_lock_node`); otherwise the whole node is locked and hands
  not named keep their solved strategy.

**Study tools** (GTO Wizard / Pio style; on any open spot, `handle` or `file`):

    theta --json call hand_categories '{"board":"Kh7d2c","range":"KK,AK,QQ,87s"}'      # made hands and draws
    theta --json call postflop_study '{"handle":"pf1","line":"check","buckets":[0.75,0.5,0.25]}'
    theta --json call postflop_quiz '{"handle":"pf1","line":""}'                       # deal a hand
    theta --json call postflop_quiz '{"handle":"pf1","line":"","hand":"AhKd","action":"Check"}'
    theta --json call postflop_report '{"spot":{"pot":6,"stack":97,"oop_range":"...","ip_range":"..."},"flops":"quick","estimate_only":true}'

- `hand_categories`: every combo's made hand on a board, counting only what the hole cards add (straight flush,
  quads, full house, flush, straight, set, trips, two pair, overpair, top pair with top / good (2nd-3rd best unseen
  rank) / weak kicker, pocket pair below top pair, middle pair, weak pair, ace high, king high, nothing) and its
  draws on the flop and turn (flush draw, nut flush draw, open-ended = 2+ ranks complete a straight, gutshot, combo
  draw = flush + straight draw, backdoor flush on the flop, overcards); with `range`, the range's breakdown (combos,
  share) by category, draw and coarse group. The categoriser is theta-core's `categories` (checked by brute force:
  every next card dealt).
- `postflop_study`: at a node, for both players: the equity graph (`curve`: every combo sorted by equity, with `x` the
  share of the range up to its middle, its equity, EV, class, category and draws), equity buckets (`buckets`
  thresholds, default strong ≥ 75 %, good 50–75, weak 25–50, trash < 25) and the categories (`made`, `draws`,
  `groups`) with each one's combos, share, equity and EV, plus how often the player to act takes each action in it
  (`strategy`, in `postflop_node`'s action order); `advantage` (equity, share of nutted hands ≥ `nut_equity` (0.9),
  share in the strongest bucket) and `summary`, the node in a few sentences (range and nut advantage, the mix,
  polarised or linear betting, which categories bet most). Equity is against the other range at the node by showdown.
- `postflop_quiz`: the trainer. Without `action` it deals a hand from the range of the player to act (by weight;
  `seed` repeats a deal) with its category and equity; with `action` (index, label or token) it returns the solver's
  `strategy` and `action_ev` for the hand and `grade`: the frequency of the choice, `ev_loss` against the best EV
  action (and in % of the pot), and a verdict: best (the top EV action played 5 %+, or any action played 50 %+), good
  (25 %+), ok (5–25 %), close (rarer but loses < 1 % of the pot), mistake.
- `postflop_report`: an aggregate flop report. `spot` is `postflop_solve`'s arguments without `board` (defaults here:
  `accuracy` 1.5, `max_iterations` 300, bets flop 33/75 %, turn and river 75 %, no raises); `flops`: `"flops44"`
  (44 flops weighted to stand for all 22100: by high card, pairing, suits, connectedness), `"quick"` (13 of them) or a
  list (`["Kh7d2c", ...]` or `[["Kh7d2c", 3], ...]`); `limit` the first N. Each flop is solved in turn (one tree in
  memory) and gives OOP's first action and IP's reply to a check (the c-bet when IP raised preflop), both equities;
  `overall` and `groups` average them by weight, by high card, pairing, suits and connected / disconnected.
  `estimate_only` times the first flop and multiplies; as a job the progress has `status` ("flop 3/13 Kc9d5h"),
  `fraction`, `remaining_s` and `partial` (the rows so far); a cancelled job returns the flops done. Reports are cached
  in the server's memory by spot and flops (`cached: true`; `refresh` solves again).

**Save and load:** `save` on `postflop_solve`, or `postflop_save`, writes by the file's extension:
- `.theta` (or no extension): theta's own save. The settings (board, ranges, sizes, rake, caps, payoffs) are inside
  the file, and every regret and strategy sum and strategy lock of the (isomorphic) tree, compressed: `postflop_load`
  gives back exactly the solved spot (same strategies, same game values) and can solve on. `"precision":
  "strategy16"` keeps only the average strategies in 16 bits (several times smaller; for looking).
- `.cfr`: Pio's format (strategies in 16 bits) and `<file>.theta.json` (the settings); an isomorphic spot is expanded
  to the full tree first. Loading gives the strategies within 16/64800 per action (before 2026-12-14 a loaded `.cfr`
  played every non-argmax action at about 50%; fixed).

`postflop_load` reads either (`resolve: true` solves it again from the saved settings for the exact tree);
`postflop_node` takes `file` instead of `handle`.

    theta call postflop_save '{"handle":"pf1","save":"turn.theta"}'
    theta call postflop_load '{"file":"turn.theta"}' 

**Any Pio command** (`upi`): theta-upi's interpreter, in a new session or an open spot's (`handle`); `keep: true` keeps
a new session open for later calls and `postflop_node`.

    theta --json call upi '{"handle":"pf1","commands":"show_children r:0\ncalc_ev OOP r:0:c"}'
    theta upi < tools/upi-harness/scripts/river_polar.upi        # as theta-upi does
    theta-upi < tools/upi-harness/scripts/river_polar.upi

A UPI script sets the board, pot, stacks, ranges and bet sizes, builds the tree, solves and queries it (`set_board`,
`set_pot`, `set_eff_stack`, `set_range`, `set_bet_sizes`, `build_tree`, `go`, `wait_for_solver`, `show_strategy`,
`calc_ev`, `lock_node`, ...; `help` lists all). Pio's preflop tables ship in `re/bin/`. On a server confined to a
directory, the file commands (`dump_tree`, `load_tree`, ...) are confined too and `load_script` / `stdoutredi` are
refused.

**GUI:** a postflop page at `/postflop/` of `theta-server` (spot form, solve with progress, strategy grid, node
navigation; being reworked by the GUI stream).

Accuracy: solves stop at a target exploitability: % of the pot under chip EV (zero-sum), % of the two players'
equity under a tournament model (general-sum; each player's `gain` too). Known limits: Pio's own `set_icm` / `set_icm_point` UPI commands are not ported (use `equity`); saved `.cfr` files
store 16-bit strategies and load only with the settings they were built with (theta's `.theta.json`, or the same UPI
settings before `load_tree`); a `.cfr` does not record tournament payoffs or strategy locks (`resolve: true` rebuilds
from the settings, payoffs included, not locks). A `.theta` save records both.

**Engine knobs** (theta-postflop, details in [crates/theta-postflop/README.md](../crates/theta-postflop/README.md)):
threads (results do not depend on the count); 16-bit compression (half the memory, same speed and convergence); the
suit-isomorphic build (`Game::with_options`: turn and river cards of interchangeable suits built once, exact; a
monotone flop ~3.4x and a two-tone flop ~1.6x less memory; theta-check and `postflop_solve` use it; a UPI session
builds the full tree unless `Session::set_isomorphic_build`, and expands a reduced tree before any command that reads
nodes); the Apple GPU (below); an
estimate before solving (nodes, memory with and without compression, seconds per iteration, iterations and time to
the target, whether it fits in RAM: memory within ~10 %, time +-50 %); rake on folds too or on showdowns only;
live-game bet caps (max bet / raise increment, max street total, bet + N raises, bet increments, min bet); node locks
on a whole decision or on chosen combos, with solving continuing after a lock change; per-terminal payoffs (ICM,
bounties) with per-player exploitability.

**CFR variant and pruning** (theta-postflop `Game::set_cfr_variant` / `set_pruning` / `set_kernel_options`, then
`iterate`; or `Game::iterate_with` / `Game::solve_with` with `kernel::KernelOptions`; CPU kernel only, the GPU ignores them;
theta-check: `THETA_CHECK_VARIANT=dcfr|dcfr-pf|linear|dcfr+|pcfr+|pdcfr+`, `THETA_CHECK_PRUNE=1`;
`postflop_solve` parameters `"cfr_variant"` (default `"dcfr"`) and `"prune"` (default false), algorithm `"theta"` only;
a `"device": "gpu"` solve with either falls back to the CPU with `run.device_note`). The default stays DCFR (alpha 1.5, beta 0, gamma 2), the fastest to every target
measured across river, turn and flop spots when deep targets count. `dcfr-pf` (postflop-solver's schedule) needs
8-12 % fewer iterations to 0.3-0.5 % pot but more below 0.1 % and can stall on tiny spots; `linear` and `dcfr+` are
no better; `pcfr+` / `pdcfr+` need about twice the iterations on real spots. Regret-based pruning (`prune`: skip
actions no hand plays at the traverser's decisions, revisit everything every 10th iteration) saves 8-16 % of the
work per iteration on a turn but slows convergence below 0.1 %; off by default. Exploitability is always measured
by an exact, unpruned best response, so a reported target is met. Tables: `results/kernel_2026-12-14.md`.

**GPU** (`device`, macOS, a theta built with the GPU: `cargo build --release -p theta-cli -p theta-server --features
gpu`): `"device": "auto"` (default) solves on the GPU only where it measured faster than the 11 CPU cores, which is
exact bunching (`"bunching": {..., "method": "exact"}`: 8x faster on a river, 4.7x on a turn); chip EV and tournament
payoffs stay on the CPU, which is as fast or faster for them (`results/finish_2026-12-14.md`). `"gpu"` forces the GPU
for any tree it supports (chip EV with rake, ICM / bounty payoffs, exact bunching; the full tree, about 3x its CPU
memory); locks, separable or marginal bunching, Pio's algorithms, or a theta built without the feature fall back to the
CPU, and `run.device_note` says why. `"cpu"` never uses it. `run.device` reports where the solve ran; a lock after a
GPU solve re-solves on the CPU. Same results as the CPU to float noise (tests `crates/theta-api/tests/gpu.rs`).

    theta --json call postflop_solve '{"board":"Ks7d2c5h9s","pot":100,"stack":150,"oop_range":"...","ip_range":"...",
      "bunching":{"default":"8max","in_pot":["BTN","BB"],"depth_bb":20,"method":"exact"},"device":"auto"}'

## 10. Multiway postflop solving

Exact-cards postflop solving for 3-way pots (2-way and 4-way work too; 4-way ICM only with small ranges): crate
`theta-multiway` ([its README](../crates/theta-multiway/README.md) has the full schema, algorithm and limits). No card
abstraction: every combo is its own hand and card removal between all players (folded ones included) is exact.
Unequal stacks with side pots, rake, live bet caps, node locks, and every payout model of section 6 (ChipEV, ICM, MTT
ICM, FGS, knockout and progressive bounties) through theta-core's hand-end valuation. Algorithm: Discounted CFR over
vectors of hands (as the heads-up engine), with an exact three-way showdown evaluation; external-sampling MCCFR is
available for comparison (`"algorithm": "mccfr"`).

Operation `postflop_solve_multiway` takes that JSON (plus `cash`, a preset that fills `rake` and `caps`, section 7);
`estimate_only: true` first gives the memory and time:

    theta --json call postflop_solve_multiway @spot.json
    theta --json call postflop_solve_multiway '{"board":"Kc Qd 7h 4s 2c","pot":30,"players":[{"name":"A","stack":40,"range":"KK,QQ,AK,65s"},{"name":"B","stack":100,"range":"AA,KK,AK,KQ"},{"name":"C","stack":70,"range":"QQ,TT,AQ,KJ"}],"bets":{"bet":[50],"raise":[],"allin":true},"estimate_only":true}'
    cargo run --release -p theta-multiway --example solve -- spot.json        # the crate's own runner

`bunching` takes section 9's forms (e.g. `{"default":"8max","in_pot":["CO","BTN","BB"],"depth_bb":100}`); multiway
always uses the marginal model (each live hand weighted by the folded players' card removal; the interactions between
the live hands' cards are left out, about 5-10 % of the effect), and the result reports `bunching`.

A 3-way single-raised pot on the river (100bb, CO opens 2.5, BTN and BB call, SB folds; BB ante 1bb posted on top of
the stack, so the pot is 9bb and everyone has 97.5bb behind; every player's full preflop range; file
`results/multiway_2026-12-14/river_srp3.json`):

```json
{"board": "Ks 8d 4c 7h 2s", "pot": 9,
 "players": [{"name": "BB",  "stack": 97.5, "range": "99-22,A9s-A2s,K9s-K2s,..."},
             {"name": "CO",  "stack": 97.5, "range": "99-22,ATs-A2s,KTs+,..."},
             {"name": "BTN", "stack": 97.5, "range": "TT-22,AQs-A6s,KTs+,..."}],
 "bets": {"bet": [33, 75], "raise": [100], "allin": true}, "cap": 3, "round_to": 0.1,
 "iterations": 300, "check_every": 50, "target_exploitability": 0.3}
```

Result (250 iterations, 255 decisions, 1 MB): EV BB 2.32, CO 2.94, BTN 3.75 bb (they add up to the 9bb pot), and each
player's best-response gain 0.14 / 0.20 / 0.29 % of the pot.

- **Players** in postflop action order (first to act first): `name`, `stack` (behind), `range` (any syntax of section 3,
  or 1326 weights), optional per-player `bets`, `invested` (preflop chips, for bust-out accounting), `seat`.
- **Bets:** `{"bet": [% pot], "raise": [% pot after calling], "allin": true}` for every street, or per street
  (`flop`, `turn`, `river`); `cap` (bets + raises per street), `allin_threshold`, `round_to` (bet totals rounded to
  this many chips; default 1, use 0.1 for stacks in big blinds).
- **Cash games:** `rake: {"fraction": 0.05, "cap": 3}` (each pot, main and side, raked with the per-hand cap shared, so
  about fraction x the contested pot up to the cap; a postflop pot is always raked, uncontested too) and
  `caps: {"max_bet": 300, "max_raises_per_street": 3, "bet_increment": 1, "min_bet": null, "max_bet_total": null}`
  with section 7's meaning (Washington: bet + 3 raises, $300 max wager).
- **Tournaments:** `equity` exactly as for `nash` (section 6); `others` (stacks of the seats not in the hand) or
  `table_stacks` + each player's `seat`; bounty lists in table order. Example:
  `"equity": {"model": "icm", "payouts": [40,25,15,10,6,4], "bounty": {"type": "progressive", "bounties": [10,10,10,10,10,10]}},
  "others": [20, 15, 50]`. EVs are then in the payout unit.
- **Node locks:** `locks: [{"line": "x-b3", "player": "CO", "strategy": {"x": "AA,KK", "b9": "QQ"}, "combos": null,
  "until_iteration": null}]`. `line` is the action path (`x` check, `c` call, `f` fold, `b<total>` bet/raise to that
  street total, `/Kh` a dealt card), joined by `-`. Each combo's weights over the actions are normalised; only the
  combos given (or `combos`) are locked, the others keep learning; `until_iteration` lifts the lock and the solve
  continues.
- **Stopping and resources:** `iterations`, `target_exploitability` (% of the pot, chip EV), `check_every`,
  `threads`, `algorithm` (`dcfr` default, `dcfr-pf` (postflop-solver's schedule: ~25% fewer iterations on the turn
  benchmark, but it can stall on small spots), `cfr+`, `pcfr+`, `linear`, `vanilla`, `mccfr`), `memory_limit_mb` (default: a quarter of the
  RAM on macOS, half the available memory on Linux; a solve over it is refused before allocating, with the estimate),
  `compress` (16-bit regrets and strategy sums, half the memory, same speed: on by default; `false` for f32, `"auto"`
  for f32 unless only 16-bit fits, the default with `mccfr`).
- **Estimate first:** `"estimate_only": true` returns `nodes`, `bytes` / `memory_mb`, `fits_in_memory` and `est_seconds`
  without solving. The turn benchmark (`results/multiway_2026-12-14/turn_srp3.json`): 26,169 nodes, 26 MB in 16-bit, about 1.9 s CPU per
  iteration; a rainbow flop with one bet size and full preflop ranges (363 / 188 / 145 combos): 1.9 GB in 16-bit,
  about 120 CPU s per iteration (monotone: 0.55 GB, 33 s).
- **Output:** per player `ev` (chip EV: net chips, final stack minus the stack at the flop), `best_response_gain`
  (and `_pct_pot`), optional `hand_evs`; `nodes`: every first-street decision with `frequencies` (weighted by the
  acting player's range at that node) and `range_combos`, and at depth < `detail_depth` per-combo `strategy` and `hand_ev`,
  per-hand-class `classes` (strategy and EV) and each player's `ev` at the node; `lines`: the same full report for each path given in `"lines": ["x-x-x-/Ah-b4"]` (any
  street); `convergence`, `iterations`, `seconds`, `cpu_seconds`, `memory_mb`.

**Reading the exploitability.** Heads-up, CFR converges to a Nash equilibrium and one exploitability number says how far
away it is. With three players there is no such guarantee: CFR's average strategies converge to a coarse correlated
equilibrium, which need not be a Nash equilibrium. theta therefore reports, **per player, how much that player would
gain by switching to a best response while the other two keep their strategies** (computed exactly). Small numbers
for all three (a few tenths of a percent of the pot) mean nobody can profit much by deviating alone: a usable
equilibrium. A gain that stays high while iterating means the solution is not a Nash equilibrium for that player;
treat its strategy with care. The gain does not measure what two players could gain by colluding.

**Save and open** (`.theta`, theta's own format, kind multiway): `"save": "spot.theta"` on `postflop_solve_multiway`
writes the arguments (cash preset and bunching included) and every regret and strategy sum and lock of the solved
game, compressed (`"save_precision": "strategy16"`: only the average strategies in 16 bits, smaller, for viewing).
`postflop_load_multiway` rebuilds the game from the file's arguments, puts the numbers back (exact: the same
strategies, EVs and gains as the solve that wrote it) and returns the same report; `iterations` solves on that many
more, `lines` / `hand_evs` / `detail_depth` choose what to report, `save` writes it again. `postflop_load` on a
multiway file says to use `postflop_load_multiway`.

    theta --json call postflop_solve_multiway '{"board":"Kc Qd 7h 4s 2c", ..., "save":"three.theta"}'
    theta --json call postflop_load_multiway '{"file":"three.theta","lines":["x-x"]}'
    theta --json call postflop_load_multiway '{"file":"three.theta","iterations":200,"save":"three-more.theta"}'

Limits: turn trees are ~45x a river tree and flop trees ~2000x (flops: one bet size; full preflop ranges fit (rainbow
1.9 GB, monotone 0.55 GB); a monotone flop reaches 0.7 % / 0.2 % of the pot max gain in ~6 / ~12 minutes on an idle
M3 Pro, a rainbow one ~3.5x that, `results/engine2_2026-12-14.md`;
two sizes on a rainbow flop need ~11 GB); ICM solves
take about 1.4x the CPU of chip EV; suit-isomorphic cards are solved once (`isomorphism`, on by default, off with locks); 4-way chip-EV pots use an exact
conditioned showdown (a 4-way river with 90-470 combos per player: 40 s for 100 iterations), 4-way ICM a brute-force one (small ranges only). Benchmarks: `results/multiway_2026-12-14.md`.

## 11. GTO Wizard ranges

`theta_library::gtow` reads three forms:

- **Text** as GTO Wizard copies it: `"AA:1,AKs:0.5,AsKd:0.25"` (class or combo weights; shorthand like `KQo+` works).
- **Per-combo arrays** (1326 numbers) from GTO Wizard's solution data, in GTO Wizard's combo order (theta's own).
- **Saved trees** in the `kk/1` format (spots keyed by action line, per-class action frequencies): any player's
  range at any spot, e.g. the BB's range after `R2-C`.

Operation `gtow_range` gives the 1326 per-combo weights, the per-class mean and range text; `postflop_solve` takes the
same source as a range (`{"gtow": {...}}`, section 9):

    theta --json call gtow_range '{"range":{"text":"KK,65s:0.5,AsKd"}}'           # 9 combos
    theta gtow-range --file tree.json --line R2-C --actor BB
    theta gtow-range --combos strategy.json                                     # 1326 numbers

## 12. Saved hands, exports and analysis

| Task | Operation (CLI) |
|---|---|
| Open a saved hand, sample more | `load` (`theta load`) |
| Convert between `.hrcz` and `.theta` | `convert` (`theta convert`) |
| Solve from a postflop decision of a saved hand | `subtree_from` (`theta subtree-from`) |
| Hands filtered by EV edge, EV graph | `filter_by_edge`, `ev_graph` |
| Line statistics (VPIP, c-bet, ...) by playing the solution | `line_stats` (`theta line-stats`), `line_stats_control` |
| Cards left after a line (bunching) | `bunching` (`theta bunching`) |
| Hand histories from a solution | `hand_histories` (`theta histories`) |
| A heads-up flop for a postflop solver | `pio_export` (`theta pio-export`) |
| HRC's JSON export | `json_export` (`theta json-export`) |
| Rebuild the arguments of a saved hand | `hand_config` |
| Rename, duplicate | `rename_hand`, `duplicate_hand` |
| More postflop strategy data, other abstraction | `add_postflop_data`, `change_abstraction` |

**Save formats.** Every operation that reads a saved hand opens HRC's `.hrcz` / `.hrcv` and theta's `.theta` (told
apart by content). Writing goes by the extension: `.hrcz` for HRC's format (HRC opens it), `.theta` or none for
theta's (the GUI's Save writes `.theta` by default; section 14). A `.theta` holds the same settings, tree and numbers, zstd-compressed in chunks with an index: about a
quarter of the size (a 6-max 20bb Monte Carlo hand: 75 MB `.hrcz`, 18 MB `.theta`), read as fast, and a node is
read without the rest (`load --node`, lazy views). `theta convert` converts either way; `.hrcz -> .theta -> .hrcz`
gives back the identical file. `--precision strategy16` keeps only each bucket's average strategy in 16 bits (7 MB
for that hand): for viewing; it cannot become a `.hrcz` again, and sampling more from it starts the regrets anew.

    theta convert spot.hrcz spot.theta                      # operation `convert`
    theta convert spot.theta spot.hrcz                      # back, for HRC
    theta convert spot.hrcz spot-view.theta --precision strategy16
    theta load spot.theta --node 120

A live hand (`/api/live/<id>/save`) takes `"precision": "strategy16"` too (a `.theta` path). Postflop: `.theta` or
Pio's `.cfr` (section 9); multiway: `.theta` (section 10).

Reference: [solver reference](reference/solver.md) ("Save files", "theta's save format", "Hand views and node commands") and
[structures, ranges and exports](reference/structures-ranges-exports.md).

## 13. Hand histories

    theta import hands.txt                          # PokerStars, GG, Winamax, iPoker, 888, ... (14 sites)
    theta review hands.txt --icm 50,30,20           # hero's push/fold decisions against Nash ranges

Operations: `import_hands` (each hand with the `nash` arguments to solve it), `review_hands`, `tracker_import`
(HM2/PT4 queries). Reference: [hand histories](reference/hand-histories.md).

## 14. GUI, HTTP API and MCP server

    theta-server                       # web GUI + HTTP API at http://127.0.0.1:8787/
    theta-server mcp --root DIR        # MCP server on stdin/stdout (Claude Code, Claude Desktop, ...)
    theta-server http --root DIR       # HTTP API only

### Desktop app

The same GUI in its own window, with its own built-in server (Tauri 2; macOS, Windows, Linux):

    cd crates/theta-desktop
    cargo install tauri-cli --version "^2"     # once
    cargo tauri build                          # macOS: target/release/bundle/macos/theta.app (about 26 MB)

Open `theta.app` like any Mac app. The data files are compiled into it, so the app can be moved or copied anywhere. Unsigned builds: right-click, Open the
first time (macOS), or "More info, Run anyway" (Windows SmartScreen). Windows and Linux builds come from building on
those systems (or CI).

### The GUI

Start `theta-server` and open http://127.0.0.1:8787/: it opens the **theta app** (`/app/`). The top bar has
the pages (Preflop, Postflop, Ranges), the shortcut list (`?`), the theme (system, light, dark: `T`) and
"Other views" (Classic, Studio, Lab; your choice is remembered in this browser, `/?classic` forces Classic).
Everything runs in the server on your machine; files are read and written in its folder (`--root`).

**Preflop** (`P`). Left: the spot. Pick a preset (final table, money bubble, satellite bubble, PKO late reg; cash:
Washington 1-3, 3-5-10) or enter players, stacks in bb by seat, small blind, ante and who posts it (BB ante:
the big blind posts for the table; everyone; none; always from the stack), the payout model (Chip EV, ICM with
players left and the field's average stack, FGS, satellite seats) and bounties (PKO, KO, mystery), and the tree
(push/fold, exact; or a full tree, Monte Carlo). Cash: blinds, straddle, rake, cap and rule, max bet, raises per
street, open and 3-bet sizes. Press Solve (`⌘/Ctrl+Enter`); a full tree first shows its memory and asks when it
is big. While it runs: progress, elapsed and remaining time, Stop (`Esc`). Then:
- the line along the top: click a step to go back (`Backspace` one step, `Home` the first decision);
- the decision's actions as buttons with frequency and EV: click one, or press `1`–`9`, to follow it;
- the grid of the acting player's strategy: each hand split by action (most aggressive left, fold right), its
  height the hand's weight; the legend gives each action's frequency, combos and EV, and a click on an action shows
  it alone (`1`–`9` with the grid focused, `0` all); `H` switches the height, `C` copies the range or an action's
  range as HRC, Pio or GTO Wizard text; hover a hand for its actions and combos on the right, click to pin it;
- where a call closes the preflop betting heads-up with chips behind (cash and full trees), a "Flop after Call …"
  button opens Postflop with the pot, the effective stack and both players' ranges of that line (OOP and IP set by
  position, the rake carried over);
- on the right: node locking (Set a frequency: the hands with the largest EV gain take the action first, the last
  in part; Edit a range: paint the hands that take an action in the range editor; Unlock all), the ranges of the
  players who have acted (Edit opens one in the range editor), each player's equity before the hand and EV, and
  after a lock the change. Locks work on push/fold solves; full trees are locked in the classic interface.

**Open and Save** (Preflop and Postflop, buttons in the spot header). Save writes theta's own format (`.theta`) by
default: the dialog offers the other format of the page (HRC's `.hrcz` for a preflop hand, Pio's `.cfr` for a
postflop tree) and, for `.theta`, the precision (Exact f32: everything, solves on after opening; Small strategy16:
the average strategies in 16 bits, several times smaller, for viewing). A bare file name is in the theta folder. A
push/fold (enumerated) preflop solve is saved as its setup (`.json`), which solves again in seconds. Open takes
`.theta`, `.hrcz`, `.hrcv` (HRC's viewer save) and `.cfr`, and a recent file from the list: a preflop hand opens on
Preflop and a postflop tree on Postflop, whichever page you opened it from (a multiway `.theta` is refused with a
pointer to `postflop_load_multiway`). The start page lists the recent files under Continue. The format and precision
you chose are remembered in this browser. Classic and Studio save `.theta` by default too (Classic: "theta Save",
"theta Strategies (16-bit)", HRC's "Complete Save" / "Viewer Save" / "Hand Config"; Studio: a name ending in `.hrcz`
writes HRC's format) and open `.theta` everywhere they open `.hrcz`.

**Postflop** (`F`). Build the spot: board (click cards, type "Kh7d2c", or Random flop), pot and effective stack in bb,
OOP and IP ranges (click the mini grid to edit, Paste HRC/Pio/GTO Wizard text, or From preflop: a player's range
at the node you last looked at in Preflop), bet sizes per street (% of the pot, "a" all-in; presets with their memory at 100 bb:
single-raised pot ≈ 0.75 GB, SRP with a 60% flop raise or two flop sizes ≈ 1.3 GB, 3-bet pot, simple ≈ 0.3 GB), bets and raises per street, rake or a Washington preset, Chip EV or ICM
(payouts, other stacks), accuracy (% of the pot), iterations and threads. The tree's memory is shown under the
form as you type; a tree over 1 GB or half the free memory asks before it runs. Solve, then browse as in Preflop;
at a chance node pick the turn or river from the deck and step through cards with `←` `→`. Under the grid, every
combo with weight, equity, EV and each action's frequency, sortable by any column and narrowed to the pinned hand.
Lock a node (`L` locks it as it is; Set frequencies fills the overall frequencies per combo by EV; Set <hand>
gives one hand class a mix; Unlock): the spot is solved again and the game values before and after are shown; step
on to see how the other player adapted.

**Study tools** (Postflop and Preflop):
- *Study this node* (under the postflop grid): **Summary** (the node in words; range and nut advantage of OOP and IP),
  **Equity graph** (each player's combos sorted by equity, x = share of the range; EV view; hover for the combo,
  its class, category, equity and EV of both players), **Buckets** (strong/good/weak/trash, thresholds editable:
  each bucket's share of both ranges and the player to act's strategy in it), **Hand categories** (made hands and
  draws, same columns). Click a bucket, category or draw to show only those combos on the grid, in the hand panel
  and in the combo table (the pill above the tabs clears it).
- **Quiz** (`Q`, Preflop and Postflop): a hand dealt from the range of the player to act; pick an action (click or
  `1`–`9`); the solver's mix, each action's EV, your EV loss and a verdict, `Space` for the next; the session score
  is kept in this browser (Reset score). Postflop it deals combos (and respects a study filter: quiz yourself on
  flush draws only); preflop it deals hand classes (every combo of a class plays alike).
- **Flop report…** (Postflop, spot header): the spot of the form on 13 or 44 flops with a small tree; Estimate time
  first, then Run: progress per flop, the table fills as flops finish; averages by texture with stacked bars; click
  a flop to put it on the board; CSV export. Reports are cached by the server.
- **Side by side** (`V`, in the grid toolbar): another player's range beside the strategy grid (the opponent
  heads-up; preflop multiway, pick the player), hover synchronised between the two grids.
- **Combos** display (grid menu): each cell split into its combos (2x2 suited, 3x2 pairs, 4x3 offsuit), each drawn
  with its own strategy and weight, so suit and blocker effects show at a glance; the hand panel lists every combo
  with its strategy bar, weight and EV (preflop every combo of a class is the same).
- **EV in cells** (`E` on the grid, toolbar toggle, on by default): each hand's EV in the bottom-right corner of its
  cell in the Strategy display, in the node's unit (bb, or $ under ICM and bounties), when cells are at least 46 px
  (never in the small grids).
- **CSV** above the combo table downloads the combos shown (hand, weight, equity, EV, each action).

**Ranges** (`R`), the range editor. Drag over the grid to paint at the brush weight (100/75/50/25 %, `1`–`4`, or a
custom %), `E` the eraser, `B` the brush; clicking a hand that already has the brush weight removes it.
Right-click (or Alt-click) a hand to set its suit combos one by one; suit filters (only ♠, no ♥, ♦♦ suited) work
on that hand or the whole range. Select by rule (pairs, suited, offsuit, broadways, suited connectors, connectors,
suited gappers, Ax, invert) or the top X% (live % and combos). The text box follows the grid and the grid follows
the text (HRC "22+, A2s+, KTo:0.5", Pio "AA,AKs:0.5,AsKd", GTO Wizard text or a 1326-number array). Import from a
GTO Wizard saved tree (file in the theta folder, line, player) or from a solved node; copy as HRC, Pio or GTO
Wizard text; save to and load from `theta-ranges.json` (folders with "/", search); undo/redo (`⌘/Ctrl+Z`,
`⇧⌘/Ctrl+Shift+Z`); compare with a second range (right-click a saved range, or paste one): both, only this, only the
other. A link `#/ranges?range=<text>` opens a range. The same editor opens wherever a range is an input.

### HTTP and MCP

- MCP: every operation is a tool with the same name and schema. Add it to Claude Code with
  `claude mcp add theta -- /path/to/theta-server mcp --root ~/theta`.
- HTTP: `POST /api/<operation>`; long solves as jobs (`POST /api/jobs/<operation>`, poll `GET /api/jobs/<n>`, cancel);
  hands kept in memory with `/api/live`.
- The server has no authentication and listens on localhost only.

Reference: [agents.md](agents.md) and [server and GUI](reference/server-and-gui.md). GUI design: [GUI.md](GUI.md).

## 15. Speed: threads and memory

**One thread setting.** Every parallel part of theta takes its thread count from one place
(`theta_core::resources`): the enumerated and Monte Carlo preflop solvers, end valuation, FGS, DE-ICM, hand reviews,
hand histories and line statistics, the heads-up postflop kernels, theta-upi and the multiway solver.

| Setting | Where | Meaning |
|---|---|---|
| `threads` (any operation) / `--threads` (CLI) | per call | the thread budget of the whole call: nothing inside starts more threads (a `nash` with `threads: 4` and FGS uses 4 threads for FGS too). 0 or absent = the default below. 1 = repeatable single-thread Monte Carlo. |
| `THETA_THREADS` | environment of `theta`, `theta-server`, `theta-upi`, `theta-data` | the default when a call gives 0 or nothing (e.g. `THETA_THREADS=5` to leave the efficiency cores of an M3 Pro free, or to run two jobs side by side) |
| neither | | every core (`available_parallelism`: all P and E cores on Apple silicon; the cgroup quota in a container) |

theta-upi's `set_threads N` overrides it for its session, as in Pio. Monte Carlo hands out deals in batches of 1024
from a shared counter, so performance and efficiency cores both stay busy until the end.

**One memory setting.** `memory_mb` (`postflop_solve`, Monte Carlo `nash`), `memory_limit_mb`
(`postflop_solve_multiway`), `--memory-mb` (CLI `nash`, `postflop solve`): refuse a solve whose predicted memory is
above this many MB, before anything is allocated, with the estimate in the message. Default: `THETA_MEMORY_MB`
(environment), else half the memory available when the solve starts (`theta_core::sysinfo::available_memory`, which
counts container limits on Linux).

    THETA_THREADS=5 THETA_MEMORY_MB=4000 theta nash ... --engine mc --iterations 100000000
    theta nash ... --engine mc --threads 4 --memory-mb 2000

- **Estimate first.** `estimate_only: true` reports what a solve needs before it runs.
  - `postflop_solve`: `estimate` {`memory_bytes` (and `memory_bytes_compressed`), `available_memory`, `memory_limit`,
    `fits_in_memory`, `nodes`, `hands`, `seconds_per_iteration`, `est_iterations`, `est_seconds`, `est_seconds_range`,
    `threads`, `method`} from theta-postflop's estimate: the tree is counted, not built, nothing is allocated. Memory is
    within a few % of the measured peak; time about +-50% (more on a loaded machine). A normal solve gives the same
    estimate in its first job progress report and in `run.estimate`, and refuses a tree above the memory limit
    (`memory_mb`; default half the memory available) with the estimate in the message.
  - `postflop_solve_multiway`: `estimate_only` gives the tree size, memory and `est_seconds`; a solve over
    `memory_limit_mb` is refused.
  - Monte Carlo `nash`: `estimate_only` predicts the tree's size (bytes per street) and adds `estimate`
    {`memory_bytes`, `ram_bytes`, `memory_limit` (the limit a run enforces, above), `fits_in_memory`, `threads`,
    `est_seconds`, `est_seconds_range`, `method`}; the time is rough (dealt hands at about 175k per CPU-second,
    measured on one heads-up tree, scaled by players; a third to three times). A run predicts the same size first
    (about 0.2 s on an 8-max tree) and refuses a tree above the limit. The prediction covers the tree and the lookup
    tables (exact to the allocation); the process itself takes more (an 8-max 20bb tree predicted at 0.99 GB peaked
    at 1.7 GB resident), so leave room. The enumerated engine and FGS have no estimate yet.

      theta postflop solve --board Kh7d2c --pot 55 --stack 975 --oop "22+,A2s+" --ip "22+,A2s+" --estimate-only

- **FGS and ICM, batched.** FGS values the next hands breadth first: all the different hands at each depth are
  collected, then valued from the last depth up, each depth as one batch on every thread, with the threshold solver
  remembering values while the thresholds they depend on stay the same; the end states valued by ICM are valued 8 at
  a time side by side (`theta_core::equity::icm_many`), and under ICM and DE-ICM (MTT ICM with 100+ players at other
  tables) the ends of a tree are too. The numbers are the same to the last bit as the classic order of work, which
  stays selectable for comparisons: `THETA_FGS=classic` (FGS recursion as HRC does it), `THETA_ICM=classic` (ICM and
  DE-ICM's field one at a time), `THETA_ENDS=classic` (tree ends one at a time). Measured on final tables (push/fold): FGS
  depth 1 3-3.7x faster, depth 2 1.8-2.5x, depth 3 1.75x; MTT ICM with 1000 players at other tables 2x (most of it
  setting up DE-ICM's field); a little more memory (up to ~35 MB at 9 players depth 2) (`results/batch_2026-12-14.md`). No GPU path: Metal has no double precision, and single precision changed solved
  strategies beyond the 4th decimal in tests.
- CPU-tuned builds: `scripts/build-native.sh` (`.ps1` on Windows). Platform notes: [PLATFORMS.md](PLATFORMS.md).

### Solve cache

A question solved once is answered from disk the next time, instantly: `nash` (enumerated and Monte Carlo),
`postflop_solve`, `postflop_solve_multiway` and `postflop_report`, through any front end (CLI `theta call`, HTTP, MCP,
GUI). A hit returns the stored result with `"cached": true` and `"cache": {"key", "solved_at" (Unix seconds),
"solve_seconds" (the original solve time), "version", "compat", "provenance"}`; the text starts with "(cached: solved
... ago in ... s)".

    theta call nash @spot.json          # solves (e.g. 190 s) and stores
    theta call nash @spot.json          # answers from the cache in well under a second
    theta call nash '{..., "cache": false}'   # solves again (and replaces the entry)
    theta cache stats                   # entries, MB used of the limit, the directory
    theta cache clear                   # empty it

- **Same question** = the same operation with the same arguments after normalising: key order, defaults (an argument
  left out = its default written out), `20` = `20.0`, spaces in ranges. Arguments that cannot change the result are
  not part of it: `threads`, `progress`, `memory_mb` / `memory_limit_mb`, `estimate_limit`, `refresh`, `handle`,
  the `save` path. theta's version, the program build (a rebuilt `theta` starts a fresh cache) and the compat mode
  (`THETA_COMPAT`) are.
- **Solved trees.** `postflop_solve` keeps its tree in the cache (theta's `.theta` save): a hit opens it again as a
  session, under the call's `handle` or a new one, so `postflop_node`, `postflop_lock` and `postflop_save` work as after
  a solve. With `save` (a `.theta` path, or `.hrcz` / `.theta` for `nash`, `.theta` for multiway) the saved file is
  kept too, and a later hit writes a copy to the call's `save` path (`saved.from_cache: true`); a call that saves but
  whose entry has no file solves again. A `postflop_solve` with a `.cfr` save is not cached.
- **Monte Carlo** results are noisy, so the seed is part of the question (`seed`, default 1, as the solver uses): the
  cache answers only the same number of deals from the same seed. With `threads: 1` the stored result is exactly what
  a new run gives; with more threads it is an equivalent run of that seed (another run differs by sampling noise
  only). `cache.provenance` says which: `{seed, deals, runouts, threads, repeatable}`. For a fresh sample change the
  `seed` or pass `cache: false`; benchmarks that time repeated runs must do so too.
- **Not cached:** `cache: false`, `estimate_only`, `nash` with `save_viewer`, `export`, `json_export` or `pio_export`
  (files the cache does not keep), and errors. `postflop_report` with `refresh: true` solves again.
- **Where and how much:** `THETA_CACHE_DIR`, else `~/Library/Caches/theta` (macOS), `$XDG_CACHE_HOME/theta` or
  `~/.cache/theta` (Linux), `%LOCALAPPDATA%\theta\cache` (Windows). `THETA_CACHE_MB` (default 2048), and never more than a tenth of
  the free disk space (free + what the cache holds; `theta cache stats` shows both): after each store the least
  recently used entries go until the cache fits (a hit counts as a use). `THETA_CACHE=off` turns it off
  (`cargo test` does, in `.cargo/config.toml`). An entry that cannot be read or comes from another version, build or
  mode is ignored and removed. Code: `crates/theta-api/src/cache.rs`.

## 16. Versions and updates

    theta version                    # the version this program was built from
    theta update                     # check for a newer release; `theta update --help` to install it

Releases are published from the public repository; an installed copy updates itself with `git pull` and a rebuild.
Reference: [updates](reference/updates.md).

## 17. Troubleshooting

| Message | Fix |
|---|---|
| `3wh.tdat or 3wh.dat not found (looked in ...)` | only in a slim build (`--no-default-features`): set `THETA_DATA_DIR` to `crates/theta-core/data` of your checkout. Normal builds carry the data inside the program |
| `invalid arguments: missing field ...` | check the operation in [operations.md](operations.md) |
| `unknown operation` | `theta ops` lists the names |
| a decision path is in `selection.missing` | use the action labels exactly as a result prints them |
| results differ slightly between runs | Monte Carlo noise; use `threads: 1` and a `seed` to repeat a run exactly |
| a result comes back instantly with `cached: true` | the solve cache (section 15) answered; `cache: false` or another `seed` to solve again |

Differences from HRC and known gaps: [hrc-differences.md](reference/hrc-differences.md).
