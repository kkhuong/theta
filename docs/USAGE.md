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
| Satellite | ICM with flat payouts: `"payouts": [seat, seat, ..., bubble]`; shorthand `{"model": "satellite", "seats": N, "seat_value": X, "extra": [...]}` *(in progress)* | satellites; with `other_stacks` for the whole field |
| Milestone satellite | `{"model": "satellite", ..., "milestone": {"target": chips}}` *(in progress)* | a seat for reaching a chip target |

CLI: `--icm 50,30,20`, `--bounty 5`, `--pko 10,20,5 --pko-factor 0.5`, `--mtt-others ...`, `--fgs 2`, `--fgs-next-level depth,bb,sb[,ante]`, `--moving-button`; see `theta nash --help`.
FGS depth rules: `fgs_depth`. Satellite assumptions: `crates/theta-core/src/satellite.rs`.

## 7. Cash games

    theta nash --cash wa-1-3 --stacks 300,300,300,300,300,300 ...    # Washington $1-$3 preset
    theta nash ... --rake 0.05,3 --rake-type nfnd                    # 5% up to 3 chips, no flop no drop

- **Rake:** `rake: {fraction, cap, type}` with type `no_flop_no_drop` (`nfnd`), `gg_network` (`gg`) or `full`.
- **Straddles:** `straddle`: `off`, `single`, `double`, `button`.
- **Bet caps** (live rooms): `max_bet` (largest bet or raise increment), `max_bet_total`, `max_raises_per_street`,
  `bet_increment`, `min_bet`.
- **Presets:** `wa-1-3` (Washington $1-$3: $1 steps, $300 max bet, bet + 3 raises, 10% rake up to $5, no flop no
  drop) and `wa-3-5-10`. Every value a preset sets can be overridden. Presets live in `crates/theta-api/src/cash.rs`.
- Postflop rake and caps: section 9 *(in progress)*.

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
- `save` writes a `.hrcz`; `load`, `subtree_from`, `line_stats`, `bunching` and the exports read it (section 12).

Reference: [solver reference](reference/solver.md), "Monte Carlo engine" and "Card abstractions".

## 9. Heads-up postflop solving

Exact heads-up postflop solving (no card abstraction), with Pio-style trees.

**Today:** `theta-upi`, which speaks PioSOLVER's command language (UPI) on stdin/stdout:

    theta-upi < tools/upi-harness/scripts/river_polar.upi

A UPI script sets the board, pot, stacks, ranges and bet sizes, builds the tree, solves and queries it (`set_board`,
`set_pot`, `set_eff_stack`, `set_range`, `set_isomorphism`, `add_line` / bet sizes, `build_tree`, `go`,
`wait_for_solver`, `show_strategy`, `calc_ev`, `lock_node`, ...; `help` lists all). Examples in
`tools/upi-harness/scripts/`. Pio's preflop tables ship in `re/bin/`.

**In the main CLI, API, GUI and MCP** *(in progress)*: operations `postflop_solve`, `postflop_node` / strategy
queries, `postflop_lock`, `upi`, with `equity` (ChipEV, ICM, bounties, satellites: section 6), `rake` and `caps`
(section 7) and ranges from a preflop solve or GTO Wizard (section 11). The reference will be in
[operations.md](operations.md).

Accuracy: solves stop at a target exploitability (% of the pot). ChipEV pots are zero-sum; under ICM or bounties
the game is not zero-sum and exploitability is reported per player.

## 10. Multiway postflop solving

*(In progress.)* An exact-cards solver for 3-way (up to 4-way) postflop pots, with unequal stacks and side pots,
ChipEV/ICM/bounties and rake. Multiplayer CFR has no equilibrium guarantee: theta reports, per player, how much a
best response would gain. Until it lands, use the Monte Carlo engine (section 8).

## 11. GTO Wizard ranges

`theta_library::gtow` reads three forms:

- **Text** as GTO Wizard copies it: `"AA:1,AKs:0.5,AsKd:0.25"` (class or combo weights; shorthand like `KQo+` works).
- **Per-combo arrays** (1326 numbers) from GTO Wizard's solution data, in GTO Wizard's combo order (theta's own).
- **Saved trees** in the `kk/1` format (spots keyed by action line, per-class action frequencies): any player's
  range at any spot, e.g. the BB's range after `R2-C`.

Operation `gtow_range` and `theta gtow-range` *(in progress)*; GTO Wizard ranges as inputs to postflop solves
*(in progress)*.

## 12. Saved hands, exports and analysis

| Task | Operation (CLI) |
|---|---|
| Open a saved hand, sample more | `load` (`theta load`) |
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

Reference: [solver reference](reference/solver.md) ("Save files", "Hand views and node commands") and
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

- MCP: every operation is a tool with the same name and schema. Add it to Claude Code with
  `claude mcp add theta -- /path/to/theta-server mcp --root ~/theta`.
- HTTP: `POST /api/<operation>`; long solves as jobs (`POST /api/jobs/<operation>`, poll `GET /api/jobs/<n>`, cancel);
  hands kept in memory with `/api/live`.
- The server has no authentication and listens on localhost only.

Reference: [agents.md](agents.md) and [server and GUI](reference/server-and-gui.md). GUI design: [GUI.md](GUI.md)
*(in progress)*.

## 15. Speed: threads and memory

- All cores by default. `threads` (operations) / `--threads` (CLI): 0 = all cores, 1 = repeatable single-thread runs.
- Monte Carlo and postflop solves budget memory; `estimate_only: true` reports what a tree needs before solving.
- CPU-tuned builds: `scripts/build-native.sh` (`.ps1` on Windows). Platform notes: [PLATFORMS.md](PLATFORMS.md).

## 16. Versions and updates

    theta version                    # the version this program was built from
    theta update                     # check for a newer release; `theta update --help` to install it

Releases are published from the public repository; an installed copy updates itself with `git pull` and a rebuild.
Reference: [updates](reference/updates.md).

## 17. Troubleshooting

| Message | Fix |
|---|---|
| `3wh.dat not found (looked in ...)` | set `THETA_DATA_DIR` to `crates/theta-core/data` of your checkout |
| `invalid arguments: missing field ...` | check the operation in [operations.md](operations.md) |
| `unknown operation` | `theta ops` lists the names |
| a decision path is in `selection.missing` | use the action labels exactly as a result prints them |
| results differ slightly between runs | Monte Carlo noise; use `threads: 1` and a `seed` to repeat a run exactly |

Differences from HRC and known gaps: [hrc-differences.md](reference/hrc-differences.md).
