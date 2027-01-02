# Using theta

The task guide: what you can do with theta and how, for people and for AI agents. Every task shows the command line
and, where it helps, the JSON an agent or the HTTP API sends. Details live in the reference pages linked from each
section.

- **People:** the `theta` command, or the GUI (`theta-website`, then open the address it prints).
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
9. [2-way postflop solving](#9-2-way-postflop-solving)
10. [Multiway postflop solving](#10-multiway-postflop-solving)
11. [GTO Wizard ranges](#11-gto-wizard-ranges)
12. [Saved hands, exports and analysis](#12-saved-hands-exports-and-analysis)
13. [Hand histories](#13-hand-histories)
14. [GUI, HTTP API and MCP server](#14-gui-http-api-and-mcp-server)
15. [Speed: threads and memory](#15-speed-threads-and-memory)
16. [Versions and updates](#16-versions-and-updates)
17. [Troubleshooting](#17-troubleshooting)
18. [Play vs theta](#18-play-vs-theta)
19. [Player models](#19-player-models)
20. [Leaf-net data fleet](#20-leaf-net-data-fleet)

## 1. Start

    scripts/setup.sh                            # install what is missing, build (GPU support included), check the GPU
                                                # (Windows: scripts\setup.ps1; CPU-only by hand: cargo build --release)
    theta --help                                # commands for people
    theta ops                                   # every operation (what the API, MCP and GUI call)
    theta ops nash                              # the arguments of one; theta ops nash.equity: of one argument
    theta --json call eval '{"cards":"AsKsQsJsTs2c3d"}'      # -> {"strength":7462}

Every feature is an **operation**: JSON arguments in, one JSON object out. The CLI's short commands (`theta nash`,
`theta icm`, ...) are front ends to the same operations; `theta call <operation> '<json>'` (or `@file.json`) runs any
operation directly. Add `--json` for machine-readable output.

## 2. Conventions

**How good an answer is** stands in every answer with a strategy or an EV: `quality` in the JSON, a line in the text, first when it is not good. What the verdicts mean, where the limits are and what helps:
[reference/quality.md](reference/quality.md).

- **Amounts are in chips** (stacks, blinds, ante, sizes, ChipEV results). Under ICM, FGS and bounty models, EVs are in
  the unit of the payouts (payouts 50/30/20 give EVs that add up to 100). Amounts in big
  blinds are fine: `"big_blind": 1` with `"ante": 0.125` is the hand with 100 and 12.5, to the bit. The engines count
  hundredths of a chip, or 100 or 10,000 times finer, down to a millionth of a chip: a new hand gets the coarsest of the three
  that holds its amounts and is at most 0.001 of the big blind (`SMALLEST_OF_BIG_BLIND`,
  `crates/theta-preflop/src/grain.rs`, the one line to change). Typed in big blinds a hand is thus counted in ten-thousandths of a
  blind, as the hand with 100 in chips is. A spot after the flop whose call names no big blind goes by its amounts alone; chip EV
  between two players counts in doubles. Answers, labels and saves stay in your chips. A file keeps the count its hand was solved
  in, whatever new hands get: opened, solved on and solved again (`parts_of_a_chip`). What even that cannot hold (a third of a chip) is played as the nearest
  amount, with a warning (`amount_rounded`). With stacks from 1e10 chips hundredths are the finest. Refused: amounts from 1e13
  chips, amounts so small that nothing is left of them, a small blind larger than the big blind, more than ten players.
  Sizes that follow the action (`3x`, `90%`) are rounded to what the hand is counted in, and labels say them in full (`R5.175`:
  2.3x of 2.25); the app shows them rounded, and hand histories have hundredths where the table's own amounts do.
- **Seats** are listed in action order ending with the blinds: `[..., CO, BTN, SB, BB]`; heads-up `[SB, BB]`. Stacks
  are before posting.
- **Ranges:** `"22+, A2s+, KTo+"`, spans `"K8o-K2o"`, weights `"76s:0.5"`, single combos `"AsKd"`. See section 3.
- **Cards and boards:** rank then suit, no spaces: `"AsKd"`, board `"As9c7h"`.
- **Actions** (preflop solver): `F` fold, `X` check, `C<chips>` call, `R<chips>` raise *to* that total for the street.
  A decision is named by the actions before it: `"[]"` is the first, `"[R1200, C1150]"` after a raise and a call.
  An all-in is named by what can be called: with 1,100 behind against 900 it is `R900`, and the 200 nobody can call stay out of the pot and of `eqr`; in
  the `table` that player's `all_in` is false, as 200 are left. Files from before 2027-01-01 (and HRC's) may say `R1100`. Both names, and any amount
  between, mean the same all-in wherever an action is named: `locks`, `nodes`, `add_branch`, `plots`, exports.
- **Hand classes:** 169 per-hand arrays use cell order `pair = 14*rank`, `suited = 13*high + low`,
  `offsuit = 13*low + high`, ranks 2=0 .. A=12 (22 is 0, AA is 168). Per-combo arrays have 1326 entries, cards
  `rank*4 + suit` (c d h s), combo `hi*(hi-1)/2 + lo` (the same order as GTO Wizard's).

## 3. Ranges and equity

    theta range "22+, A2s+, KTo+"                   # size (% and combos) and canonical notation
    theta call range '{"range": "", "fill": 0.15}'   # the top 15% of hands by HRC's ranking
    theta equity "TT+, AQs+" "22+, A2s+, KTo+"       # all-in equity, with card removal
    theta equity "TT+" "AKs, AKo" "22+, ATs+"        # three ranges
    theta equity "TT+" "22+" --by-hand               # equity of every hero hand class

Operations: `range` (size, notation, `fill`), `equity`, `eval` (seven-card strength, 1 to 7462: `theta eval AsKsQsJsTs2c3d`), `badugi_hand`, `badugi_deal`, `badugi_draw`, `badugi_showdown` (4-card Badugi ranking, deal and draw), `badugi_solve_last_round` (heads-up last-round CFR), `badugi_study` (any decision of the solved heads-up hand: `{"line": ["raise", "call", "draw 1"]}` gives the range that gets there and what every hand does; `players` and `stack_bb` pick another table this computer has a trained file for, `3max.bin` or `2max-12bb.bin` in `badugi/` of the cache folder; with `"exact": true` the rounds since two players were left are solved for that line, draw 1 too where the line comes up less than 1 in 100 times and the net `draw2.net` lies beside the tables in `badugi/` of the cache folder; `"hand": "As2h3dKd"` adds what each choice of that hand wins, in any round and with any number of players left, and `"thrown": "KdQs"` the cards it threw before; in the app Tools, Badugi study), `badugi_tables` (the trained strategies there are to fetch, and which this computer has), `badugi_table_get` (fetches one: `theta --json call badugi_table_get '{"table":"3max-10bb.bin"}'`, some hundred megabytes, checked and resumed where it broke off; in the app the button Get tables), `badugi_play_new`, `badugi_play_act`, `badugi_play_draw`, `badugi_play_next`, `badugi_play_state`, `badugi_play_review` (Play against bots: heads-up, or with `players` and `stack_bb` at any table this computer has a strategy for, where every bot plays it and the review says what each decision won or lost: `theta --json call badugi_play_new '{"seed":1}'`; add `"bot":"blueprint"` for the sampled full-hand bot, which trains in the background on first use and is cached under `badugi/` in the cache folder. A session lives in the running program, so play through the website or another long-running connection, not one command at a time; `badugi_play_review` grades your decisions after a hand).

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

Operations: `icm`, `icm_bust_outs` (below), `bubble_factors`, `bubble_export` (CSV/JSON of the bubble grid), `structures`, `structure`,
`mtt_stacks` (generate the other tables' stacks for MTT ICM), `payout_ladder` (below).

**Somebody else busts** (`icm_bust_outs`). What it is worth to a player who folds that another one goes out. It depends on who wins the chips:

    theta --json call icm_bust_outs '{"stacks": [10, 10, 10], "payouts": [50, 30, 20], "player": 0}'    # 33.33 now, 36.67 then: +3.33

`chips_to` says who: `"biggest"` (default: the biggest stack beside him that is not `player`'s), a place in `stacks`, `"player"` himself (he busts him: 43.33),
or `"others"` (everybody at his table but `player`, in proportion to their stacks). The chips stay at his table: with nobody there but `player`, he has them. `at_table`: how many of the stacks, from the first on, sit together; the rest are at
other tables. `in_one_hand` is false where nobody who gets the chips has him covered. Each of `busts` names who went out, who has his chips (null: shared), `equity` and `gain`, with the seats (`seat`, `chips_to_seat`) of those at the table. With a seat as every prize
(`"payouts": [1, 1]`) the numbers are chances of a seat.

**Payout ladders** (`payout_ladder`, 2026-12-17; `crates/theta-payout/src/ladder.rs`). A real ladder always wins over
a generated one:

    theta call payout_ladder '{"prizes": [{"first": 1, "prize": 1000}, {"first": 2, "last": 4, "prize": 200}]}'    # a lobby's, by place
    theta call payout_ladder '{"entries": 717, "prize_pool": 7499.45}'                  # standard ladder, 12.5 % paid
    theta call payout_ladder '{"entries": 2891, "prize_pool": 70106750, "wsop": true}'  # WSOP: 15 % paid

- **A lobby's:** the prize of each place, or of each from `first` to `last`, as numbers, in any order; the places run from 1st without gaps, and none pays more than the
  one above it. The Quick MTT form reads a pasted lobby table (`1  $1,234,567`, `10-12  $40,000`, `4th-6th  900 USDT`, `25%` of the prize pool; American numbers).
- **Standard:** `round(entries x paid_share)` places (default 12.5 %, `wsop` 15 %, or `paid_share`), the
  whole `prize_pool` paid; the shape is fitted to three real ladders (min cash twice the average buy-in, 1st about
  14 % of a big field, bands from 10th: 10-11, 12-15, then 8s), prizes rounded and 1st takes the rounding.
- **Multi-flight events** (our rule): a Day 1 flight is its own tournament: that flight's entries and a standard
  ladder of the prize pool that flight collected (even when Day 2 is not a cash). From Day 2 on, the field is all
  flights combined, with the combined prize pool and the real ladder.

The answer: `payouts` (1st first, for `equity.payouts`), `places_paid`, `prize_pool` (their sum), `bands`
(`places`, `first`, `last`, `prize`), `source` (`pasted` / `standard`), and for a standard ladder `paid_share` and
`entries`.

**The quick tournament form** (app, Preflop, **Quick MTT**): the same in one section, in GTO Wizard's order; §14
"The GUI".

## 5. Preflop solving

`nash` solves a hand for a Nash equilibrium.

    theta nash --stacks 1500,1200,490 --blinds 100,50,0 --icm 50,30,20     # push/fold, exact
    theta nash --stacks 2500,2500,2500,2500 --blinds 100,50,10 --ante-type regular --help    # all options

- **Push/fold** (default): the exact enumerated engine, up to three players per pot.
- **Saved and opened:** `save` (CLI `--save hand.theta`) keeps every number of the solve, whatever the payoffs, nodelocks or player
  models; `load` (`theta load hand.theta`) shows it as the call did without solving, and `--iterations N` goes on as if it had
  never been closed. An `.hrcz` cannot hold such a hand.
- **The bunching effect** (`bunching`, CLI `--bunching`; enumerated engine; since 2026-12-22): the players who folded
  before a showdown did not fold random hands. They fold mostly weak hands (low cards, few aces), so the players
  still in hold aces and broadways a little more often, and the board brings high cards a little more often. With
  `bunching: "folded"` (the default) theta takes the folded hands out of the deck, drawn from each folder's fold range
  in the strategy being solved (or the nodelocked range of a locked folder), as GTO Wizard and the `monte_carlo`
  engine do by dealing every seat. `bunching: "none"` removes only the live hands (HRC's model). The result says which was used (`bunching`).
  - **What it changes:** late-position call-vs-jam decisions most. Small pairs and suited connectors call for less
    (overcards come more often and the jammer holds more high cards), Ax and broadways for more. Example, 8-max
    20bb ChipEV (0.125bb ante from every player, from the stack, so 20bb behind), BB facing a BTN jam after five
    folds: TT's all-in equity against the jam range is 0.720 without and 0.699 with the bunching effect. Heads-up
    (nobody folds before the action) nothing changes, to the last bit.
  - **How:** for each two-way showdown, every pair of classes is weighted by how likely the folders were to fold
    with those four cards out of the deck (exact over each folder's 1326 combos, folders independent of each
    other), and the board's outcome probabilities are reweighted by how often the folders hold each rank (second
    order in the board's rank moments, enumerated exactly per matchup). It works the same with tournament payouts
    (ICM): it changes who meets whom and the board, not how chips turn into prize money. A player who raised or
    called and then folded before a two-way showdown counts as a folder too (with their raise-then-fold range).
    All-ins of three players count the folders too (since 2026-12-29: measured on fixed deals against the ranges of the solve,
    `results/bunching_3way_2026-12-29/`; before, the big blind called too often behind an all-in and a call). Details and the check against an
    independent Monte Carlo and GTO Wizard: [solver reference](reference/solver.md), "The bunching effect", and
    `results/pushfold_bunching_2026-12-22/`.
  - **Folds and calls** (since 2026-12-24): how often each action is taken is conditioned on the folders too, the fold and
    the call alike. Before, only the calls were, and a player facing a raise as the last one folded too seldom: up to 15
    points in tables of 7 to 9. Answers for three or more players change a little, heads-up ones do not
    (`results/preflop_fold_bias_2026-12-24/`). Hands of this engine are saved as their setup and solved again when opened;
    an export written before keeps its old numbers.
  - **Cost:** the folders' tables follow the strategies; they are rebuilt whenever a folder's range moved by more
    than 0.2 % in some hand class. Timings in the results folder.
- **Fast mode** (`mode: "fast"`, `--mode fast`): 150 iterations instead of 300 (Monte Carlo 250,000 deals), and
  the result says how exploitable it is (`accuracy`); §15 "Fast mode and Default mode".
- **Raise/call/limp trees:** `tree: {"type": "simple", "preflop_sizes": ["2.2bb", "3x", "all-in"]}`, HRC's general
  configuration, or a tree script (`tree: {"type": "script", "source": "..."}`; see
  [solver reference](reference/solver.md), "Tree scripts"). `tree_preview` shows the tree without solving;
  `sizing_notation` checks size texts.
- **Antes:** `ante`, with `ante_type` `regular` (everyone, the API's default), `bb_blind_first` or `bb_ante_first`
  (a BB ante: the big blind pays it for the table, after or before its blind; CLI `--ante-type bb-blind-first` /
  `bb-ante-first`). CLI: `--ante`.
  - **BB ante order.** theta's default is **blind first** (since 2026-12-16; the 2024 TDA recommendation and how
    live rooms post): the app's spot form preselects it, Play's `live` preset and a structure level's `bb` use it.
    Ante first is one click away in the app and `bb_ante_first` everywhere else. The API's `nash` takes the order
    you give (no BB-ante default); HRC files keep the order they were saved with. The two orders differ **only when
    the big blind is short of blind + ante**: with 1.5bb behind at a 1bb blind + 1bb ante, blind first posts a live
    1bb blind and 0.5bb of ante (the small blind still has to call); ante first posts the whole 1bb ante and 0.5bb
    of blind.
  - **From the stack, not on top.** Preflop, the ante (like the blinds) is taken out of the stacks you enter. For an
    "on top" structure, add the ante to the stacks yourself. For example, GTO Wizard's 100bb with a 1bb BB ante on top
    becomes a stack of 101bb for the BB (every seat, for a regular ante).
  - **Postflop**, you enter the pot and the stacks behind directly, so the ante is simply part of the starting pot, in
    either convention (section 10 has a worked example).
  - Always say which convention a solve used when you share it: the same "100bb" means different spots.
- **Splash pots** (`splash`, in chips, default 0; CLI `--splash`; after GTOpen's Preflop Lab): money the card room
  adds to the pot before the deal. Nobody pays it: the stacks, the tree and the raise menus are those of the game
  without it, and the pot starts that much bigger. Whoever wins the main pot takes it, a walk included (the big blind
  then wins the small blind and the splash); it is raked with the pot; pot-relative sizes see it; a flop sent on to
  Postflop starts with it in the pot. It is the same game as a BB ante of the splash's size posted first by a big
  blind that much deeper (same strategies to the bit; `crates/theta-preflop/tests/splash.rs`), so ranges widen as
  for any dead money. Every engine takes it (enumerated FP / CFR+, Monte Carlo, ICM, MTT ICM, FGS: under FGS the
  splash is in this hand only, not in the next ones); the continuation model refuses it (its table is built for the
  chips at the table). Example, 3-handed 20bb, BB ante 1bb posted after the blind from the stack, a 3bb splash:
  `theta nash --stacks 20,20,20 --blinds 1,0.5,1 --ante-type bb-blind-first --splash 3` (the pot before the first
  action is 0.5 + 1 + 1 + 3 = 5.5bb). Saves and HRC hand configs keep it as a theta-only `handdata.splash` (in
  hundredths of a chip), written only when there is one; HRC itself has no splash pot.
- **Saves and exports of a hand counted finer** (big blind 1, ante 0.125) hold the same hand in larger chips and say so:
  `handdata.chipScale` is 100 or 10000, and the amounts in the settings, the save's tree and `json_export` are divided by it to
  get yours. Theta does that when it opens them; HRC ignores the key and opens the larger hand, the same game.
- **Sizes that follow the action** (general tree, not in HRC; after GTOpen): `caller_extra` (a share, default 0) makes a
  3-bet or later raise add that share of what the callers of the raise it faces have put in: 3x an open of 3 is 9,
  over two callers with `caller_extra: 1` it is 15 (9 + 3 + 3). A call all-in for less counts for what it put in;
  limpers who did not call the raise are not callers. (HRC's notation `"3x + 1x"` adds a whole raise per caller
  instead; per-limper opens are `"2.5bb + 1bb"`.) Out-of-position multipliers are `sizes_3bet_oop`, `sizes_4bet_oop`
  and `sizes_5bet_oop`. `seat_sizes: [{"seat": 0, "open": "2.5bb", "threebet": "4x", "fourbet": "2.2x"}]` gives a seat
  its own sizes (seat 0 acts first preflop, the big blind is last), which win in and out of position. Each spot keeps
  its number of sizes, so the tree does not grow. GUI: Cash, Advanced tree.
- **On the GPU** (enumerated engine, 2026-12-22): `device` (`auto` default, `cpu`, `gpu`, `gpu_only`; else
  `THETA_DEVICE`) runs each iteration's three-way updates (the showdown tables and card-removal weights of three-player
  pots, about 90 % of a 6-max push/fold solve's time) on the Apple GPU (Metal; build feature `gpu`), the tree walks
  and the algorithm on the CPU. Class `preflop.nash/<players>/preflop/<size>/<chipev|icm>/<none|folded>/f32+alg=<fp|cfrplus>+tree=<pushfold|raise>`;
  `auto` follows the tuning file: `theta tune` measures the exact classes (6-max chip EV and
  6-handed ICM push/fold and a 6-max raise tree by CFR+, more in `--thorough`) and writes the faster device for each;
  without a tuning file, or for a class not measured, `auto` stays on the CPU (`results/preflop_gpu_2026-12-23`). The kernel works in
  double-float (about 48 bits): with CFR+, and with fictitious play on push/fold trees, answers match the CPU's to
  rounding (EVs within 1e-13 of the largest EV), with the bunching effect on or off; fictitious play on raise trees can
  split a near tie the other way once the last bits differ and then follows its own path (EVs about 1e-4 apart after
  100 iterations; `results/preflop_gpu_2026-12-22`), so `auto` never takes the GPU there, whatever a tuning file says.
  Flushes with little work (fewer than `nash_gpu::GPU_MIN_WORK` changed × present class pairs) stay on the CPU, where
  a launch would cost more than the work. Refused: a machine without Metal, and with the bunching effect a hand with a two-way showdown after a third player put
  chips in and folded (such ends come with a flat allowed on a raise tree; until the kernel's agreement with the CPU is
  checked there). `gpu_only` makes a refusal or a GPU failure an error; under `gpu` / `auto` a GPU failure mid-solve
  goes on on the CPU from that iteration (nothing of the failed step is used) and `run.gpu_failure` says so. The
  answer has a `run` block (`device`, `device_note`, `device_warning`, `gpu_kernel`, `gpu_failure`) when the device was
  asked for, the GPU took part, or the decision has a note.
- **On the GPU** (Monte Carlo engine, 2026-12-23): the same `device` argument. Class
  `preflop.mc/<players>/preflop/<size>/<chipev|icm>/none/f32[+locked]+tree=<pushfold|raise>`. A batch of sampled deals (up to
  16,384, growing with the deals done, `THETA_MC_GPU_BATCH`) is dealt, evaluated and walked on the GPU against a snapshot of the
  regrets, one thread per deal (Metal with build feature `gpu` on a Mac, CubeCL with `gpu-cubecl`: CUDA,
  Vulkan); the CPU then applies the regret updates in a fixed order with the engine's own f64 store, so a seed gives the same hand
  on every device and run. It is a different sample from the CPU engine's (its own random stream, batches of deals that
  do not see each other's updates), so the bar is the CPU's own seed-to-seed spread (results/preflop_mc_gpu_2026-12-23).
  `auto` follows the tuning file (`theta tune` measures `preflop.mc` classes: 6-max chip EV and 6-handed ICM push/fold,
  more in `--thorough`); no file or an unmeasured class: the CPU. Refused (the CPU, with the reason in `run.device_note`):
  betting after the flop, a subtree calculation, equity realization, an
  abstraction other than the hand classes, more than 16 runouts, a call with `rng_state` (it repeats a CPU run), no device.
  Nodelocks and frequency locks run on the GPU (since 2026-12-25; results/nodelock_gpu_2026-12-25), those of a call
  (`lock_after` deals before them) and those of a step (`lock`, `set_strategy`, `frequency_lock`, `best_response`): a locked
  decision plays the strategy the CPU engine gives it, and a batch whose updates do not carry that strategy to the bit is an
  error, not a result. A nodelocked hand is a class of its own (`+locked`); no profile times it, so `auto` goes by the same hand without nodelocks.
  The hand is checked again before every sampling: the deals of a `solve_branch` run on the CPU, and `run` says `cpu` with
  the number of deals the GPU ran before; `add_branch`, pruning, `target_ci` and watched jobs stay on the GPU. `gpu_only` makes a
  refusal or a GPU failure an error, never a CPU run in silence. A launch counts only after its result proved that it
  ran (every EV written, every deal's update of the first decision there, no broken entry); a failure mid-run under `gpu` /
  `auto` goes on on the CPU from that batch (`run.gpu_failure`). `load` and live sessions have no `device` argument:
  `THETA_DEVICE` or the tuning file decides each run, the same for a session as for the file way. With equity
  realization, `THETA_DEVICE=gpu_only` is about the flops: the preflop deals run on the CPU and `run` says so; the
  argument `"device": "gpu_only"`, and either with the leaf net, is refused before the first round.
- **On the GPU** (FGS's future hands, both engines, 2026-12-24): the same `device` argument (`theta nash --device gpu`). Class
  `preflop.fgs/<players>/preflop/small/icm/none/f32+depth=<1|2|3>` (depths past 3 count as 3). FGS solves the different
  hands of each depth as one batch; the GPU runs their push / call / overcall searches side by side (CUDA or Vulkan with
  build feature `gpu-cubecl`, Metal with `gpu` on a Mac) while the CPU works out the end states of the next batch (ICM, or
  the values of the hands after). **Same answers**: with f64 on the device (NVIDIA through CUDA) every value has the CPU's
  bits; without it (Metal, which has no doubles, and some Vulkan devices) the kernel works in double-float (about 48 bits) and values
  are within 1e-12 of the prize pool. Where two pushing or calling ranges are worth the same but for rounding, a device without the CPU's
  bits may take the other one, and the other players' values then differ by more (seen on made-up hands only, not on tournament hands). A
  device first has to match the CPU on 33 small hands, once per program (0.4 s with f64 and 2 s without on Vulkan in software, compiling the kernels
  included; not timed on a card); one that does not is refused with the reason, one that could not run them is tried again by the next solve. Prizes that add up to
  less than 1e-25 or more than 1e30 stay on the CPU. It pays with many hands at once: 7 players or more to depth 2, 6 to
  depth 3 (an RTX 4090 against 10 server cores: 9 players depth 2 16.4 to 5.5 s, 6 players depth 3 9.5 to 2.6 s). Up to 6 players to
  depth 2, or 4 to depth 3, the CPU takes about half a second or less and the GPU gains little or nothing; a program's first GPU
  solve adds 0.4 to 0.8 s (results/fgs_gpu_2026-12-24; not measured on a Mac); depth 1 is faster on the CPU. A batch under 64 hands per CPU
  thread stays on the CPU (`cpu_small_batch_hands`), but not under `gpu_only`, which sends every batch to the GPU even where that is slower. `auto` follows the tuning file (`theta tune` races 4 players to depth 3 and 6
  to depth 2, `--thorough` also 5 and 7 players to depth 2, 6 to depth 3 and 9 to depth 2); no file or a class not measured: the CPU. Bounties,
  blind levels (`next_level`), dead small blinds, blinds all-in, busted players, every ante type and every depth are covered: they
  change a hand's end states, which the CPU works out. Node locks do not reach the simulated hands on any device. Refused (the
  CPU, with the reason in `run.fgs.device_note`): `THETA_FGS=classic`, no device, a build without a kernel; `both`.
  A device that fails, or gives results it did not write, leaves the rest of the hands to the CPU (`run.fgs.gpu_failure`);
  under `gpu_only` that is an error. `gpu_only` asks for the GPU for the whole call, the engine's own part included. The
  answer's `run.fgs` has `device`, `device_note`, `device_warning`, `gpu_kernel` (the device), `gpu_failure`, `gpu_hands` and
  `cpu_small_batch_hands`, when the device was asked for, the GPU took part, or the decision has a note. Other operations that use FGS
  (`postflop_solve` with a tournament payoff, spots, hand reviews) simulate on the CPU.
- **Memory before a build:** `preflop_memory` (`{"nash": {...}}`) gives the RAM the game needs (`ram.needed_bytes`, the
  tree, the tables and the program; `fits` against the memory limit), the GPU and its memory, and `solve_on`. theta's
  preflop engines solve on the CPU (the Metal path is the postflop kernel only; `why_cpu` says so), so there is no
  GPU or large-game GPU mode for a preflop game. Monte Carlo trees are counted, not built (`estimate_only`);
  enumerated trees are counted with `tree_preview` and priced per node. The Preflop page shows it under the form.
- **Hands not solved** (Monte Carlo, 2026-12-31): a hand that was dealt once at most at a decision has no strategy there. It is null in
  `strategy` (`full`) and in no action's `range`; `unsolved` of the decision has the hands, their share of the player's range and why (`why`), and
  `frequency`, `combos` and the other averages are of the rest (`frequency` null: no hand is solved). The grids hatch it, the exports write
  `n/a` or null, and `line_stats` says how much of the range it is (such a hand is played out with every action equally often). More deals, or
  `solve_branch` on that decision, solve it.
- **Lines the solution never plays:** every preflop decision has `reached` (how often the hand gets there: the
  product over the players of the share of their hands that take their actions on the way; card removal between
  players left out) and `reached_text`. Under 0.1 % (`"<0.1%"`) it has a `mark`: `"not_solved_yet"` (fewer than
  100,000 deals came by: no strategy, two solves can disagree completely) or `"rare_line"` (solved, but for ranges that
  hardly ever get here; another solve can have others). With the Monte Carlo engine `gain` says about what other play would still win there, a hand, by what the decision
  learnt: an estimate, too low or too high (`gain_text` has it in words; neither is there when it is next to nothing). `solvable`: aiming deals at the spot can solve it. `led_off` names the seat and action that left the solution (and that
  action's frequency there), and `study` says how to study the line: give that seat a player model that takes the
  action, then solve again (`study.hook`: seat, action and decision for the player-model flow). The Preflop page
  shows "Reached" beside the decision, a note on such spots ("Not solved yet" or "Rare line") and a "How to study this line" button.
- **Solve a rare spot** (`rare_spots: {"node": "[R1242.5, C987.5]"}` in `nash`, `load` and a live run; Monte Carlo, 2026-12-31): each
  decision marked `not_solved_yet` on the way to `node`, and `node` itself, gets 400,000 deals of its own. The other rare
  decisions on the way and below it learn on with them, each against what the others play by then: a spot solved alone is solved against a player who
  cannot answer. The answer's `rare_spots` says how many decisions `learned`, how many were `finished`, `refused` (with the
  seat and why: ranges that never fit together, three players on AA) and `left` when it was stopped (the spot is then as it was before). Every decision that is not rare
  keeps its strategy to the last bit; the players' EVs are from before (`stale`). The Preflop page does it by itself when
  such a spot is opened, with progress and Stop; for a hand shown from its file, "Solve this spot" does.
- **Solve all rare spots** (`rare_spots: "all"`, `theta nash --rare-spots`, "Rare spots" in the Preflop form's Advanced settings;
  off by default): the same for every such decision of the hand after the solve. It can
  take many times as long as the solve: 20 s after 3 for eight players with all in or fold, two minutes after 4 s for six with raises, up to twelve for a satellite of eight
  with raises (4 cores, `results/rare_spots_2026-12-31`). How long is said when it begins; `rare_spots: "time"` asks for that alone and changes nothing. Spots that depend on each other are solved as one group. Stopped (Ctrl-C
  in the command line), it keeps the groups it finished and leaves the others as they were; started again it does the rest. `--save` writes the hand before the pass
  and again after it; a save asked for in the middle of a group waits until the group is done. Closing the
  program stops the pass and keeps the solve. `--rare-spot` is stopped the same way. Under chip EV some spots that were solved before come out a
  little worse, about 0.04 big blinds a hand, mostly a player's answer to a re-raise. The hand and its
  file keep that it ran (`rare_pass`: the seed, deals each, how many were finished, refused and left), until the regrets are
  reset. They are still rare lines then: solved, for ranges that hardly ever get there.
- **Locks:** `steps: [{"lock": {"node": "", "action": "R1200", "range": "22+, A2s+"}}, {"iterate": {...}}]` locks a
  range and re-solves.
- **Results:** each player's EV and, for every decision, each action's frequency and range. Keep results small with
  `nodes: {"depth": 0}` or `nodes: {"open": [...], "depth": 1}`; per-hand EVs with `detail: ["evs"]`.
- **The table** (`detail: ["table"]`, 2026-12-29; `theta_preflop::table`): at every decision and after every action the stacks behind, the bets in
  front, who folded or is all-in, the pot, what a call costs, who still acts and what comes next, by the engine's own betting; and
  `order_after_flop`. Read it instead of replaying blinds, antes and bets.
- **EQ and EQR** (`detail: ["eq"]`, 2026-12-16; `theta_study::eqr`): per preflop decision an `eq` object for the
  player to act: `opponents` (seats still in the hand), `pot` (chips in the middle: blinds, antes, bets), `eq` (per
  class: all-in equity against the opponents' ranges at the decision, each weighted by how often that player
  arrives with each class; card removal; the exact two-way table heads-up and the three-way table against two
  players; not computed against three or more), `eqr` (per class: EV as a share of the pot / (EQ x pot)), `range`
  (`eq`, `ev` (pot share, display unit), `eqr`; weighted by reach x matchups) and `note` (why something is missing).
  The pot-share EV is the EV against folding mixed by the strategy: under chip EV folding keeps the stack behind,
  so that is the expected final stack minus the stack behind. So EQR needs chip EV and a decision whose first
  action is a fold; under ICM / FGS / satellites `eqr` is `null` (the EVs are prize money). Monte Carlo trees: the
  preflop decisions by class; not for hands opened in the viewer. The postflop definitions:
  "EV, EQ and EQR" in section 9. **GTO Wizard has no preflop EQ or EQR** (its API sends 0, its UI shows "-"):
  preflop EQR is theta's own extension and keeps the whole pot as $P$. The API returns it; the app hides it unless
  Settings > Advanced > "Show EQR before the flop" is on (off by default; preflop EV and EQ are always shown).

Worked JSON examples: [agents.md](agents.md), section 7.

## 6. Payout models

Every solver (preflop, Monte Carlo, postflop) values the end of a hand with the same `equity` object:

| Model | JSON | Use |
|---|---|---|
| ChipEV | `{"model": "chip_ev"}` (default), optional `"rake": {"fraction": 0.05, "cap": 3, "type": "no_flop_no_drop"}` | cash games, early tournament |
| ICM | `{"model": "icm", "payouts": [50, 30, 20]}` | one table, final tables, sit and gos |
| MTT ICM | `{"model": "mtt_icm", "payouts": [...], "other_stacks": [...]}` | one table of a bigger field |
| FGS | `{"model": "fgs", "payouts": [...]}`, optional `"depth"` or `"depth_rules"` | ICM after simulating the next hands (blinds moving) |
| Continuation | `{"model": "continuation", "payouts": [...]}`, optional `"players"` (2-4, default the table's players, at most 3), `"steps"` (grid, default 60), `"max_active"` (2 default, or 3) | the last 2-4 players of a tournament: the stacks are valued by solving the rest of the tournament (push/fold at these blinds, value iteration over a grid of stacks, `theta_preflop::continuation`) instead of the ICM formula; ICM with more players left. Experiment E1 (`results/experiments_2026-12-14.md`): better than ICM and FGS when evaluated in that model. The table is solved when the hand is (seconds for 3 players) and kept for the process |
| Knockout bounty | add `"bounty": {"type": "knockout", "amount": 5}` | flat bounties |
| Progressive knockout | add `"bounty": {"type": "progressive", "bounties": [...], "factor": 0.5}` (factor defaults to 0.5) | PKOs: half paid, half added to the winner's bounty |
| Satellite | `{"model": "satellite", "seats": N, "seat_value": X, "extra": [bubble cash...]}`: ICM with flat payouts (`theta_preflop::satellite::payouts`); with `other_stacks` (and `other_bounty`) the whole field as `mtt_icm`; `bounty` as above | satellites |
| Milestone satellite | `{"model": "satellite", "seats": N, "seat_value": X, "extra": [...], "milestone": {"target": chips}}`: a stack that reaches the target (in chips) wins a seat at once and leaves; the remaining seats go to the others under ICM. One table only for now (no `other_stacks` or `bounty`), and after the flop two players only (`postflop_solve_multiway` refuses it); saved hands store it in theta's own format, which HRC cannot open | a seat for reaching a chip target |

Plain ICM (`icm`, and `satellite` without `other_stacks`) counts every order of finish up to 16 players left. With more (a postflop spot's
`table.other_stacks`, for example) the same values come from DE-ICM, and the answer says `"icm_method": "de_icm"`; from 12 to 20 players the
two agree to 1e-14 of the first prize.

**ICM or MTT ICM from a tournament's numbers** (the quick tournament form's rule, `app/js/tourney.js`): with
players left = the players at the table it is a final table, `{"model": "icm", "payouts": first <left> places}`;
with more left, `{"model": "mtt_icm", "payouts": first <left> places, "other_stacks": the field}`, the field
either listed or generated by `mtt_stacks` from players left and the average stack. The payouts come from
`payout_ladder` (§4). The GTOW ICM reference spots (`fixtures/gtow/icm/`) each carry their request built this way
(`theta_request`).

CLI: `--icm 50,30,20`, `--satellite SEATS,SEAT_VALUE[,EXTRA...]` (e.g. `theta nash --stacks 1500,1200,490 --blinds 100,50,0 --satellite 2,100,10`), `--bounty 5`, `--pko 10,20,5 --pko-factor 0.5`, `--mtt-others ...`, `--fgs` (automatic depth; `--fgs 2` for a fixed one), `--fgs-next-level depth,bb,sb[,ante]`, `--moving-button`; see `theta nash --help`.
**FGS depth** (how many hands ahead) is automatic everywhere unless you give one, by HRC's rules: 2 to 4 players at the
table look 3 hands ahead, 5 to 7 players 2, more players 1. To change it: `"depth": 2` (CLI `--fgs 2`) fixes it for a
solve; `"depth_rules": "2,4,3;5,7,2;2,10,1"` (CLI `--fgs "2,4,3;5,7,2;2,10,1"`) takes your own rules, each "min players,
max players, depth", first match wins (no match: 1); in the app, the spot's Depth field, or Settings for your default rules. Deeper is
slower: each hand ahead multiplies the work. Before 2026-12-24 a request without a depth used depth 1: give `"depth": 1`
for those numbers. Files name the depth they were solved with; one that does not (an earlier Theta wrote it) is refused. Three-way all-ins are followed up only while the depth is below `depth_3way` (default 1, as in HRC).
A future hand has at most three players all-in: when the blinds and the ante put more in, the all-in blinds keep their places and a player the
ante put all-in is left out and loses it. After a bust-out the blinds move by the dead button rule, or `moving_button`; nobody posts the big
blind twice in a row. A postflop solve needs to know who sits where for FGS (§9, "The seating").
The depth for a number of players: `fgs_depth`. FGS's order of work and speed: §15 ("FGS and ICM, batched"). Satellite assumptions: `crates/theta-payout/src/satellite.rs`.

## 7. Cash games

    theta nash --cash wa-1-3 --stacks 300,300,300,300,300,300 ...    # Washington $1-$3 preset
    theta nash ... --rake 0.05,3 --rake-type nfnd                    # 5% up to 3 chips, no flop no drop

- **Rake:** `rake: {fraction, cap, type}` with type `no_flop_no_drop` (`nfnd`), `gg_network` (`gg`) or `full`. The cap is the hand's. With side pots Theta
  takes it from the main pot first, then from the next ones what the cap leaves. That is a choice, as card rooms publish no one rule: GTOpen shares a
  capped rake among the pots by their size. The total is the same; its way costs the winner of the main pot less and the winner of a side pot more.
- **Straddles:** `straddle`: `off`, `single`, `double`, `button`.
- **Splash pots:** `splash` (chips; `--splash`): dead money from the house, won by the hand's winner and raked with
  the pot (section 5, "Splash pots").
- **Bet caps** (live rooms): `max_bet` (largest bet or raise increment), `max_bet_total`, `max_raises_per_street`,
  `bet_increment`, `min_bet`.
- **Presets:** `wa-1-3` (Washington $1-$3: $1 steps, $300 max bet, bet + 3 raises, 10% rake up to $5, no flop no
  drop) and `wa-3-5-10`. Every value a preset sets can be overridden. Presets live in `crates/theta-api/src/cash.rs`.
- Postflop: `postflop_solve` takes the same `rake`, `caps` and `cash` (`theta postflop solve ... --cash wa-1-3`,
  `--rake 0.1 --rake-cap 5`, `--max-raises 3`); section 9 says what the engine applies today.
- Preflop with flop values (`postflop: realization`): the exact flop solves are raked (fraction and cap, every pot
  that saw a flop), so their values add up to the pot minus the rake. The leaf nets were trained without rake:
  `leafnet` (and `three_way`) under rake runs, with the warning "flop values from an unraked net: rake after the
  flop not counted" in the round's text and in `realization.warning`.

Reference: [solver reference](reference/solver.md), "Cash games with bet caps".

## 8. Multiway Monte Carlo with postflop play

`engine: "monte_carlo"` solves any number of players per pot, preflop and (with `postflop`) after the flop, as HRC
does: hands are grouped into card-abstraction buckets (`abstraction: "1024,256,256"` for flop, turn, river) with
simple postflop bet rules.

    theta call nash '{"stacks":[2000,2000,2000,2000,2000,2000,2000,2000],"big_blind":100,"small_blind":50,"ante":13, "ante_type": "regular",
      "tree":{"type":"simple","preflop_sizes":["2bb","3x","all-in"]},"postflop":{"type":"basic"},
      "engine":"monte_carlo","save":"spot.theta","nodes":{"depth":0}}'

- Without `iterations` it deals until the hand has settled: enough hands, nobody can gain much, and no common decision moved much the last time the hands
  doubled, or its move is worth next to nothing (the numbers of the rule: [`nash`, `iterations`](operations.md)). That takes from seconds (heads-up) to many minutes (a big table), with no limit of its
  own: stop it, or give `iterations`, which deals exactly that many. `quality.settled` says what is missing
  ([solver reference](reference/solver.md), "Until the hand has settled"; also how far two such solves lie apart). On several threads the same solve can stop one doubling earlier or later. `load` with `"until_settled": true` goes on with a saved hand.
- `threads` (0 = all cores), `seed` for repeatable
  single-thread runs, `estimate_only: true` to see the memory needed first.
- Results vary by about one point per action at 100M hands.
- `runouts` (CLI `--runouts`, default 8): a showdown after the last decision's street (an all-in before the flop, a
  pot the tree checks down) is valued over the dealt board and 7 more boards drawn from the cards nobody holds. The
  same game in expectation with less noise: on the 8-max 20bb Octopi benchmark the same distance to a 100M-deal
  reference takes 1.45-1.9x fewer deals (1.2-1.5x less time; the key frequencies vary across seeds at 10M as much as
  with 1 runout at 30M), in push/fold about 3x fewer (2x less time); each deal costs 15-50% more CPU.
  A `.theta` file keeps the number, an `.hrcz` does not: `load` takes `runouts` too, for sampling it on otherwise.
  `runouts: 1` is HRC's sampler; postflop calculations always use 1.
  Reference: [solver reference](reference/solver.md), "Several runouts per showdown"; `results/mc_cache_2026-12-14.md`.
- A repeated `nash` (same arguments and seed) is answered from the solve cache (section 15, "Solve cache").
- `save` writes a `.hrcz` (HRC's format), or theta's `.theta` when the path ends in `.theta` or has no extension;
  `load`, `subtree_from`, `line_stats`, `bunching` and the exports read both (section 12, "Save formats").
  A `.theta` file holds everything the hand was built from, defaults too (`settings.inputs`, [theta-format.md](reference/theta-format.md)):
  it opens as the same hand in a later Theta, and `hand_config` with its `path` gives the call that solves it again. Where this Theta
  values the stacks or the ends of the hand otherwise than the file, `load` says so with both numbers (`file_info.notes`).
  Under FGS the file also holds what the next hands are worth, so it opens without simulating them again. A `.theta` from before 2026-12-28 and an
  `.hrcz` do not: opening one takes as long as FGS took (minutes at a full table, depth 2); `load` it with `save` to a `.theta` once and that file is quick from then on (`convert` works no values out: its `.theta` has them only where the file it was given did).
  A whole-hand save names how its flops were valued (`engine.flopvalues`: `off`, `leafnet` or `realization`). A hand
  solved with flops checked down can be sampled more, also after a strategy reset. A leafnet or realization hand
  cannot: the file does not hold the flop values, so more sampling would check every flop down. Solve it again instead.

**Exact postflop values instead of buckets** (`postflop: {"type": "realization"}`, CLI `--postflop realization`):
**Experimental:** on the 8-max 20bb ChipEV benchmark it is still further from Octopi than the bucket model (mean
gap 2.72 points per action with 6 averaged, smoothed rounds, 2.66 with 8 against the bucket model's 1.43; BB defends 53-60 %
against Octopi's 66-69 %), although the exact postflop values are right (BB realizes 0.72 vs a CO open, as in the
referee) and theta's BB is then close to a best response to its own ranges (results/realize2_2026-12-14). Use the
bucket model (`basic`) for study. How it works: the tree has no betting after the flop, and a pot that two players see the flop of with chips behind is valued by
exact 2-way postflop solves (theta-postflop) with the ranges the preflop solution brings there: each hand class gets
its postflop EV minus its check-down EV as a share of the pot (its equity realization). The preflop solve runs,
the values are computed from its ranges, and it runs again, `rounds` times, then the final `iterations` deals. Works
with a tree script too (its postflop functions are then not used).

    theta --json call nash '{"stacks":[2000,2000,2000,2000,2000,2000,2000,2000],"big_blind":100,"small_blind":50,"ante":12.5, "ante_type": "regular",
      "tree":{"type":"script","source":"..."},"engine":"monte_carlo","iterations":100000000,
      "postflop":{"type":"realization","flops":8,"rounds":2,"round_iterations":50000000}}'
    theta nash --engine mc --tree-script octopi.js --postflop realization --postflop-settings '{"flops":8}' ...
    # best settings so far (results/realize2_2026-12-14, about 50 min at 20bb on the M3 Pro):
    #   {"flops":8,"rounds":6,"average":true,"smooth":0.5,"max_spots":8,"round_iterations":30000000}

**Learned flop values** (`postflop: {"type": "leafnet"}`, CLI `--postflop leafnet`; experimental, opt-in): the same
rounds, with every 2-way end valued by theta's leaf net (a small neural net trained on realization's own exact
single-flop solves of random spots; [reference](reference/leafnet.md)) instead of solves: instant, so every 2-way
end is valued every round; settings `rounds`, `round_iterations`, `average`, `cache_dir`; `THETA_LEAFNET=file.tdat`
uses another net. Under a tournament model (ICM, satellites, MTT ICM, FGS, bounties) the **tournament leaf
net** is used by itself (since 2026-12-26; before, only with `icm: true`): trained on exact flop solves under tournament payoffs and given each end's payoff pressure, read off
the model's value of the stacks after the hand (under FGS: the simulated next hands, so a stack lost postflop is
priced like a bust), it values a class as a share of what the pot is worth in prize money
([reference](reference/leafnet.md#the-tournament-net-icm-mtt-icm-fgs-bounties); experimental;
`THETA_LEAFNET_TOUR=file.tdat` uses another). Without a tournament net it uses the **ICM leaf net**, plain ICM only
([reference](reference/leafnet.md#the-icm-net); `THETA_LEAFNET_ICM=file.tdat`). `icm: false` asks for the chip net under payouts too, which it does not know: 13 to 15 % of the
pot's prize money off and 31 % in satellites, against 2 to 2.5 % and 6.4 %. With two players and no other tables, or one prize, prize money is
linear in chips and the chip net is taken by itself. The EVs with the tournament net need not add up to the prize pool exactly. The answer and the saved hand name the net (`leaf_net`), and `warnings` say how
far it is off and what it was never tested with; in the app: Advanced > Values after the flop > Which leaf net. Against Octopi at 20bb 8-max (results/leafnet_2026-12-14/README.md): mean gap 2.33 points per action
(realization 2.66, buckets 1.43); the BB defends early opens as Octopi does but only 30 % against a BTN open, so it
stays opt-in; the net was trained on only 204 spots this night (more are being generated).

**Three-way flops** (`three_way: true` with `postflop: leafnet` or `realization`; experimental, opt-in, chip EV only):
ends where three players see the flop with chips behind (open + flat + big blind, called squeezes, limped pots) are
valued by the **three-player leaf net** (trained on exact three-way flop solves of theta-postflop's 3-player mode;
[reference](reference/leafnet.md#the-three-player-net)) instead of the mean table of the 2-way ends of their kind.
Those solves round stacks and the pot to 0.01 bb, and each hand's value is net of that rounded stack.
No net ships yet: `THETA_LEAFNET3=file.tdat` names one (results/leafnet3_2026-12-20). Under a tournament model those
ends keep the kind means; four-way ends always do.

    theta nash --engine mc --tree-script octopi.js --postflop leafnet --postflop-settings '{"rounds":6,"average":true}' ...

- Settings: `flops` per spot (default 8, drawn by weight from 44 flop classes; 44 = all), `rounds` (2),
  `round_iterations` (deals before each table computation; default `iterations`), `bets` (postflop tree of the
  solves: `{"flop":[33],"turn":[75],"river":[],"raise":[],"allin":true,"cap":2}` by default, % of the pot),
  `caps.min_bet` (chips; the smallest bet, default one big blind; `"none"`: none, as every hand solved before 2026-12-30, whose
  files say so and give it back),
  `target_pct` (2, held against `accuracy_of`: `"largest gain"` or `"mean gain"`, as `postflop_solve`'s; with `tournament` always the larger) / `max_iterations` (60) per solve, `min_frequency` (0.002) and `max_spots` (16): the
  most frequent 2-way ends solved per round, the rest take the mean table of their kind; `damping` (0: each
  round's table is `(1 - damping) * new + damping * previous`); `average` (false; true: each round's table is the
  average of all rounds' so far, round r weighted r, and each round solves another draw of flops, so the average
  covers more of the 44: the fixed point of "tables from ranges, ranges from tables"); `smooth` (0-1, default 0:
  shrink each solved table toward a least-squares fit on hand features, equity against the opponent's range, pair,
  suited, ranks and gap, which removes part of the flop sample's per-class noise); `bets.donk` (leads of the player
  out of position on the turn and river; default the street's sizes); `floor` (0.002: every combo gets a postflop
  value), `cache_dir` (default `realize` in theta's cache directory: `THETA_CACHE_DIR`, else `~/Library/Caches/theta` on
  macOS, `%LOCALAPPDATA%\theta\cache` on Windows, `$XDG_CACHE_HOME/theta` or `~/.cache/theta` on Linux; until December 2026
  the tables were in `~/.cache/theta/realize` on every system, and theta moves them on first use); a repeat run with
  the same hand, tree, model and settings samples every round again and reads the flop solves instead of solving them; with
  one thread its answer is the first run's, bit for bit; `rounds` is not part of the key, so a run with more rounds
  reuses the earlier rounds' solves; a rebuilt or updated theta solves again (so tables with the two players' positions swapped,
  `results/realize_order_2026-12-21`, are not read); `""` for no cache). The leaf net solves
  no flop and keeps no files. Until 2026-12-21 a repeat run without `average` or `smooth` skipped the sampling and
  valued flops with ranges in which every hand plays every action equally often: solve such repeated runs again.
- **Preflop nodelocks and the flop values** (`nodelocks_in_rounds`, `postflop: leafnet` or `realization`; default
  on since 2026-12-22): a nodelock re-solves the whole hand. The call's `locks` and `frequency_locks` go on before the
  first round (after `lock_after` deals, then `reset`), so every flop is valued with the ranges of the nodelocked game;
  same deals, same cost, and the nodelocks are part of the round files' key (`realization.nodelocks_in_rounds:
  true` when the rounds had them). `false` gives the behaviour before 2026-12-22: the rounds play the game **without** the
  nodelocks, which go on only for the final sampling, so the flop values ignore a preflop nodelock (against a BTN
  nodelocked to open 80 %, BB then folds 9.9 % instead of 1.6 %; results/nodelock_flops_2026-12-22). Nodelocked
  leafnet/realization solves made before then were valued that way: solve them again.
- Convergence: each round's line (and `realization.rounds[].change`, `frequency_moved`) says how far the tables moved
  (root mean square per class, share of the pot) and how much the ends' frequencies moved (% of deals) since the
  previous round.
- The output has `realization.rounds[]`: per end its players, pot, SPR, frequency, where its table came from
  (`solved`, `cached`, `kind mean`, `kind mean (multiway)`, `check-down`), and per player the check-down and postflop
  share of the pot and `R`.
- Pots of three or more players take the mean tables of the solved 2-way ends (out of position or last to act,
  by stack-to-pot ratio). Chip EV is exact; with ICM or bounties the pot share is applied in the model's units.
- **Tournament payoffs** (`tournament: true`, 2026-12-20; ICM, MTT ICM, FGS, bounties): each flop solve pays its
  terminals what the solve's own equity model says the stacks after the hand are worth (under FGS: the simulated
  next hands from those stacks, then ICM; a stack of 0 busts its owner), read off 33 points of each end's value
  curve (`realize::end_curve`). So a player who risks a stack postflop pays for it in prize money, as when
  going all-in preflop. Without it the flops are solved for chips and each class's pot share is applied as a share of the
  pot's prize-money swing (as if the tournament changed nothing after the flop). Same cost per flop as a chip solve,
  plus the curve (FGS: one valuation of the next hands per point, seconds). How far the two are apart:
  results/leafnet_fgs_2026-12-20/README.md.
- Cost: one exact solve per flop per solved end, about 8-13 s per flop at 20bb on the M3 Pro (two flops at a time, about 0.7 GB each,
  each on every core): 8 ends x 8 flops is about 18 minutes per round; the check-down sampling itself is fast
  (50M deals in about 30 s). Results: `results/realize_2026-12-14`. Details: `crates/theta-preflop/README.md`, "Equity realization".

Reference: [solver reference](reference/solver.md), "Monte Carlo engine" and "Card abstractions".

## 9. 2-way postflop solving

Exact 2-way postflop solving (no card abstraction), Pio-style trees, theta-postflop's DCFR engine. Every front end
has it: operations `postflop_solve`, `postflop_node`, `postflop_lock`, `postflop_locks`, `postflop_save`,
`postflop_load`, `postflop_close` and `upi` (CLI `theta postflop ...` and `theta upi`, HTTP, MCP).

**Solve** (`postflop_solve`): board (flop, turn or river), `pot`, effective `stack`, the two ranges, bet sizes, and
when to stop. The result has a `handle`: the solved tree stays open (server, MCP) until `postflop_close`. Open trees
share a memory budget (`THETA_OPEN_SOLVES_MB`, §15): over it, the ones used longest ago are moved to a file and read
back, with the same numbers, the next time their handle is used.

    theta postflop solve --board Kh7d2c5s --pot 100 --stack 150 \
      --oop "AA,KK,AK,KQs,QJs,JTs,T9s,98s,76s" --ip "QQ-88,AQ,KQ,KJs,QJs,JTs" \
      --bet 50 --raise a --accuracy 1 --ante 0 --save turn.theta

    theta --json call postflop_solve '{"board":"KcQd7h4s2c","pot":100,"stack":100,"oop_range":"KK,65s","ip_range":"QQ",
      "bets":{"river":{"bet":"100","raise":""}},"accuracy":0.5,"max_iterations":1000}'

- **Ranges:** Pio text (`"AA,KK:0.5,AhKh"`, or 1326 weights in Pio's hand order), HRC notation (`"22+, A2s+, KTo+,
  76s:0.5"`), `{"gtow": {...}}` (GTO Wizard, section 11) or `{"combos": [1326 weights]}`.
- **Bet sizes** (`bets`), like Pio's tree builder: per street (`flop`, `turn`, `river`) for both players, and per player
  to override, under the player's name (`oop` and `ip`; where the call gives `seats`, the two seats instead, as `"BB"` and `"BTN"`): `bet` (% of the pot), `raise` (% of the pot after calling), `donk` (OOP leading into the
  previous street's aggressor); `"a"` adds an all-in, `""` none. Default `bet "33,75"`, `raise "60"`. Also `cap`
  (bets + raises per street), `allin_threshold` (Pio's add-all-in threshold). CLI: `--bet`, `--raise` for every
  street, `--bets JSON` for the rest.
- **Raise sizes by raise level** (2026-12-17): one `raise` list serves every raise of the street unless it is split by
  level with `|`: `"raise": "33,55 | a"` raises 33 % or 55 % the first time (level 1, facing the street's bet), and
  the re-raise (level 2) and every later raise only all-in; `"60 | 40 | 25"` raises 60 %, re-raises 40 %, then 25 % at
  every deeper level (the last level repeats). An array of lists works too: `[[33, 55], ["a"]]`. An empty level
  (`"60 | | 25"`) offers no sized raise there. GTO Wizard's library trees use other sizes per level (turn: 33 / 55 %,
  then all-in), so this builds them exactly (`results/raise_levels_2026-12-17/`). `"a"` in any level turns on the
  street's all-in, as in a plain list. A plain list builds the same tree as before, bit for bit. Pio's UPI has no
  such setting (its trees are `add_line` lists); theta's `set_bet_sizes` takes `raise2`, `raise3`, ... for levels 2,
  3, ... (`set_bet_sizes oop,turn,raise2,a`; the deepest level set repeats below it). CLI: `--raise "33,55 | a"`. The
  app's Raise % pot fields take the same text.
- **GTO Wizard's all-in threshold** (`allin_commit`, 2026-12-17): a bet or raise that puts in at least this share of
  the player's chips behind becomes all-in (kept once). A number for every street, or `{"flop": 0.65, "turn": 0.65}`;
  off by default. GTO Wizard's library trees use 0.65 on the flop and turn (measured on its turns; its river menus keep
  bigger raises). Not Pio's `allin_threshold` (which looks at the pot left behind). With raises by level and
  no-limit's smallest raise (Pio's trees do not have it), theta builds GTO
  Wizard's library turn trees decision for decision.
- **Bet menus by runout and line** (`runout_bets`, 2026-12-19): GTO Wizard's library trees pick one bet size per
  player per runout and per line (on Ks7d2c4h the BB's river lead is b20, b33, b50, b75 or b100 and the BTN's bet b51,
  b75 or b100 depending on the river card and the turn line), and raise sizes per runout too, so no fixed menu can
  rebuild them. `runout_bets` is a list of rules (or `{"file": "rules.json"}`, a file holding the list or
  `{"rules": [...]}`; the spot keeps, and its saves store, the rules read from the file, not its path,
  so a save loads back after the file moved): `{"street": "river", "cards": "9s", "line": "c:c", "oop": {"bet": "20,a", "donk": "20,a",
  "raise": "33,a | 75,a | a"}, "ip": {"bet": "50.59,a", "raise": "75,a | 75,a | a"}}`. `cards` are the cards dealt
  after the spot's board, turn first (`"4h 9s"`, `"* 9s"` = any turn, `"9s"` on a turn root; absent = any runout);
  `line` is the node path's action tokens since the root with the cards left out (`c` check or call, `b<chips>` a bet
  or raise named by the bettor's chips since the root, as in `r:0:c:b170:c`; `""` = no action before the street;
  absent = any line); `oop` / `ip` (the two seats, as `"BB"` and `"BTN"`, where the call gives `seats`) replace that player's kinds on the street (kinds left out keep `bets`). The
  first matching rule wins; decisions no rule matches keep `bets`. Suit isomorphism mirrors a card only when every menu
  below it matches under the suit swap, and the compact storage gives each river card its own subtree (no shared river
  subtrees), so a per-runout tree can take more memory than the same tree with one menu (`estimate` counts it
  exactly). Rules that repeat `bets` solve bit for bit like no rules. `"spr": [low, high]` (2026-12-20) matches by
  the stack-to-pot ratio when the street begins (chips behind / pot; low included, high left out, `null` = no upper
  bound): `{"street": "river", "spr": [2, 3.5], "oop": {"bet": "20,50,a"}}` gives every river that starts at SPR 2
  to 3.5, on any runout and line, that lead menu. A rule with `spr` names no `cards`. `scripts/gtow_runout_spot.sn` writes the rules
  from GTO Wizard reads (`fixtures/gtow/k72_exact/`); `results/gtow_exact_trees_2026-12-19/` solves GTOW's Ks7d2c4h
  turn root on its own tree.
- **Tree presets** (`tree_preset`, 2026-12-20): `"tree_preset": "gtow_library"` builds GTO Wizard's library tree for
  a 2-way single-raised pot on any board: flop b33 donk and b20 / b33 / b55 / b83 / b125 c-bets, turn b20 / b50
  leads and b20 / b33 / b55 / b83 / b125 / b200 bets, raises 33 % / 55 % then all-in, the all-in threshold 0.65 on
  the flop and turn, cap 4, the min-raise, and on the river GTO Wizard's sizes by the river's starting SPR (two per
  player per band, as `runout_bets` rules with `spr`; GTO Wizard picks one of them per runout):

  | river SPR | OOP lead | IP bet | OOP raises | IP raises |
  |---|---|---|---|---|
  | 3.5 and up | b20, b75 | b50, b100 | 33 % / 75 % / all-in | 75 % / 75 % / all-in |
  | 2 to 3.5 | b20, b50 | b75, b100 | 33 % / 75 % / all-in | 75 % / 75 % / all-in |
  | 1.2 to 2 | b20, b33 | b75, b100 | 33 % / all-in | 33 % / all-in |
  | 0.5 to 1.2 | b33, b50 | b50, b75 | all-in | all-in |
  | below 0.5 | b20, b33 | all-in only | all-in | all-in |

  Derived from GTO Wizard's 8-max MTT library, BTN vs BB at 40bb (the Ks7d2c4h turn root's 1,250 decisions read
  per runout and the six library flops' saved rivers, which all fall in their band); how close it gets is measured
  by the match suite (section 11, `results/gtow_suite_2026-12-20/`). Settings the call gives win (`bets` as a whole,
  `cap`, `allin_commit`, `caps.min_bet`); its `runout_bets` rules come first. Opt-in: the default tree is unchanged.
  GTO Wizard rounds amounts to 0.05bb: at 100 chips per bb add `chip_unit: 5`. Not for 3-bet pots (GTO Wizard's
  library uses other menus there: the BB's flop c-bets are b10 / b25 / b50 / b75 / b100 in the 40bb BTN vs BB 3-bet
  pot) nor multiway.
- **Chip rounding** (`chip_unit`, chips): bet and raise totals are rounded to the nearest multiple (default 1, whole
  chips; 0.01 when a size would otherwise move). GTO Wizard computes raises as exact % (33 % / 55 % of the pot after
  calling) and rounds to 0.05bb: `chip_unit: 5` at 100 chips per bb, with those %, rebuilds its turn raises to the chip
  (the 33.19 % fitted to one node missed eight by up to 0.07bb).
- **Stopping:** `accuracy` (% of the pot, held against what `accuracy_of` names, below; default 0.05 on a flop, 0.5 on a turn or a river: decided
  2026-12-20, results/flop_target_2026-12-20; Fast mode 1.5), `max_iterations` (2000 on a flop, 1200 on a turn or a river: decided 2026-12-20), `time_limit`
  (seconds; `run.stopped_by` says what stopped it), `spike_guard` / `spike_grace` (the last-iterate modes go on
  through a spike at a limit and flag the answer if it lasts: "Spike guard" below; `run.checks` lists every check),
  `settle` (stop at the target only once the first decisions' frequencies have settled, else flag the answer:
  "Settled-root check" below; off by default, on in `postflop_report` and Play; `"early"`: stop at the target or
  earlier once the street's first decisions have settled under a minimum accuracy, the app's Sims solves).
  `mode: "fast"` is the fast study mode (1.5 % of the pot or 60 s,
  a simpler tree where needed, the accuracy reached in `accuracy`; §15 "Fast mode and Default mode"). `threads` (0 = every
  core), `memory_mb` (refuse a tree that needs more). `save_precision: "strategy16"` writes a `.theta` save with
  16-bit strategies (about 4x smaller, for viewing). As an HTTP job (`POST /api/jobs/postflop_solve`) the progress has
  `iterations`, `exploitability_pct`, `weaker_side`, `worst_gain` and `ev` after every check; cancelling returns the tree as it is.
- **Result:** `game_value` (each player's chips of the pot), `exploitability` / `exploitability_pct`, `weaker_side`, `worst_gain`, `best_response`,
  `iterations`, and `root`: the node report below.
- **When it is exact enough** (`accuracy_of`; the owner, 2026-12-27): `"largest gain"` (the default): the solve stops when *each* player's mistake, what that player could
  still win by switching to the best response, is within `accuracy`. `"mean gain"`: when the average of the two is, the rule until 2026-12-28; it takes fewer iterations and one
  player can be up to twice as far off (what it costs: `results/stop_rule_2026-12-28`). One name with the same two words in every operation that solves a 2-way pot (two players left in the hand, however many were dealt in):
  `postflop_solve`, `postflop_lock`, `postflop_ladder`, `postflop_trust`, `postflop_resolve`, `postflop_play_as_model` (these five go on by the spot's own rule where the call
  names none, as the app does; one that names another changes the spot's, and its file's, only when it iterates), `postflop_auto_sizing`, `my_hands`, `play_new`, in the `spot` of `postflop_report`, `postflop_patterns` and `postflop_best_size`, and in `nash` under
  `postflop: {"type": "realization"}`; on the command line `--accuracy-of largest-gain` or `mean-gain`. `run.accuracy_of` and a file's `settings.target.accuracy_of` say which rule a
  solve stopped by; a file from before the setting says the mean. It is not part of the game: a spot's fingerprint is the same by either rule. Three and more players always stop by
  the largest gain. **Pio's** algorithms (`algorithm` other than theta) and text commands (`upi`) stop by the average whatever is set, as Pio does, and their answers say so.
- **Solved again** (since 2026-12-29; until then to 0.5 % whatever the spot was solved to): an operation that solves an open spot again (`postflop_lock` with its unlock and undo, `postflop_play_as_model`,
  `postflop_trust`, `postflop_resolve`) without an `accuracy` goes to the one the spot was last solved to, by the same rule and with at least its iteration limit (never less than a new solve's: 2000 on a flop,
  1200 on a turn or a river): a flop at 0.05 % is at 0.05 % again after a nodelock, which takes longer than 0.5 % did. A spot that ran its iterations out (`accuracy: 0`) goes to what it had reached, at least 0.001 %; an exact answer to a player model (nothing left to solve) leaves the target as it was, unless the call names an accuracy above 0 (`run.target_stays_pct`). An `accuracy` the
  call names wins and is the spot's from then on, in its file too; a call that iterates nothing (`max_iterations: 0`) changes neither. No time limit stops these solves. `postflop_load` with `resolve: true` goes
  to the file's accuracy in the same way, not to its number of iterations. The steps of `postflop_ladder` and the private copy `postflop_why` may need are solved to the spot's accuracy too, as they are compared
  with it, and leave the spot's own as it is. `run.target_exploitability_pct` is the target, `run.target_from` where it is from ("the call's", "the solve's own", "what the solve had reached", "the least a solve again goes to, as the solve had reached less", "a new solve's"; a ladder's
  `accuracy_from`), `run.converged` whether it got there; the text says so when a limit came first. `postflop_load`'s `target` says what an opened spot goes to, and its `inputs.tree` the tree it was solved on, with the sizes nobody typed.
- **Accuracy, and the weaker side:** `exploitability` is the average of the two players' gains, by whichever rule the solve stops. What a player could still gain by
  switching is left open by the *other* player's strategy, so an answer names both: `weaker_side` `{player, gain_pct}`, whose strategy is the less exact, and `worst_gain`
  `{player, gain, gain_pct}`, who could still win that much against it (at most twice the average); each with `seat` where the spot names its seats. BTN could still gain 0.55%:
  `0.30% of the pot (weaker side: BB, 0.55%)`, in the texts and the app; nothing in brackets where both are as exact to the digits shown. The unit is that of `exploitability`
  (payout units under ICM); nodelocks are kept; with "trust the read" the sides are the hero and the villain, his read and his free play weighed by the trust. A report names its
  `least_exact` flop, against a player model by the solve against it (`against_model`). Why the average is what `exploitability` names: `docs/design/two_way_accuracy_2026-12-25.md`.
- **Algorithm:** `algorithm: "theta"` (default) is theta's fast DCFR kernel; `"auto"`, `"v4_small"`, `"pio_cfr"`, ...
  are PioSOLVER's algorithms as theta-upi emulates them (the same numbers as the `theta-upi` program).
- **Memory: the suit-isomorphic tree** (`isomorphic`, default true, algorithm `"theta"` only): a turn or river card
  whose suit is interchangeable with a lower one (same board ranks in both suits, both ranges symmetric under the swap)
  is not built; it is read through its twin with the suits swapped. Same results as the full tree (game values,
  exploitability, every node and hand, every card), less memory: a monotone flop about a third of the full tree, a
  two-tone flop about 60 %, a rainbow flop the same (peak RSS through `theta postflop solve`, 75 % + all-in, BB defend
  vs BTN open: Ks7s2s 1.92 -> 0.36 GB, Ks7s2h 1.92 -> 0.74 GB, Kh7d2c 1.38 -> 1.19 GB; `results/iso_api_2026-12-14.md`). The same
  setting builds rivers that differ only in a card nobody can hold once ("Dead-card rivers", section 9): on narrow
  ranges that makes a rainbow board's tree smaller too. The tree stays reduced while you read nodes (`postflop_node`) and under a lock
  that treats suits alike (e.g. hand classes at a flop node). It is expanded to the full tree (the full tree's memory
  from then on) by a lock on one runout or one that treats suits differently (`AhKh` but not `AdKd`, or a frequency
  lock that splits a class), by a `upi` command that
  reads nodes in the spot's session. The estimate (`estimate_only`, the memory limit) counts the tree that is built:
  `memory_bytes` is the isomorphic tree's, `memory_bytes_full_tree` the full one's; the result's `isomorphic` (and
  `tree.isomorphic`) says whether the spot's tree is still reduced, by either rule: it is `true` on a rainbow board
  whose suits do not swap when only dead-card rivers are left out (before 2026-12-23 it was `false` there).
  `false` means every turn and river card is built. (`run.estimate.isomorphic` is the setting, not the outcome.)
  `isomorphic: false` builds the full tree from the start (the Pio algorithms always do).
  Matching suits are solved once with every option, also where that mix of options has no test yet; the answer's `warnings` then name it.
  Exploitability and EVs of a 2-way tree are checked for hands that should play alike and do not (`docs/reference/solver.md`); not covered by that check yet: 3-way solves, WHY's batched walk and "trust the read".
- **Blinds and ante** (`small_blind`, `big_blind`, in the spot's chips; default 0.5 and 1; a cash preset fills its own. `ante`, 0 for none, and `ante_type`, `nash`'s): 1/3, 3/5 and 2500/5000 are given as they are, with every other
  amount in the same chips. They say what a chip is worth: every file has them and opens in its own unit. Under chip EV and ICM they change no answer (the ante's chips are in the pot already). FGS and the continuation
  model play the next hands at them (and say so where the blinds are not given), and `seats` reads the depth of its charts by them. The same fields stand at the top of
  `postflop_solve_multiway` and in the `spot` of every operation that takes one.
- **An ante is never guessed.** Where it changes the answer (every hand before the flop; after it FGS and the continuation model), a call without `ante` is refused: `ante: 0` says there is none. An ante above 0 needs `ante_type`
  (`regular`: every player; `bb_blind_first`, `bb_ante_first`: the big blind for the table), also where only `next_level` has one; `next_level` needs its `ante`, and `ante_type` needs `ante`. After the flop under chip EV and
  ICM a call that keeps nothing may leave it out. **Every file says it**, 0 for none: a call with `save` (or `keep_trees`) and no ante is refused before it solves; `postflop_save` takes `ante` and `ante_type` for a spot
  that was solved without them (they fill in what was not said and change nothing that was); the solve cache keeps no such solve (`not_cached` says so; the tables of
  `postflop_report` and `postflop_patterns` are no spot's file: the cache keeps those without an ante too). A cash preset, a hand history and a saved file state theirs. The same holds for `play_new` and on the command line (`--blinds big,small,ante`).
- **Payout models:** `equity` takes exactly `nash`'s JSON (section 6): `chip_ev` (with `rake`), `icm`, `mtt_icm`,
  `fgs`, `satellite`, each with `bounty` (`knockout`, `progressive`). `table` gives the stacks: `stacks` (OOP's and
  IP's chips behind, default `stack` each; `stack` is the shorter of the two: with both above it nobody can be knocked out, and the answer warns), `other_stacks` (players not in the hand; they keep their stacks). The blinds
  and the ante are the spot's. A progressive bounty's `bounties` are then in the order OOP, IP, others.
  **FGS and the continuation model need the seating** with three or more players at the table, because they play the next hands and the blinds move
  on from where everyone sits (below); without it the solve is refused.
  Every terminal's end state is valued once by theta-preflop (the same valuation as preflop) and the engine solves the
  general-sum game; values are then in payout units (`units: "payouts"`), and `gain` gives each player's
  best-response gain. Assumption: each of the two players starts the hand with its chips behind plus half the pot.

      theta --json call postflop_solve '{"board":"KcQd7h4s2c","pot":100,"stack":100,"oop_range":"KK,65s","ip_range":"QQ",
        "bets":{"river":{"bet":"100","raise":""}},"equity":{"model":"icm","payouts":[50,50]},
        "table":{"stacks":[100,100],"other_stacks":[150]}}'

  **The seating** (`fgs`, `continuation`): instead of `other_stacks`, give `table_stacks`, every player's chips behind as the spot starts, in
  preflop order with the big blind last (`[.., BTN, SB, BB]`; after a dead small blind `[.., BTN, BB]`; empty seats left out), and
  `seats`, the places of OOP and IP in it, from 0. BB against BTN at a 4-handed table, stacks behind CO 500, BTN 700, SB 400,
  BB 500, blinds 100/50, ante 12.5 from every player:

      theta --json call postflop_solve '{"board":"Ks8d4c2h7s","pot":450,"stack":500,"oop_range":"22+,A2s+,KTs+","ip_range":"22+,A2+,K9+",
        "bets":{"river":{"bet":"75,a","raise":"a"}},"equity":{"model":"fgs","payouts":[50,30,20]},
        "table":{"table_stacks":[500,700,400,500],"seats":[3,1]},"small_blind":50,"big_blind":100,"ante":12.5, "ante_type": "regular"}'

  With `table_stacks`, `bounties` are in its order, and `stacks` can be left out. With two players at the table nothing
  is needed: IP is the button and small blind, OOP the big blind. `ante_type` (`bb_blind_first`, `bb_ante_first`) and
  `moving_button` are `nash`'s and shape the next hands. A dead small blind in this hand needs no key: the next hand's
  blinds follow from this hand's big blind, so nothing after the hand depends on it. The other models value stacks, not
  seats, and give the same numbers either way.
  Before 2026-12-24 both models took OOP, IP, others as the seats, so OOP posted the big blind twice in a
  row; how much it moved: `results/fgs_postflop_seating_2026-12-24/README.md`.

  On that bubble IP calls the all-in clearly less than under chip EV, a knockout bounty of 0 is the same as ICM, and a
  40 bounty makes IP call wider (tested in `crates/theta-api/tests/postflop_solver.rs`). Node, action and hand EVs
  (`postflop_node`) are in the model's units too (`ev_units: "payout"`), like game values, gains and strategies
  (`units: "payouts"`). Exploitability is then reported as a % of `pot_value`, what the pot is worth in $
  (half of each player's value of winning it over losing it), and `accuracy` stops on the gains as a % of that.
- **Exact sizes:** Pio puts whole chips in the pot. theta does too while that keeps every size within 3%; otherwise
  (small pots in bb, e.g. 75% of a pot of 10) it builds the tree in hundredths of a chip, so the bet is 7.50 and its
  token `b7.50`.
- **Rake and live caps:** `rake: {fraction, cap, type}` (a postflop pot is always raked, fold or showdown),
  `caps: {max_bet, max_bet_total, max_raises_per_street, bet_increment, min_bet}` (theta-preflop's semantics: sizes above
  a cap become the cap, rounded down to a whole `chip_unit`; all-in only within the cap as typed; where the smallest raise is more
  than the stack, all-in for less; a cap below one `chip_unit` is refused; `min_bet` is rounded up to a whole one) and `cash: "wa-1-3"` / `"wa-3-5-10"` as in section 7 (with its blinds).
  **The smallest bet is one big blind** where `big_blind` (or a cash game) is given; `min_bet` is for a larger one, or `"none"`. Without `big_blind` there is no smallest
  bet: name it (docs/reference/solver.md). **A raise goes up by at least the last bet or raise**, always, for any number of players; only an all-in may be less. PioSolver
  builds raises below that, which poker does not allow: a tree of its sizes has the smallest legal raise there.

- **Bunching** (`bunching`): the cards of the players who folded before the flop are not random (folded hands are
  weaker, so high cards stay in the deck a little more often). Name the folded players' folding ranges and every
  terminal is weighted by their chance of holding none of its cards (theta kernel only). **On by default since
  2026-12-24 wherever the solve knows who folded**, with the cheap `marginal` method; `"bunching": "none"` turns it off:

  | Spot from | Without a `bunching` argument |
  |---|---|
  | `postflop_solve` (API, CLI, MCP), both ranges `{"gtow": {file, line, actor}}` from one file at the line that closes the betting | on: that line's folds |
  | `postflop_solve` with typed ranges and `seats` (below) | on: Theta's 8-max charts by the seats |
  | `postflop_solve` with typed ranges alone | off; `run.bunching` says who folded is not known and what to give |
  | `postflop_report`, `report_queue`, `postflop_best_size`, `postflop_patterns`, `postflop_auto_sizing` | as `postflop_solve`, from their `spot`; the answer's `bunching` says what was used |
  | The app: a flop opened from a preflop line (Preflop, Sims) | on: the line's folds |
  | The app: a spot typed into the form, a range taken with "From preflop…" | on: the charts by the form's two positions; the preflop line's own folds where the range came from one |
  | My Hands (`my_hands`), Practice | on: the charts by the hand's line, 2 to 9 players. Off, with the reason in the spot, only when nobody folded or the charts know none of the folds |
  | `postflop_solve_multiway` | on where every range is `{"gtow"}` at one closed line, or with `seats`; else off, with the reason |
  | Play | nobody has folded: always two players |
  | Pio's algorithms, `theta-upi` | off (they promise another program's numbers) |


      theta --json call postflop_solve '{"board":"Kh7d2c5s9h","pot":550,"stack":1800,"oop_range":"...","ip_range":"...",
        "bunching":{"default":"8max","in_pot":["BTN","BB"],"depth_bb":20}}'
      "bunching":{"folded":[{"seat":"U8","range":"22-55,A2s-A8s,..."},{"seat":"SB","range":{"classes":[169 weights]}}]}
      "bunching":{"from_gtow":{"file":"full_8max_20bb.json","line":"F-F-F-F-F-R2-F-C"},"method":"exact"}
      "bunching":{"from_preflop":{"file":"hand.hrcz","node":"3","action":1}}

  `seats` says where the players of typed ranges sat, and the charts give the rest:

      "seats":{"oop":"BB","ip":"BTN"},"small_blind":50,"big_blind":100       // the spot's own blinds (or in seats "depth_bb":20)
      "seats":{"oop":"CO","ip":"BTN","players":6,"depth_bb":40,"pot_type":"3bet"}
      "seats":{"in_pot":["SB","BB","BTN"]},"small_blind":50,"big_blind":100  // 3 players

  The stacks before the flop (behind plus an even share of the pot) pick the chart. `players` is the pot's players and
  `table.other_stacks` when those are given, else 8 (9 with U9 in the pot). `pot_type` `auto` reads the pot: up to 2bb a player
  limped, from 5bb a 3-bet pot. `raiser`, `three_bettor`, `left_out` and `dead_sb` describe other lines. Seats no table has
  are an error. `bunching` wins over `seats`: `"none"` stays off, a method alone uses the seats' folds.

  `default: "8max"` takes theta's table (GTO Wizard custom trees, 8-max ChipEV, equal stacks, BB ante 1bb, 10-100bb):
  seats before the first raiser (`raiser`, by default the first of `in_pot`) folded when folded to, seats after it folded facing
  the open; in a limped pot (`limped`) seats behind the limper as if it had opened (the charts have no limped pots; with the
  folds of an unopened pot the strategy could lose more than with no bunching at all). U9 of a nine-handed table uses U8's charts. Seats that
  folded after putting chips in (`left_out`) keep random cards: the charts do not know what they held.
  In a 3-bet pot add `"three_bettor": "BTN"`: the seats behind the 3-bettor folded to two raises, nearly every hand, and
  are left out (with the charts' folds to an open there the strategy loses more than with no bunching at all).
  `from_gtow` reads every `F` of a saved GTO Wizard line with the range that folds there; `from_preflop` every fold on
  the line of a solved preflop hand (`nash`'s save or a viewer save, `node` / `action` as the `bunching` operation),
  each folding range the product of that player's strategies along the line. `method`: `marginal`
  (default; about 1.1x the time per iteration on GPUs and Apple silicon, on other CPUs 1.35x on flops, 1.8x on turns and 2.2x on rivers, where solves without it have a faster river walk; ~5% of the effect on the weights,
  within 0.002bb of separable in every solve measured), `separable` (about 5x the time per iteration, CPU only, error
  ~0.5% of the effect; the default before 2026-12-24, and what an older save without a method was solved with),
  `exact` (a weight per hand pair and board, river and turn roots; refused over 2 GB), `none` (off). `players`: with
  `default`, the table's size, 2 to 9 (6: LJ to BB). A spot whose bunching is off for a reason of its own holds
  `{"method":"none","reason":"..."}`, so that a save opened again does not read as switched off by the user. CLI: `--bunching none|marginal|separable|exact` or the JSON,
  `--in-pot BTN,BB --depth-bb 20 [--players 6]` for the seats. `counting`: `auto` (exact up to three folded
  players, beyond that sampled deals: 500,000 for `marginal`, 4 M for `separable` and in multiway solves), `exact` (groups of three), `{"groups": g}`, `{"samples": n}`. The estimate and
  the run report `bunching` (folded seats, method, counting, memory, build time).
  **Narrow folds**: `marginal` weighs each live hand alone, so it goes wrong where the folded players hold cards that the players in the pot
  need (KK folded, AK against KQ on a king: a pair that can never come). `run.bunching.misdealt_share` is the share of deals it gives to
  the wrong hands; over 0.005 for each pair of players (0.002 on a flop with folded ranges you typed: the charts' folds and a line's are safer there) the answer carries `run.bunching.warning` (also in `warnings` and the text), with the
  size of the error, and says that the exploitability is against the approximate model. A 2-way turn or river whose method you did not
  name is solved with `exact` there by itself (`run.bunching.why_exact`; where `exact` cannot run, `why_not_exact` says so and the cheap
  method's answer has the warning; `estimate_only` names the method that will run, with its time and memory); a method you name stays, also beside `seats`, and a save opened again keeps the method it was solved with. Flops and 3-way pots keep the cheap method with the warning. A
  report lists such flops in `narrow_fold_flops`. Lines of ordinary charts stay under it at every depth (`results/bunching_everywhere_2026-12-24`). BTN vs BB at 20bb moves the BB's EV
  by about +0.04bb on a K-high river (`results/bunching_2026-12-14.md`). **Solve again** flops and turns solved
  with `bunching` under ICM, satellite or bounty payoffs before 2026-12-24: some were far from equilibrium and did not say so. Under
  chip EV separable solves run far past the default accuracy need it (measured: 0.005 % reported, 0.025 % true), and, bunching
  or not, long solves with very narrow ranges on boards with matching suits (plain storage: 0.12 % reported, 3.1 % true after 2,000 iterations;
  `low_memory`: 2.3 % and 26.7 %;
  `results/2way_bunching_baseline_2026-12-24`). `postflop_solve_multiway` takes the same
  `bunching` (always the marginal model). Details: [theta-postflop's README](../crates/theta-postflop/README.md#bunching).

**Read any node** (`postflop_node`): by action line or Pio path. (A solved spot is open in the program that solved it. The examples here and below that
name one, `pf1`, are for a running server: `POST /api/<operation>` with the same arguments, `"handle": "pf1"` given to the solve. On the command line
each `theta call` is a program of its own: give the solve a `save` and the next call its `file`, or use `theta postflop`.)

    theta --json call postflop_node '{"handle":"pf1","line":"check, bet 50, call, Ah"}'
    theta postflop node turn.theta --line "x, x, Ah, bet 75"

Line items: `x`/`check`, `c`/`call`, `f`/`fold`, `bet 33` / `raise 60` (the size nearest that % of the pot),
`b120` (Pio token: to 120 chips invested since the start), `allin`, a card at a chance node; or a Pio path
`r:0:c:b50:c:Ah`; `""` is the root. A decision reports who acts, `pot`, `pot_start` (when the street began), `to_call`, `behind` (`oop`, `ip`), `spr` (of the street), `actions` (label, `frequency`,
`ev`, size), `grid` (per hand class of the player to act: `combos`, `strategy` in action order, `ev`, `equity`,
`action_ev`), and both players' `combos`, `ev`, `equity` and per-class range. `hands: true` adds every hand. A
chance node lists the `cards`. EVs are Pio's: chips won from the pot minus chips put in after the start of the spot.
A player's `ev` and `equity` (also in `values`) are means over his hands weighted by reach x matchups, once (before 2026-12-17 the reach counted twice, `results/postflop_node_fields_2026-12-17/`).

**EV, EQ and EQR** (GTO Wizard's three numbers; `theta_postflop::eqr`, results/ev_eq_eqr_2026-12-16):

- **EQ:** a hand's raw equity against the other player's range at the node, weighted by his reach there, with card
  removal: its share of the pot if the rest of the board is dealt with no more betting (every runout enumerated,
  the same numbers as Pio's `calc_eq_node`).
- **EV:** theta's per-hand EV above (Pio's convention): the chips the hand ends with from the pot minus every chip it
  puts in from the root of the spot. A player who has put $I$ in since the root therefore has
  EV $=$ (its share of the current pot) $- I$; GTO Wizard's EV is that share. At the root, and for a player who has
  put nothing in since, the two are the same.
- **EQR:** $\mathrm{EQR} = \dfrac{\mathrm{EV} + I}{\mathrm{EQ} \times P}$ with $P$ **GTO Wizard's pot** (our
  decision, 2026-12-17; measured exactly on GTOW's library, `fixtures/gtow/README.md`): the pot when the street began,
  plus the player's own chips on this street, plus those chips once more for the player **facing a bet**
  (`eqr_pot` in the reply, per player; `theta_postflop::eqr::eqr_pot`). With no bet outstanding (a street's first
  decision, after a check) $P$ is the whole pot (`pot`). Facing a bet, $P$ leaves out the bet still to call; the
  bettor's $P$ leaves out the other player's chips on the street. In general $P$ = the street's starting pot + the
  player's chips on the street + his chips on the street when he last decided (now, for the player to act): after a
  re-raise the re-raiser's chips from before it count once more (BB bets 1.7, BTN raises to 10.6, BB re-raises to
  36.5: BB's $P = 8.5 + 36.5 + 1.7 = 46.7$, BTN's $8.5 + 2 \times 10.6 = 29.7$). GTO Wizard's range totals follow
  this on all 148 turn and river nodes of `fixtures/gtow` (`results/eqr_gtow_pot_2026-12-17/`). Blank (`null`) where EQ is 0 or the hand cannot
  reach the node. Worked examples: pot 10 with no bet outstanding, a hand with 40% EQ has a fair share of 4; if its
  pot-share EV is 3.2, EQR $= 3.2 / 4 = 80\%$. **Facing a bet:** Ks7d2c river, pot 8.5, BTN bets 4.3 (pot 12.8).
  The BB facing it has $P = 8.5$ (none of his own chips in on the river yet): his range's EV 2.15, EQ 35.4%, so
  EQR $= 2.15 / (0.354 \times 8.5) = 71\%$ (GTO Wizard's number; over the whole pot of 12.8 it read 47% before
  2026-12-17). The BTN's $P = 8.5 + 4.3 = 12.8$. If instead the BB bets 1.7 and the BTN raises to 10.6 (pot 20.8):
  the BB facing the raise has $P = 8.5 + 2 \times 1.7 = 11.9$, the BTN $P = 8.5 + 10.6 = 19.1$. After a player bets,
  theta's EV is the pot share minus the bet (the bet counts as spent); EQR adds it back.
- **Ranges and classes:** EV, EQ and EQR averaged over the hands with weights reach x matchups (the opponent's
  reach that shares no card with the hand); the range's EQR is its pot-share EV over (its EQ x P), so bluffs that
  win the pot with no equity raise it. At the root the range EV is the game value.
- **Under ICM / bounties** (`ev_units: "payout"`): EV is in payout units, which have no pot share, so EQR comes from
  the chip EV of the same strategies; the reply gives that chip EV beside it (`chip_ev`, in chips) and says so in
  `eqr_note`. Without a chip EV EQR does not exist (`null`). EQR is defined at decisions only (a chance node has no
  pot of its own in the reply).
- **ICM EV units** (GTO Wizard's; `ev_units: "payout"` with a ladder: icm, mtt_icm, fgs, continuation): each
  decision of `postflop_node` has `icm_units` with the basis (`chips_in_play`: every stack behind of every player
  left plus the pot; `prizes_left`: the ladder's places 1 to the players left, bounties not included; `pot`;
  `table_ev`: OOP's + IP's EV here), each player's `fold_value` (his EV if he folded now) and `per_payout` (one
  payout unit in each unit), and every grid cell, hand and class value carries `icm_units`: `usd` (EV − fold value),
  `cste` (`usd` × chips in play ÷ prizes left, in bb), `cste_pot` (CSTE ÷ pot, 1 = 100%) and `teq` (`usd` ÷ table EV).
  One function computes them (`theta_payout::evunits::ev_units`). GTO Wizard's own chip count can differ (its
  K♠7♦2♣ example implies 366.2bb where 9 × its average stack is 353.75bb), so its CSTE can differ by a few % while
  the ratios match. The app's range viewer offers these units in an EV unit select (chip EV in bb stays the default;
  none under chip EV).
- **Where the app shows EQR:** only where it exists. A node, grid or table where EQR is not defined at all (ICM
  without a chip EV; preflop by default, below) has no EQR column, value or legend; inside a node that has EQR, a
  hand with EQ 0 shows "–" (GTO Wizard sends 0 there). The API keeps returning `null` where EQR is undefined.

The fields (all added 2026-12-16; nothing else changed): each player's `values` (`ev`, `eq`, `eqr`, under a payout
model `chip_ev`) at every node; at a decision each `grid` cell's `eqr` (and `chip_ev`); with `hands: true` each hand's
`eqr` (and `chip_ev`), each player's `hand_eqr` (1326, Pio's order, `null` where not defined; `hand_chip_ev` under a
payout model) and `class_values` (per hand class of both players: `combos`, `ev`, `eq`, `eqr`). At a decision
`eqr_pot` (`oop`, `ip`: each player's $P$, added 2026-12-17). The text reply adds an EQR line with each $P$. The older `ev` / `equity` beside them are the same numbers.

**What an average weighs** (since 2026-12-26, the same in every answer and on the page): a hand counts in an EV or an
equity as often as it is dealt there, its reach x the opponent's combos it leaves; for an action's EV also x how often the
hand takes it. With three or more players it is the weight of the deals in which all the others have a hand. So the
actions' EVs, each as often as it is taken in those deals, add up to the range's EV, and the players' equities to 100 %. The
shown frequencies are by reach alone, so with those the sum fits only nearly. A hand that leaves
the opponent no combo has no EV and is left out. With `hands: true` each hand has its `ev_weight` beside `weight` (its
reach), and each player `hand_ev_weight` (1326); a 3-way decision has `ev_weight` per hand, as shares of the deals.
`postflop_report` rows add
`oop.eqr` / `ip.eqr` (at the root).

**Node locking** (`postflop_lock`) locks a decision, solves again (the rest of the tree adapts; as a job with
progress) and returns `before` / `after` game values and `compare` (each action's frequency and EV, each player's EV
at the node, before and after):

    theta --json call postflop_lock '{"handle":"pf1","line":"","strategy":{"all":[0,1]}}'           # every hand: 2nd action
    theta --json call postflop_lock '{"handle":"pf1","line":"","strategy":{"KK":[1,0],"AhKh":[0.5,0.5]}}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","ranges":{"bet 100":"KK","check":"65s"}}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","frequency":{"action":"bet","frequency":0.3}}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","painted":{"action":"bet 100","hands":{"KK":0.5,"AhKh":1}}}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","strategy":{"KK":[0,1]},"partial":true}'
    theta --json call postflop_lock '{"handle":"pf1","line":"","unlock":true}'
    theta --json call postflop_locks '{"handle":"pf1"}'
    theta postflop lock turn.theta --line "" --strategy '{"all":[0,0,1]}' --save turn-locked.theta

- `strategy`: action frequencies (in `postflop_node`'s action order) per `all`, hand class (`AKs`, `AK`, `QQ`) or hand
  (`AhKh`), the more specific winning; or `combos`: all 1326 x actions numbers.
- `ranges`: a range per action; `frequency`: one action's overall frequency, filled by EV as GTO Wizard does (the
  hands with the highest EV of that action over their best alternative take it first; a hand that never took an
  action is compared by its best play after each, as `postflop_exploit` values them). What is left of a hand goes to its other
  actions as it shared them in the solve; a hand that hardly took any (under 0.1 % together) gives it to the best of them by EV.
  `frequencies`: several actions' shares at once, in `postflop_node`'s order; `null` leaves one to the others, which share what is left of each
  hand as in the solve. The rule, for one action or several: the range gives up as little EV as it can for every number to be met, the fold
  being one action like the others; suit twins take the same. (EV is a hand's own, as the app shows it; how many hands it meets does not count.)
  A fold of 50 % alone and the same fold among several numbers can take different hands: alone, each hand that goes on does what it likes best;
  with raises set to 0 % a hand that only raises well has nothing left to go on with, and folds in the place of one that calls well.
  `preview: true` only answers the `strategy` a nodelock would set, per hand, and its `warnings`; it changes nothing (the app's Nodelock panel
  shows it).
  **Folds** to a bet the solve makes under 1 % of the time go by the call alone: the hands whose call is worth least over the fold go
  first, against a range filled up to 1 % (every hand bets more often, by as much as is missing), for the few hands the solve happened to
  leave there say little (results/lock_folds_2027-01-01). Only the bet faced counts, not the play before it. Hands whose bet somebody
  nodelocked bet as they were set to; the others fill up, each by as much as if all did, and so does play that is only held as solved (`earlier`). The exploit ladder's
  overfold and overcall go by it too. A **bet or raise** the solve makes under 3 % of the time has no such rule: `warnings` says how
  rarely it is made, and that which hands make it and the EV against it depend on the solve; nodelock its range by hand. Which hands call
  and which raise a bet made under 1 % of the time goes by the EVs of the solve, and `warnings` says that they depend on it. Three players
  or more have no frequency nodelock: `locks` of `postflop_solve_multiway` takes the strategies as written.
- `painted`: the hands of one action and how often each takes it (the app's *Paint an action*); what is left of each is given out in the
  same way. On the river a hand that nothing in the other range beats never folds, unless the fold is what was painted; `fit` says what came out then.
- `partial: true` locks only the hands named (Pio's `combo_lock_node`); otherwise the whole node is locked and hands
  not named keep their solved strategy. Every algorithm holds either while it solves, also after a `.theta` file (until
  2026-12-26 `pio_cfr` and `original_pio` let the hands of a partial nodelock learn, `original_pio` a whole decision's
  too, and the v4 algorithms forgot a partial one in a `.theta` file).
- `freeze_line: true` also locks every decision on the way to this one (both players) at its current strategy, so
  both ranges arrive as solved (`frozen` in the result lists them); `fit` chooses how a `frequency` lock reaches its
  number (on the river a hand that nothing in the other range beats never folds, with any fit; `fit` then says what was
  asked, what was reached, the nearest there is and why): `"ev"` (default: least EV loss), `"scale"` (every hand's frequency of the action scaled by one factor,
  the other actions in proportion; a hand that never took the action still does not when the frequency goes down)
  or `"exploit"` (least exploitable: the solve finds the way to the number that gives the other player the least: a
  price per action, added as an incentive (value + price x matchup, Pio's `set_incentives_node` semantics, never in the
  reported EVs), tuned between chunks of 10 iterations until the range takes the action as asked; then the node is
  locked at its average strategy and solved on; theta's kernel only, in every storage and `cfr_variant` that takes a
  nodelock). The answer's `fit` has `asked`, `reached` and `met` (within half a point); where the iterations ran out
  before it came there `run.converged` is false and `warnings` says so (an average over many iterations moves slowly:
  more `max_iterations`, or another `fit`). Where the other player stopped making the bet faced while the fit looked for its prices, more iterations do not
  help, and it says that instead: nodelock that bet to a frequency first. A bonus the
  decision has (`postflop_incentives`) is part of the game: the fit adds its prices to it and leaves it there.
- **Asked, nodelocked, now:** a nodelock of shares of the range (`frequency` with any `fit`, or `frequencies`) gives every hand its play, and that stays. The
  solve then goes on, the player checks and bets other hands on the way here, and another range arrives: the same play is another share of it. The decision's
  answer (`node` of `postflop_lock`, and every later `postflop_node`) has the three numbers of each action set in `set_shares` (`asked`, `nodelocked` of
  the range there at that time, `now`), and where `now` is more than half a point from both, one sentence in `set_shares_note`, which the text and the page show. Kept while the spot
  is open, not in a file. `freeze_line: true` keeps the range as it was.
- **On a player who plays as a model** the nodelock wins, whichever came first. Taken off (`unlock`, `unlock_all`, `undo`), the model plays there again as before it, and
  `model_note` says so. A model put on after the nodelock left that decision out: then it is free, and `model_note` says to put the model on again.
- `accuracy`, `accuracy_of`, `max_iterations`: left out, the solve goes to what the spot was last solved to (below, "Solved again").
- `max_iterations: 0` locks (or unlocks) without solving: the strategies stay as solved until `postflop_resolve`
  solves further (a lock change restarts the averages at the next iteration, not before).
- `postflop_locks` lists the locked paths, says what a nodelock that names no accuracy solves to (`target`, as `postflop_load`'s) and under `details` who acts at each, the board and each action's
  frequency there (the lock chips of the GUI), with a `line` also `unbeaten` (the hands that
  never fold there), `kind` (`all` / `partial`) and `hands_locked`, with `combos: true`
  each nodelock's 1326 hands (1 = nodelocked, Pio's `show_locked_combos`); `held` (decisions only kept as solved for
  earlier play), `in_tree` (every nodelocked decision in the tree, whoever set it: postflop_lock, a player model, UPI
  commands), `incentives`, `edits` (how many can be undone), and `trust` when "trust the read" is on.

**Pio's nodelock commands in the operations** (2026-12-22, `crates/theta-api/tests/nodelock_parity.rs`):

    theta --json call postflop_lock '{"handle":"pf1","line":"r:0:c:c:As","all_runouts":true}'          # lock_line
    theta --json call postflop_lock '{"handle":"pf1","line":"r:0:c:c:As","earlier":"streets"}'        # + lock_up_to turn
    theta --json call postflop_lock '{"handle":"pf1","line":"check","strategy":{"all":[0,1]},"earlier":"player"}'
    theta --json call postflop_lock '{"handle":"pf1","undo":true}'                                      # undo the last edit
    theta --json call postflop_lock '{"handle":"pf1","undo":true,"line":"check"}'                       # undo_edit <node>
    theta --json call postflop_lock '{"handle":"pf1","undo_all":true}'                                  # undo_all_edits
    theta --json call postflop_lock '{"handle":"pf1","unlock_all":true}'                                # unlock_all
    theta --json call postflop_incentives '{"handle":"pf1","line":"check","incentives":{"bet 75":0.5}}'
    theta --json call postflop_incentives '{"handle":"pf1","clear":true}'                               # clear_incentives

- `earlier` (which earlier play stays as solved: nodelocked at its current strategy unless nodelocked already):
  `none` (default) re-solves the whole hand, earlier decisions included (Pio's default; GTO Wizard's "Don't lock
  previous nodes"); `line` every decision on the way to this one, both players (= `freeze_line`; GTO Wizard's "Lock
  all previous nodes"); `player` this player's decisions on the way (GTO Wizard's "Lock this player's previous
  nodes"); `streets` every decision of the tree on the earlier streets (Pio's `lock_up_to` the street before this
  one). Those decisions are listed in `held`.
- `all_runouts`: the same nodelock (or `unlock`) at this action line under every turn and river card, not only the
  cards of the line (Pio's `lock_line` / `unlock_line`; every runout must have the line). Not with `fit: "exploit"`.
  With `frequency`, a card on which the player to act has no hand left is left out (`runouts_without_hands`).
- `unlock_all` removes every nodelock postflop_lock set (and, after `upi` commands on the spot, theirs); a player
  model stays (postflop_play_as_model off removes it). `undo` takes back the last nodelock edit (a postflop_lock or
  postflop_incentives call: every decision it changed, earlier play held included), `undo` with `line` that
  decision's last edit only (Pio's `undo_edit`), `undo_all` every edit since the solve (Pio's `undo_all_edits`; the
  last 200 edits are kept, theta's kernel only). Each solves again as postflop_lock does (`max_iterations: 0`: the
  nodelocks change now; the averages keep the old nodelocked rows until the spot is solved further).
- `postflop_incentives` (theta's kernel; Pio's `set_incentives_node`, `set_incentives_line` with `all_runouts`,
  `show_incentives` without `line`, `clear_incentives` with `clear`): a bonus per action in the spot's units (as
  postflop_node's EVs) per unit of the hand's matchup, added to the action's value while solving only (never in the
  EVs reported); an array in action order or an object by action name. It sets them without solving.
- Pio's `kill_branch` takes a decision's action out of the solve in every Pio walk of theta's UPI (played at 0); the
  root and a runout card are refused (not an action). theta's own kernel does not read the flag and the operations
  have no counterpart. A `.theta` keeps every nodelock (and `held`).

**Exploit tools** (theta's kernel only; ideas from GTOpen, reimplemented; operations in
`crates/theta-study/src/spots/exploit.rs` (theta-api lists them) with their maths in `exploit/maths.rs`, WHY in `crates/theta-study/src/why/`, engine in `crates/theta-postflop/src/rnr.rs`, `rnr_walk.rs`, `open_decision.rs`):

    theta --json call postflop_exploit '{"handle":"pf1","line":"check"}'           # best response at a decision
    theta --json call postflop_trust '{"handle":"pf1","trust":0.7}'                # trust the read at 70%
    theta --json call postflop_trust '{"handle":"pf1","sweep":true}'               # 1, .9, .8, .7, .5, .25, 0
    theta --json call postflop_trust '{"handle":"pf1","trust":null}'               # off
    theta --json call postflop_why '{"handle":"pf1","line":"","target":"bet 75"}'  # why hands bet
    theta --json call postflop_resolve '{"handle":"pf1","accuracy":0.3}'           # solve further as it stands
    theta --json call postflop_accuracy_at '{"handle":"pf1","line":"check, check, 7c"}'  # how exact is this very spot
    theta --json call postflop_solve_on '{"handle":"pf1","line":"check, check, 7c"}'     # solve on from here alone
    theta --json call postflop_other_sizes '{"handle":"pf1","line":"check, check, 7c","sizes":[33,125]}'  # other sizes here

- `postflop_exploit`: at a decision, each hand's best response from there on to the opponent's current strategy (his
  locks included), without solving again: `hands[]` (`best` action index, `values` per action, `worth` the same but the solve's EV
  where the range takes the action under 5 % of the time: what the quizzes and My Hands compare; `ev` solved,
  `best_ev`, `gain`), `grid` per hand class (the best-response mix, pure per combo, `gain`, `best_ev`, `worth` per action, and
  `best_actions`: the tokens of the action worth most and of those within 0.1 % of the pot of it), `actions`
  (`solved_frequency`, `best_frequency`) and `totals` (`ev`, `best_ev`, `gain` per hand). Weights are the solved reach.
- `postflop_trust` (Restricted Nash Response, Johanson, Zinkevich & Bowling 2007): the villain's node locks are the
  read; the hero (`hero`, default the player without locks) solves against a villain who plays the read with
  probability `trust` and keeps learning freely otherwise (his own regrets and strategy sums beside the tree's). 1 is
  the locked solve (the maximal exploit), 0 the equilibrium. `sweep` solves the levels in turn, each warm-started from
  the last (the averages restart at each level). Per level `points[]`: `ev_vs_read`, `ev_vs_adapting` (the free
  villain as learned), `ev_vs_mix`, `worst_case` (the hero's EV when the villain best-responds with no locks; chip EV
  without rake only), `villain_best_response`, `exploitability_pct` (of the trust game: the hero's gain against the
  mixture plus trust x the read's and (1 - trust) x the free villain's, halved) and `gaps`. The spot keeps the last
  level: `postflop_node` shows the hero's trusting strategy; later solves of the spot (locks, `postflop_resolve`) stay
  at that level until `trust: null`. Not on the GPU (the trust-the-read game runs on the CPU); f32 storage only. A river example
  (`crates/theta-api/tests/exploit.rs`): IP locked to never bet after a check; OOP's EV against the read 10.28 at
  100%, 10.00 at 50%, 9.59 at 0%; worst case 3.59, 8.40, 8.67 (pot 20): half trust keeps most of the exploit and
  almost all the safety.
- `postflop_accuracy_at`: how exact the solution is at one decision of a 2-way spot (the number of a solve is of the whole hand). `here`: `gain` (what each player
  could still win from this decision on by his best response, in the EVs' unit), `exploitability_pct` (the mean, % of the pot **here**), `worst_gain` and `weaker_side` as a solve has
  them, `comes` (the share of each player's hands that come here), `reached` (both multiplied, the cards given) and `mark`: null, `"not_solved_yet"` (the betting comes
  here less than 0.1 % of the time and more than 1 % of the pot can still be won: leftovers, not a strategy; where no two hands come at all the numbers are null) or `"rare_line"` (solved, for ranges that hardly ever come); `mark_text` says what it means. It holds
  against the ranges that come here; `whole` is the hand's own number, `can_solve_on` whether postflop_solve_on takes this decision (a turn or a river, and not of strategies alone), and `ranges_text` says, where the decision is solved and the hand is not (above 1 % of the pot), that the hands that get here are the loose hand's, so the EVs here are not to be trusted yet. Payouts, rake, nodelocks, player models and folded players' cards count as solved. Not with a trusted read or a bonus on an action (postflop_incentives), which the gains do not count.
- `postflop_solve_on`: a turn or river solved on from one decision alone, to what the spot was solved to (`accuracy`, here % of the pot **there**, and `max_iterations`; 0.05 stays 0.05, also from a file; `accuracy_from` and `to_text` say so; a river in well under a second, a turn in a few seconds), put into
  the hand; every other decision stays as it was, bit for bit. Each player's play is solved against one who may also come with other hands than he does now, where he has
  acted before (`guarded`), so that the whole hand gets no less exact. That is measured, by its average and by its weaker side: `whole_before`, `whole_after`, and `ending` says `put_in`, `exact_already`, `left_as_it_was` (the
  whole hand would have been less exact, or this decision no more exact) or `cancelled`, `said` the same in a sentence. `ranges_text` as above: solving on mends the play here, not the hands that come and the EVs they make. `before` / `after` are `here` of above, `compare` the actions' frequencies and EVs. `reached: false` with `guarded: true` and `ran_out: false`: what is left open
  at the decision is what closing would give to other hands. `postflop_save` keeps it (`file_info.changes` names it), and a later `postflop_resolve` goes on from it. From a flop
  decision it is refused (nearly the whole hand: `postflop_resolve`), as is a hand with a trusted read or strategies alone. Runs on the CPU.
  Why it is done so: [docs/design/solve_on_from_here_2027-01-01.md](design/solve_on_from_here_2027-01-01.md).
- `postflop_other_sizes`: other bet (or, facing a bet, raise) sizes at one decision of a spot (`handle`, or a saved `file`), without solving the hand again; the spot is not changed. The part from the decision on is solved
  twice to the same accuracy (default 0.1 % of the pot there, a number of its own however exact the spot is): `in_tree` with the sizes of the tree, `with_sizes` with up to 8 new ones beside them. Each has both players' `ev`, and per
  action `frequency`, `ev` and `new`. `worth` / `worth_pct`: the acting player's EV with the new sizes less his EV without (% of the pot there; under payouts of `pot_swing`, what that pot is worth to him, as `postflop_node` has it), and `verdict`: `better`,
  `worse`, `too_close_to_tell` (after the first decision: less than `ranges_off_pct` of that: 3 to 8 % where the tree has the all-in there and 7 to 26 % where not, the more the farther the new size is from the nearest one of the tree, as measured), `about_the_same` (at the first decision: no more apart than the two solves are exact to) or `not_solved_enough` (a menu's `largest_gain_pct` or the hand's own accuracy is above 1 % of the pot, or the
  decision is marked `not_solved_yet`: no verdict; `to_do` says what would make one possible). `read_as` names the sizes that the rules made another bet of (below the smallest, above the largest, all-in). `solved` says in sentences how well each menu is solved, whether its iterations ran out (`ran_out`), and how exact the hand is (`here` and
  `whole`, as postflop_accuracy_at). **Before the decision both players still play as if the new sizes did not exist** (`notes`), so a size can look better or worse than in a hand solved with it.
  Against whole hands solved with the size, which the other player has too, a player's EV was off by up to that `ranges_off_pct` and how often the size is used by 23 points and more; with ranges of a few hands by
  far more ([measured](design/solve_on_from_here_2027-01-01.md)). To be sure, solve the hand with the size. At the first decision of the spot there is no such difference. Refused where nobody
  gets to the decision. A river takes well under a second, a turn seconds, a flop about as long as the whole hand.
- `postflop_why` (the app calls it Insights; `also` explains more actions in the same call, for little more than the time of one; on a flop
  it takes seconds, and ends at once when told to stop): for a bet or raise (`target`, default the one the range uses most) against the check or call
  (`base`), or any action against a quieter one (fold, then check or call, then bets and raises by size: a call
  against the fold, a raise against the fold, a big bet against a small one; GTOpen 1.52.0's idea), each hand's EV gain
  split by the opponent's holding and reply. A call has no reply: it gets one stand-in reply (`closes: true`), its
  gain over the fold falls in `value` (ahead: over half of the all-in equity), `draw` (behind,
  still gains), `pays` (behind, loses) and `bloat` (ahead, still loses), plus `split` against the same hand, and each hand's `bet` is a kind of call (bluff-catcher, value call, drawing call, float,
  underdog call, splits the pot). The parts of a bet: `value` (called by worse), `bluff` (folds
  out better; on the river also what a raise-back earns over folding to a better hand's raise), `denial` (folds out
  worse, which before the river had equity), `draw` (called or raised by better and still ahead of the check: a bigger pot
  for a hand that improves or bluffs later, a cheaper showdown; on the river, a bet that is raised by a better hand, folds, and still lost less
  than it would have called after the check; GTOpen 1.56.2), and the costs `pays` (called by better), `bloat`,
  `raised`, `lost` (folds out hands that would have paid). The same hand (an opponent holding that splits the pot on
  most runouts with neither side 5 points ahead, AK against AK; GTOpen 1.56.1) is neither better nor worse: it is the
  kind `the same hand` in `who` / `from`, a fold of it is `denial`, a call of it that gains is the ninth part `split`,
  one that costs `bloat`. Exact: the opponent's range is
  cut into pieces (a combo, or its suit-isomorphic orbit on a reduced tree) and the values walked once per piece; the
  parts add up to `gain` = what the target is worth to the hand over the base, each by the hand's best play afterwards (`postflop_exploit`'s values;
  `check.max_parts_minus_gain`). With the hands, `classes` has the same by class: `combos`, `frequency`, `base_frequency`,
  `gain`, `parts`, `kinds` and `bets` (what its hands are, the most common first). There and in `lines` a gain is averaged as often as each hand
  is dealt there, a frequency by the range. For a hand that takes both, that is the difference of their EVs, to the solve's accuracy. Per hand
  (`parts`, `who`: the opponent's kinds of hand each part comes from, `bet`: value bet / bluff / semi-bluff / equity
  denial (river: folds out worse, or the same hand) / draw, where better hands stay in and the hand has a draw / gains against better
  hands, the same without one / block bet, the same on the river / splits the pot, by its largest gain), per kind of hand (`lines`: made hand, else best draw; `parts` per combo, `bet_parts` per
  betting combo, `from`). After an action a hand plays on as solved where that is worth as much as the best it can do there (to 0.2 % of the pot), else by the best reply to
  the other's solved range, the same way against each of his hands: the play of a hand after an action it never takes was never trained (with
  `bunching` exact or separable it is used all the same, and `notes` says so); where the range takes an
  action under 5 % of the time its line was hardly solved, so by default (`aside`) the split is made on a private
  copy that plays that action half the time (the same locks, the line held as solved, solved to the spot's accuracy;
  `aside: true` in the result, the spot's own frequencies shown; one extra solve); `aside: false` only warns. A river takes well under a
  second; a flop seconds, on a big tree a minute.
  Where a play on the way to the decision was itself made under 5 % of the time, `notes` says so: nothing behind it is solved, and no copy mends that.

**Exploit ladders** (`postflop_ladder`, `postflop_ladders`; Theta's kernel only; service
`crates/theta-study/src/spots/ladder.rs`, the lock of a step `crates/theta-study/src/spots/leak.rs`): "what if this player
over-folds by 5, 10, 20 points?", the node-locking method of the coaching notes (`../poker-coach/tools/NODELOCK.md`) in
one call:

    theta --json call postflop_ladder '{"handle":"pf1","line":"check, bet 50","leak":"overfold","steps":[5,10,20]}'
    theta --json call postflop_ladders '{"handle":"pf1"}'                                   # the spot's ladders
    theta --json call postflop_ladders '{"handle":"pf1","index":0,"format":"csv","file":"ladder.csv"}'
    theta postflop ladder river.theta --line "check, bet 50" --leak overfold --steps 5,10,20 --save river-ladder.theta

- `line` is the decision of the player with the leak. `leak`: `overfold` (calls become folds, the lowest call EV over
  the fold first: GTO Wizard's overfold ladder), `overcall` (folds become calls, the highest call EV first),
  `underbluff` (bets and raises with the least equity become checks, or folds facing a bet), `passive` (bets and raises
  become checks or calls, the smallest EV gain first; `steps: [100]` is "never raises here").
- `steps`: points of the player's range (by reach at the decision) the leak moves; a step the range cannot fill is
  capped (`applied`, `available`).
- The method: the **whole decision** is locked (hands the leak does not move keep their solved mix, so the rest of the
  range cannot make up for the leak); the leak is a **composition** (which hands leak, in the order above), not only a
  frequency; the player's **earlier decisions** on the line are locked at their solved strategy (`earlier_at_theory`,
  default true: GTO Wizard's "lock this player's previous nodes"), so he cannot dodge the leak before it.
- The spot itself is not changed: the steps are solved one after another on one private copy (exact: a `.theta` file
  in f32 and back), each warm-started from the step before (`accuracy`, `max_iterations` per step; default the street's, 2000 on a flop, 1200 on a turn or a river). When the machine
  has less free memory than the tree, the spot is set aside in that file while the copy runs and read back after, so
  a ladder never holds more than one extra tree. Run it as a job: the progress has `ladder: {step, steps, points}`;
  a cancel keeps the steps solved so far (`cancelled: true`).
- Per step (`rows[]`, theory in `theory`): `node` (the locked decision as played: every action's `short` name, f / x /
  c / bNN / rNN / allin, and frequency), `game_value` and `change` (both players' EV at the root against theory, in
  the spot's units: chips, bb for a spot set in bb), `node_ev` / `node_ev_change` (at the decision), `replies` (the
  other player's decision before this one on the street and his decisions right after each action: `actions` with
  frequencies and `grid` per hand class), `lines` (the street's decisions whose action frequencies moved most against
  theory, both players, locked decisions and lines reached under 1 % left out: `line`, `action`, `before`, `after`,
  `change`), `file` (the step's tree, `save_to` or Theta's cache folder `ladders/<handle>-<time>/step-<points>.theta`,
  `precision` strategy16 by default; `postflop_load` opens it, its locks listed) and `run`.
- The ladder is kept with the spot: `postflop_ladders` lists them (`index`), returns one (`index`) as JSON or CSV
  (`format`; `file` writes it), or forgets one (`remove`). `postflop_save` to a `.theta` file keeps them (the save's
  settings, `ladders`), `postflop_load` reads them back (without `save_to` and `file`: a file never holds a path).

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
  share) by category, draw and coarse group. The categoriser is theta-preflop's `categories` (checked by brute force:
  every next card dealt).
- `postflop_study`: at a node, for both players: the equity graph (`curve`: every combo sorted by equity, with `x` the
  share of the range up to its middle, its equity, EV, class, category and draws), equity buckets (`buckets`
  thresholds, default strong ≥ 75 %, good 50–75, weak 25–50, trash < 25) and the categories (`made`, `draws`,
  `groups`) with each one's combos, share, equity and EV, plus how often the player to act takes each action in it
  (`strategy`, in `postflop_node`'s action order); `advantage` (equity, share of nutted hands ≥ `nut_equity` (0.9),
  share in the strongest bucket) and `summary`, the node in a few sentences (range and nut advantage, the mix,
  polarised or linear betting, which categories bet most: only when the player bets or raises 0.5 %+ of the time;
  facing a bet, which categories continue most and least). Equity is against the other range at the node by showdown.
  `players.*.values` is the node's own range EV / EQ / EQR exactly as `postflop_node` gives them (reach x matchups;
  no EQR at a card), a card (chance) node included: the app's study summary reads them from here (before 2026-12-17
  it showed the last decision's values at a turn or river card).
- `postflop_quiz`: the trainer. Without `action` it deals a hand from the range of the player to act (by weight;
  `seed` repeats a deal) with its category and equity; with `action` (index, label or token) it returns the solver's
  `strategy` and `action_ev` for the hand and `grade`: the frequency of the choice, `ev_loss` against the best EV
  action (and in % of the pot), and a verdict, by the EV first: best (the top EV, or within 1 % of the pot of it and
  played 50 %+), good (within it, 25 %+), close (within it, under 5 %), ok (within it, 5–25 %), costly (it costs more, though the solver plays it 5 %+), mistake;
  `not_judged` without the EV of the choice, or of another action that the solver plays 5 %+ (where the mix was typed in: of any action; `without_ev`: that action); `best` and the losses are null then. `words`: the verdict as a player reads it. At a nodelocked decision, or one of a player who
  plays as a model, the mix is what was typed in: the EV loss alone judges (best, close, mistake), and `note` says so.
- `quiz_grade`: the same verdict from numbers, for any decision, before the flop too: `strategy` and `evs` of a hand, the `action`, and `pot_swing`, what
  the pot is worth to the player to act in the EVs' unit (`table.pot_swing` of a decision of `nash` or `load` with detail `table`; under payouts his equity
  with the pot won, less the average with it won by another). Chips, dollars or % of the prizes: one verdict.
- `postflop_report`: an aggregate flop report. `spot` is `postflop_solve`'s arguments without `board` (defaults here:
  `accuracy` 1.5, `settle` true, bets flop 33/75 %, turn and river 75 %, no raises). Every flop stops at the accuracy
  only once its first decisions (OOP's first action and IP's after a check) have settled (the settled-root check, §9):
  it keeps solving while they still move, so `max_iterations` (default 6000) and `time_limit` (default 3600 s a flop)
  are only a safety cap; a flop stopped there has `settled: false` and `settle_warning`, and `unsettled_flops` lists
  them (the text answer names them). Every row has `settled`, `root_movement_pp`, `iterations` and `seconds`.
  Flops on which the players (and the folded players of `bunching`) cannot all hold a hand of their range (KK against KK
  on Kh7d2c) are left out before anything is solved: `skipped_flops` lists them, `{flop, weight, why}`, here, in
  `estimate_only` (whose time goes by the first flop left) and in `postflop_patterns`, the text answer names them, and
  the averages are over the other flops. It is an error only when no flop is left (2026-12-24).
  `lead_raise` (default "55"): where the spot's IP flop raises have no sized raise (only all-in, or none, as in the
  standard sizes), IP gets this raise against OOP's lead (% of the pot after calling; later raises all-in), as GTO
  Wizard's library trees have (33 % and 55 %): a lead that can only be answered all-in is a block bet the tree cannot
  punish (results/settled_root_2026-12-18: BB led 65 % of Ks7d2c in such a tree, 16 % with a 50 % raise). `""` keeps
  the spot's tree. `"settle": false` in the spot gives the old report (the accuracy alone, `max_iterations` 300); `flops`: `"flops44"`
  (44 flops weighted to stand for all 22100: by high card, pairing, suits, connectedness), `"quick"` (13 of them) or a
  list (`["Kh7d2c", ...]` or `[["Kh7d2c", 3], ...]`); `limit` the first N. Each flop is solved in turn (one tree in
  memory) and gives OOP's first action and IP's reply to a check (the c-bet when IP raised preflop), both equities;
  `overall` and `groups` average them by weight, by high card, pairing, suits and connected / disconnected.
  `device` (`auto`, `cpu`, `gpu`, `both`): `both` runs a GPU worker beside the CPU worker, each solving whole flops
  (the CPU worker from the front of the list, the GPU worker from the back, and only while the CPU worker alone would
  take longer on what is left than the GPU on one flop); the CPU worker gets the cores less the GPU worker's
  (`THETA_BATCH_GPU_THREADS`, default 2: its host thread and its exploitability checks), and each worker's memory limit
  leaves room for the other's tree (`run_device.memory`: the GPU worker's is 1.5x the full tree, or 2x and
  320 MB where a CubeCL GPU has no memory of its own; on a Mac `estimate.gpu` of a flop's solve, below, where that is more). Only where it can: a GPU (Metal, or CubeCL off macOS), two flops or more, four
  threads or more, f32 trees, both trees inside 90 % of the memory limit, no `villain_model` trusted below 1; else the
  CPU worker alone with the reason. A flop the GPU refuses, or fails on midway, goes back to the CPU worker, which
  takes the rest too. auto (or `THETA_BATCH_DEVICE`): both only where `theta tune` measured it
  faster (`batch.device`), else the CPU worker alone with each flop's device auto. `run_device` says what ran
  (`requested`, `source`, `used`, `why`, `workers` with threads and memory, `flops_by_device`); every row has `device` and `storage`.
  The rows are in flop order whatever finished first; a flop's answer is that of a postflop_solve on its device (the
  CPU's the same bits at any thread count). The app's report and Sims screens (report_queue) use auto.
  `estimate_only` times the first flop and multiplies; as a job the progress has `status` ("flop 3/13 Kc9d5h"),
  `fraction`, `remaining_s` and `partial` (the rows so far); a cancelled job returns the flops done. Reports are cached
  in the server's memory by spot and flops (`cached: true`; `refresh` solves again).
  More flop sets: `"flops1755"` (every strategically different flop, each weighted by how many of the 22100 it
  stands for) and `"subsetN"` (`"subset47"`, `"subset95"`, `"subset184"`, any N ≥ 3: N flops drawn from the 1755 in
  proportion to weight, in texture order, each standing for 22100 / N flops; theta's own subsets, deterministic, not
  Pio's or GTO Wizard's published lists; `crates/theta-api/src/flopsets.rs`). Every row also has `by_class` (OOP's
  first action) and `by_class_after_check` (IP's reply) per coarse hand class (two pair or better, overpair / top
  pair, middle and weak pairs, draws, overcards / high card, air): each class's share of the range and its actions;
  the result's `by_class` averages them over the flops. `why: true` also runs `postflop_why` at OOP's first decision
  and IP's after a check on every flop (where the player both checks and bets 5 %+) and adds the lines up by kind of
  hand over the flops (`why.oop`, `why.ip_after_check`: share, how often it bets, `bet_parts` per betting combo in
  shares of the pot). `in_short` says the report's main points in plain words per decision (`oop`,
  `ip_after_check`), from the report's own numbers (no solve, no language model): how often the player acts and with
  which size ("bets b75 42% of the time"; sizes bNN, raises rNN), the kinds of flop where the biggest size and the
  check are used most and least, the hand classes they come from, where the EV share of the pot is best and worst,
  and the flops furthest from the average play; a kind of flop is named only with at least 3 flops of it (`lines`,
  and the numbers behind them). `standard_sizes: true` replaces the spot's bets with the shared report bet menu (flop
  b33 and b75, turn and river b75, no raises, cap 2), so reports of different spots compare.
  `sizes` names the tree's bet menu: `"spot"` (the default: the spot's bets), `"standard"` (as `standard_sizes`) or
  `"gtow"`: GTO Wizard's library flop menu for a single-raised pot, read from its MTTGeneral 40.125bb BTN vs BB trees
  (`fixtures/gtow/`): OOP bets 33 % or all-in; IP after a check bets 20 / 33 / 55 / 83 / 125 % or all-in; raises
  (either player) 33 % or 55 % of the pot after calling or all-in, re-raises all-in; below the flop one size (bet 75 %
  or all-in, raises all-in, no leads into the flop's aggressor: GTO Wizard's own turn and river menus would need about
  14 GB even in compact storage), cap 3, all-in at 65 % of the stack on the flop and turn (`allin_commit`). The
  result then has `size_menu` (`sizes`, `bets`). The app's flop report uses `"gtow"` by default
  (results/report_sizes_2026-12-19: theta against GTO Wizard on six library flops with both trees).
- `report_queue`: flop reports one at a time. `{"action": "add", "args": {postflop_report's arguments}}` queues one
  (it starts by itself when the ones before it are done; returns `id`, `ahead` and the estimate); `list` (running with
  its progress, waiting, finished: the last 20); `remove` a waiting one (`id`); `stop` stops the running one only, and
  the next then starts (the stopped report keeps its flops); `result` (`id`) returns a finished report, or the running
  one's progress with the flops so far (`summary: true` leaves the flop rows out); `estimate` (`args`): "Takes about N
  min" (`kind: "about"`: the pace, seconds per flop, of the newest report of the same spot times the flops asked for)
  or "Takes roughly" (`"roughly"`: the newest report of any spot); nothing (`kind: null`) before the first report.
  Reports answered from the cache do not count. The waiting reports and the paces are kept in `report_queue.json` in
  the solve cache's directory (`THETA_REPORT_QUEUE`: another file or `off`), so a restart picks the queue up again. An entry of the file that cannot be read is left out: `add` and `list` say so (`warnings`), and the file as it was is kept beside it (`report_queue.unreadable-1.json`).

    theta --json call report_queue '{"action":"add","args":{"spot":{"pot":6,"stack":97,"oop_range":"...","ip_range":"..."},"flops":"quick","standard_sizes":true}}'
    theta --json call report_queue '{"action":"list"}'

- Reports are not saved to files for now, by no operation, command or page ([reference/reports-parked.md](reference/reports-parked.md)):
  `postflop_report_save` and `postflop_report_load` refuse. Export the numbers as CSV.
- `file_kind`: what a file is before opening it (`path` -> `exists`, `bytes`, `format` (the extension) and `kind`:
  preflop, postflop, setup, or null; of a postflop file `players`, how many are in the pot). Reads only the file's beginning; the app routes a file to
  its page with it.

- `postflop_turn_cards`: a turn decision read by what the turn card did to the flop. `handle`, `line` (the flop
  actions up to the turn card: `"check, check"` or a Pio path `"r:0:c:c"`) and `after` (turn actions after the card,
  `""` for the first turn decision, `"bet 75"` for the reply). Every turn card is in one or more groups: `overcard`
  (above every flop card), `pairs_top`, `pairs_lower`, `flush` (the 3rd or a later card of a suit on the board),
  `straight` (it makes a straight possible that was not: a five-rank window, ace low too, holds three different board
  ranks with the turn card and held fewer before) or `blank`; a card can be in two (an overcard that is also a flush
  card). Per group: the number of cards, the actor's action frequencies weighted by the combos the actor holds after
  each card, EV and equity; `cards` has every card's own numbers. The GUI's **Turn cards…** button (Postflop, at the
  turn card or a turn decision) shows it; click a group for its cards and a card to go there.
- `postflop_river_cards`: the same for the river, `line` up to the river card (`"check, check, 4h, bet 75, call"`); the groups go by all four
  cards before it. Of both: a card's `ev_weight` is how often it comes with these two ranges, no card held twice. With aces in both ranges the
  aces left in the deck come less often than each range's combos say. An average over the cards goes by it.
- `postflop_best_size`: a best size sweep. `spot` and `flops` as `postflop_report` (default `"quick"`); `sizes` (%
  of the pot, default 25, 33, 50, 75, 125) of OOP's first flop bet or, with `player: "ip"`, IP's bet after a check;
  each size is one cached flop report with that single size. Per flop the best size (highest EV of the betting
  player), every size's EV and exploitability, and `tie`: the sizes whose EV is within the two solves' combined
  exploitability of the best (the solves cannot separate them; `separable` false); `best_mix` (share of flops each
  size wins), `one_size` (EV lost a hand by always using one size), `unseparable`. `refine` solves each flop again
  halfway to the best size's neighbours. A sweep costs (sizes + 2 with refine) solves per flop. `size_menu` (`"spot"`,
  `"standard"`, `"gtow"`, as the report's `sizes`) puts a named menu around the candidate; the player's flop bet is
  then the candidate alone, its raises, turn and river as the menu has them. Warm starts between sizes (each solve
  starting from the next smaller size's solved tree, GTOpen 1.51's idea) were measured and not kept: 1.4-1.8x the
  iterations of cold solves (results/report_sizes_2026-12-19).

    theta --json call postflop_best_size '{"spot":{"pot":6,"stack":97,"oop_range":"...","ip_range":"..."},"flops":"quick","sizes":[33,50,75]}'

- `postflop_auto_sizing` (2026-12-22): automatic bet and raise sizes, GTO Wizard's dynamic sizing done Theta's way.
  `spot` is `postflop_solve`'s arguments (chip EV). Per **slot** (street x player x kind: `bet`, `donk` (OOP leading
  into the previous street's aggressor), `raise` (the street's first raise)) the spot is solved with a rich menu,
  each size ranked by use and by the EV its player loses when it is removed, and the best `max_bets` (default 2) /
  `max_raises` (default 1) kept, beside the all-in (`allin`: `"always"`, the default, keeps it in every menu
  uncounted, as GTO Wizard's trees do; `"choose"` makes it a size like the others). `single` streets keep one size per
  slot, GTO Wizard's dynamic river (default `"river"`; `[]` for none). The loss is measured: the slot's decisions are nodelocked to
  the strategy without the size (its share moved to the nearest kept size) and the opponent best-responds; sizes are
  dropped one at a time, cheapest first. Then the tree is solved again with the kept sizes and their menu neighbours
  and the sizes chosen again, until two rounds agree (`rounds`, default 2). Bets are chosen first (raises meanwhile
  r55 or all-in), then raises with the chosen bets; re-raises are all-in only. `preset` sets the rich menus per
  street: `theta` (default: bets `"20,25,33,50,70,75,80,100,125,150,200,a"`, raises `"33,55,83,120,a"`, the river
  single-size), the GTO Wizard library menus `gtow_mtt8_100` / `gtow_mtt8_40` / `gtow_mtt8_20` (MTT 8-max chip EV) and
  `gtow_hu_60` (heads-up 60bb), each for `pot_type` `srp` / `3bp` (and `4bp` at 100bb), or `gtow_simple` (one size
  per slot on every street). `bets` / `raises` replace the preset's menus on every focus street. `streets` (default the board's
  street; `["flop", "turn"]` chooses the turn with the flop's chosen sizes: every street rich at once builds a far
  bigger tree), `accuracy` (every solve's target, default 0.5 % of the pot), `bb` (chips per big blind, for the bb
  figures), `min_use` (sizes under this share are dropped unmeasured, default 0.002), `choose_raises`, `handle` (the
  simplified solve stays open under it). Streets after the chosen ones keep the spot's `bets`. Every solve uses f32
  storage and `chip_unit` 0.01 unless the spot gives one. Result: `chosen` (per slot the sizes and how often each is
  used in the simplified solve, `use`), `ev_lost` (EV in the first rich tree minus EV in the simplified tree, per
  player, in bb and % of the pot: positive = that player is worse off; small negatives are a player gaining from the
  other's lost sizes), `rich` / `simplified` (EV, exploitability % of the pot, iterations, seconds, nodes; the
  exploitabilities are the EV figures' error bars), `stages` (per street and stage the rich solve, the EV lost against
  it, and per round each slot's menu, use, the sizes dropped with the nodelocked EV loss of each), `seconds`, and a
  short text table. Two readings compare the menus (2026-12-23):
  - `decisions`, in every solve (`rich`, `simplified`, each stage's `rich`, each round's `solve`): the root (`r:0`) and
    IP's decision after a check (`r:0:c`), each with `player` (who acts), `oop` and `ip` (`ev_bb`, `ev_pct_pot`, `eq`,
    `eqr`; EQ and EQR as 0 to 1) and `actions` (`action`, `size` by its menu name or `check`, `amount_bb`,
    `frequency`). They are `postflop_node`'s values at that node of that solve. A player with no hands left at a
    decision has nulls there. Further decisions: `postflop_node` on `handle`.
  - `split`, beside `use` in `chosen` and in each round's slots: how all of the slot's decisions split, most aggressive
    first (`allin`, sizes big to small, `call` or `check`, `fold`), adding up to 1. A slot nobody gets to has none (the
    raises where every bet is all-in).
  - With a live game's caps (`spot.caps`) a bet cut down or raised to a limit has the name of the menu size it came from;
    when no size reaches the largest bet, `allin` is that bet (**Max bet** on the screen).

  As a job its progress is each solve's own plus `auto_sizing` (`street`, `stage` `bets` / `raises` / `chosen`, `round`
  of `rounds`, `part` `solve` / `measure`, `step` of at most `steps`, `fraction` of the whole run). A cancel ends it
  with the error "stopped before there was a result": solves cut short have no sizes to compare.

    theta --json call postflop_auto_sizing '{"spot":{"board":"Ks7d2c","pot":5.5,"stack":97.5,"oop_range":"...","ip_range":"...",
      "bets":{"turn":{"bet":"75,a","raise":"a"},"river":{"bet":"75,a","raise":"a"}}},"max_bets":2,"max_raises":1}'

- **Auto sizes screen** (web app, Sims > Postflop > Auto sizes; 2026-12-23): the front end of `postflop_auto_sizing`.
  The spot is the Postflop page's saved form (chip EV; an ICM form is refused); the screen runs the operation as a job.
  A one-line settings bar holds the preset (Theta, the GTOW libraries per pot type, Custom), the streets (default the
  board's street) and Run / Stop, with the progress of the whole run (stage and round, exploitability, time). Blank
  accuracy, iterations and threads on the form leave the operation's defaults. The left column has the size menu chips
  (Theta shows its own list, another preset the menu of its last run and none before one; a click turns it into a
  Custom menu sent as `bets` / `raises`, all-in always added), the max-sizes grid (`max_bets`, `max_raises`: one value each for every street, the operation has no per-street
  value and no re-raise count, re-raises are all-in only; the Single switch per street is `single`) and the dropped sizes
  (from the last round's `dropped`, by EV lost). The right column shows the spot before a run, then a stat strip
  (exploitability of the full menu and the chosen sizes, tree nodes, time, Open solve for `handle`) and three tables:
  **Chosen sizes** (per decision the actions most aggressive first, each with its share as "X% of the time" and as a range
  bar, from `split`; EV lost and % of pot from the slot's `nodelocked_loss_bb` / `_pct_pot` of the last round; decisions
  nobody gets to are left out), **First decisions** (`decisions`: how the range splits with the full menu and with the
  chosen sizes, for OOP's first decision and IP's after a check) and **EV, EQ, EQR** (both players at those decisions,
  full menu and chosen, and the EV lost at the root). On a phone the results come first and each table row is a small
  card. Not on the screen: the ante (the operation takes the pot as given) and saving a preset. The model is
  `web/app/js/autosizingmodel.js`, tested by `crates/theta-server/tests/auto_sizing_model.mjs`.

- **Size conventions** (checked chip by chip in theta-postflop's `tests/sizing_rules.rs`, 2026-12-22): `bNN` puts in
  NN % of the pot before the bet: the spot's `pot` (dead money: blinds, antes, earlier streets) plus every chip put in
  since the root. `rNN` (a `raise` size) is the call plus NN % of the pot after calling: raise to = the bet faced +
  NN/100 x (pot + call), PioSOLVER's and GTO Wizard's convention (GTO Wizard's library: pot 7.3 with a 1.2 bet in it,
  raise to 4 = r33). A raise as a multiple of the bet is that % for one bet size only: Nx against a bet of b (share of
  the pot) is r = (N - 1) b / (1 + 2b), so 2.5x / 3x / 4x a b33 bet are r30 / r40 / r60 and 3x a b75 bet is r60.
  `postflop_node` and the app show bets as `bNN` and raises as `rNN` with the raise-to on the street (`street_to`; the
  JSON's `to` counts from the root), all-in as All-in, the most aggressive action first. Totals are rounded to
  `chip_unit` (whole chips by default, hundredths where whole chips would move a first-street bet by more than 3 %).
  The all-in is the exact `stack` (before 2026-12-22 a fractional stack built a tree whose all-in was its whole
  chips, 97.5 -> 97; Pio's algorithms still do, with a warning). `allin_threshold` (Pio) and `allin_commit` (GTO
  Wizard) as above; both look at the size that is played, after `min_bet` and the caps. No-limit's smallest bet and raise apply where `big_blind` is given or `caps.min_bet` is (Pio's trees allow less,
  e.g. r33 against a 2x-pot bet raises by less than the bet).

**Study patterns** (`postflop_patterns`): how one spot family plays across flops, made for AI agents that look for
patterns to teach players (how c-bet frequency and size move with the flop texture, then with the turn and the river
card). It returns compact JSON (class rows, pattern rows, `next`) and a short text table; over MCP it is the tool
`postflop_patterns`. Three levels, each from the cache when asked again:

- `level: "flop"` (the default): a flop report (`postflop_report` with the same `spot`, `flops`, `sizes` /
  `standard_sizes`, `lead_raise`, `device`, `threads`: its defaults, its settled-root check, its caches) read again
  by texture class. Every flop is in its high card class (`A-high`, `K-high`, `Q-high`, `J-high`, `T-high`, `low` =
  9-high or lower), pairing (`unpaired`, `paired`, `trips`), suits (`rainbow`, `two-tone`, `monotone`), on unpaired
  flops `connected` (three ranks inside five, a straight is possible; A-5-4 counts) or `disconnected`, and the
  two-way classes high x suits (`A-high rainbow`), high x connectedness and suits x connectedness on unpaired flops
  (`low connected`, `two-tone disconnected`), pairing x suits on paired ones (`paired two-tone`). Each row of
  `classes` (and `overall`) has `flops`, `share` (of the flops' weight: how often such a flop comes), `oop` (OOP's
  first action: each action's share, `check`, `bNN` sizes in % of the pot, `rNN`, `allin`, and `bet`, all bets
  together), `ip` (IP's action after OOP checks: the c-bet when IP raised preflop), and both players' `ev` (chips),
  `eq` and `eqr` at the root. Flops count by their weight (how many of the 22100 each stands for). `flop_rows` has
  every flop's own numbers (default up to 200 flops).
- `level: "turn"` with `flop_class` (one of the flop level's classes): the class's flops (the heaviest `max_flops`,
  default 12) are solved with the report's settings through `postflop_solve` (the solve cache keeps their trees, so
  the river level and a second call reopen them), and after `line` (the flop actions to the turn card; default OOP
  checks, IP bets the size it uses most on the class after a check, OOP calls: `"check, bet 33, call"`; `"check,
  check"` when IP never bets) every turn card is read: OOP's first turn decision and IP's after OOP checks. The
  cards are grouped as `postflop_turn_cards` groups them: `overcard`, `pairs_top`, `pairs_lower`, `flush` (the 3rd
  or 4th card of a suit), `straight` (a straight becomes possible), `blank`; a card can be in two. Each flop counts by
  its weight, and inside a flop each card by the combos the player to act holds after it (over that flop's mean), so a
  turn class's numbers are those of the ranges that get there. `solved` lists each flop solved, its cards read and
  any skipped (a line that does not reach the card).
- `level: "river"` with `flop_class` and `turn_class`: every river card after the turn cards of that class (at most
  `max_turn_cards` of them per flop, spread over the class) and `turn_line` (the turn actions to the river card;
  default OOP checks, IP bets the size it uses most on those turn cards after a check, OOP calls, read from the turn
  level), grouped the same way by what the river card does to the turn board.

`patterns` (every level): the classes where each action is used most and least (two each), among classes with at
least `min_flops` flops (default 2, or all the flops there are), the largest differences from the average first, each
with a sentence: "IP (after OOP checks) bets b33 62% of the time on A-high rainbow flops (41% on all flops; 3
flops)". EQR of a class is the ratio of the sums, Σ(EV + chips put in) / Σ(EQ x pot), as one node's EQR (§9 "EV, EQ
and EQR"). EV is theta's (chips won from the pot less every chip put in since the flop), so below the flop it is
below the pot share by what the line put in. A small tree and a low `accuracy` keep a sweep quick: `postflop_report`'s
`estimate_only` gives the flop level's time first. `refresh: true` solves again; run it as a job for progress.

    theta --json call postflop_patterns '{"spot":{"pot":5.5,"stack":97.5,"oop_range":"...","ip_range":"...","accuracy":3},"flops":"quick","standard_sizes":true}'
    theta --json call postflop_patterns '{"spot":{...},"flops":"quick","standard_sizes":true,"level":"turn","flop_class":"A-high"}'
    theta --json call postflop_patterns '{"spot":{...},"flops":"quick","standard_sizes":true,"level":"river","flop_class":"A-high","turn_class":"blank"}'

The text answer, on a small test spot (pot 10, stack 20, small ranges, b33 and b75, a few iterations; the golden
case `postflop_patterns`), three flops: Kh7d2c twice the weight of Kc9c5d and 9h8h4c. Flop level:

    Flop patterns: 3 flops (OOP: first action; IP: after OOP checks; % of the time)
    class                    flops share | OOP    x  b33  b75 | IP     x  b33  b75 | EQR  OOP   IP
    all                          3  100% |       28   33   39 |       81    9   10 |      126   44
    K-high                       2   75% |       32   32   36 |       84    7    8 |      124   38
    two-tone                     2   50% |       22   36   42 |       78   10   12 |      129   46
    Patterns:
      OOP bets (any size) 78% of the time on two-tone flops (72% on all flops; 2 flops)
      OOP bets b75 42% of the time on two-tone flops (39% on all flops; 2 flops)
      IP (after OOP checks) bets (any size) 16% of the time on K-high flops (19% on all flops; 2 flops)

Turn level on the K-high flops after `"check, check"`:

    Turn patterns on K-high flops (2 of 2 in the class) after check, check
    class                    flops share | OOP    x  b75 | IP     x  b75 | EQR  OOP   IP
    all                          2  100% |       52   48 |       77   23 |      107   74
    overcard                     2    7% |       57   43 |       81   19 |      109   67
    pairs_top                    2    4% |       57   43 |       76   24 |      108   67
    pairs_lower                  2   13% |       59   41 |       80   20 |      107   70
    blank                        2   57% |       53   47 |       78   22 |      107   74
    Patterns:
      OOP bets b75 41% of the time on lower-pairing turn cards (48% on all turn cards; 2 flops)
      IP (after OOP checks) bets b75 19% of the time on overcard turn cards (23% on all turn cards; 2 flops)

`share` is the class's part of the flops (by weight), or of the turn cards (by the combos that reach them). A class
holding exactly the flops of another (say "low" and "disconnected" on one flop set) is marked `same_as` in the JSON
and left out of the table and the patterns. Requests for a real spot (SRP BTN vs BB, 40bb, GTO Wizard ranges) are in
`results/study_patterns_2026-12-22/`.

**Save and load:** `save` on `postflop_solve`, or `postflop_save`, writes a `.theta` file (also without an extension):
- Theta's own save. The settings (board, ranges, sizes, rake, caps, payoffs) are inside
  the file, and every regret and strategy sum and strategy lock of the (isomorphic) tree, compressed: `postflop_load`
  gives back exactly the solved spot (same strategies, same game values) and can solve on. `"precision":
  "strategy16"` keeps only the average strategies in 16 bits (several times smaller; for looking).
- PioSOLVER's `.cfr` files are neither opened nor saved for now, by no operation, command or page ([reference/cfr-parked.md](reference/cfr-parked.md)).

What is wrong with the file (no such folder, a wrong precision) is said before the solve. If it cannot be written afterwards (a full disk), a solve that was saved in the
same call (`postflop_solve`, `postflop_solve_multiway`, `postflop_load_multiway` with more iterations, `nash` and `load` of the Monte Carlo engine) is still answered, with
`save_error` and a warning: do not read the file then, an older one may lie there. A 2-way spot stays open to be saved again, the solve cache keeps neither answer nor file, and
the `theta` program ends with status 1. A call that solves nothing and only writes (`postflop_save`, a copy of a 3-way spot, a viewer file) fails, and so does a live
Monte Carlo session whose working file cannot be written when it starts: its hand is what that file holds. A file that is replaced stays whole until the new one is
(saves, a cached answer's file, `duplicate_hand`), so for a moment the disk needs room for both.

`postflop_load` reads either (`resolve: true` solves it again from the saved settings for the exact tree);
`postflop_node` takes `file` instead of `handle`, and reads it again when it was written again.

**A file is made to be shared:** nothing of your computer goes into it but a note of the machine for finding faults, no folder paths, and no names of
players: who is no seat ("BTN", "BB") goes by the place, P0, P1, ... What you type as a report's title, a ladder's name or a payout structure's name stays: whoever opens the file reads it.
`file_info` in the answer says what a file holds (`contents`: `full`, or `strategy` to study only), where it was solved and what changed on the way.

**A tree larger than your memory** opens in a smaller storage where one holds its numbers (`storage_note`), else the refusal says what it takes. Where its
strategies fit, `"contents": "strategy"` opens them alone, to study; the file is not changed. A preflop hand: `load` with `lazy` and `nodes`.

    theta call postflop_save '{"handle":"pf1","save":"turn.theta"}'     # "ante":0 too, where the solve did not say it
    theta call postflop_load '{"file":"turn.theta"}' 

**Any Pio command** (`upi`): theta-upi's interpreter, in a new session or an open spot's (`handle`); `keep: true` keeps
a new session open for later calls and `postflop_node`.
On a spot solved with bunching the commands that weigh hands, solve on or put another tree in its place (`calc_ev`, `go`, `load_tree`, `build_tree`, ...)
refuse: Pio's walks know no weights. Use `postflop_node` and `postflop_solve`, or a session of its own.

    theta --json call upi '{"handle":"pf1","commands":"show_children r:0\ncalc_ev OOP r:0:c"}'
    theta upi < tools/upi-harness/scripts/river_polar.upi        # as theta-upi does
    theta-upi < tools/upi-harness/scripts/river_polar.upi

`calc_results` on a spot nodelocked with `postflop_lock` counts what the players can still win around the nodelocks (until 2026-12-25 it let a nodelocked hand leave its row and could read many times too high); so do `calc_mes` and the accuracy at which `go` stops. Pio's text always counts chips: under a tournament model or a trusted read the solve stops on another number, the one in Theta's own answers. In that text a lock set by Pio's own commands (`lock_node`, `combo_lock_node`) counts as Pio counts it: the hands of a partial one as if they could leave it. Theta's own answers count for no locked hand (since 2026-12-26), so there a solve around such a lock reaches its accuracy. On a spot in storage 16bit, compact or compact_avg `combo_lock_node` is refused (rounded rows cannot hold some hands beside others; `lock_node` holds the whole decision). A spot solved with theta's algorithm has nodelocks of `postflop_lock` (a player model's, a trusted read) or locks of these commands, never both: beside a lock of Pio's every edit of nodelocks is refused until it is gone (`unlock_node`, `unlock_all`, or `postflop_lock` with `unlock: true` on that decision), and beside a nodelock the commands that lock, write strategies (`set_strategy`, `set_equal_strats`, `set_mes`) or solve (`go`, `solve_partial`: Pio's walks do not know Theta's nodelocks) are refused, and so is `load_script`, whose file may hold any of them.

A UPI script sets the board, pot, stacks, ranges and bet sizes, builds the tree, solves and queries it (`set_board`,
`set_pot`, `set_eff_stack`, `set_range`, `set_bet_sizes`, `build_tree`, `go`, `wait_for_solver`, `show_strategy`,
`calc_ev`, `lock_node`, ...; `help` lists all). `go` refuses a spot in which no two hands can be dealt (`ERROR: go no pair of
live hands can be dealt on this board: ...`), where every value would read 0. Pio's preflop tables ship in `re/bin/`. On a server confined to a
directory, the file commands (`dump_tree`, `load_tree`, ...) are confined too and `load_script` / `stdoutredi` are
refused.

**GUI:** a postflop page at `/postflop/` of `theta-website` (spot form, solve with progress, strategy grid, node
navigation; being reworked by the GUI stream).

Accuracy: solves stop at a target exploitability: % of the pot under chip EV (zero-sum), % of the two players'
equity under a tournament model (general-sum; each player's `gain` too). Known limits: Pio's own `set_icm` / `set_icm_point` UPI commands are not ported (use `equity`).
`resolve: true` solves the spot again from the start as the file
has it, nodelocks, bonuses, a player model (since 2026-12-29 with its name), ladders and a trusted read too (until 2026-12-26 the plain game, without a word); with `plain: true` the game alone. A file solved on another tree than its settings give in this version is refused with the first line that differs; `resolve: true` then solves
the settings alone and names in `file_info.notes` the nodelocks, bonuses and trusted read it did not take over. A `.theta` save records everything.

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
`iterate`; or `Game::iterate_with` with a `kernel::Kernel`; CPU kernel only, except `dcfr-g3` /
`dcfr-g4` and `dcfr+` for the last iterate (`low_memory`, `storage: "compact"`), which the GPU runs too;
theta-check: `THETA_CHECK_VARIANT=dcfr|dcfr-g3|dcfr-g4|dcfr+`, `THETA_CHECK_PRUNE=1`;
`postflop_solve` parameters `"cfr_variant"` (default `"auto"`: `dcfr-g4`, t^4, on turns and on flops with an SPR of 1 or more; `dcfr`, t^2, on flops with an SPR under 1 and on rivers; `dcfr+` without strategy sums) and `"prune"` (default false), algorithm `"theta"` only;
a `"device": "gpu"` solve with any other falls back to the CPU with `run.device_note`). The solver is DCFR (alpha 1.5, beta 0, gamma 2), the fastest to every target
measured across river, turn and flop spots when deep targets count; 2-way solves that start on the turn average with t^4 (since 2026-12-24: about 9 % less time
over 551 turns), and so do 2-way solves that start on a **flop with an SPR of 1 or more** (9 % less time over 156 flops, CPU solves; `results/averaging_flop_check_2026-12-24`). `run.cfr_variant` then says `dcfr-g4`.
Flops with an SPR under 1, rivers, 3-way solves and Play's own re-solves keep t^2 (Play solves flops with another method).
- **The SPR** is the call's `stack` over its `pot` at the root: the effective stack, so with uneven stacks the shorter one (`table.stacks` only price the payouts). A stack of exactly the pot is an SPR of 1. Bet rounding (`chip_unit`) does not enter; a stack
  less than a millionth of the pot short of it, as a sum of decimals can be, counts as the pot.
- **Every solve that starts on a flop says which it ran** in `run.cfr_variant` (`dcfr` or `dcfr-g4`; not in the storages without averages): `postflop_solve`, nodelocks and the other re-solves of its handle, each row of `postflop_report` and of `postflop_patterns`' drill-down, the solves of `postflop_auto_sizing`, the steps of `postflop_ladder`, the levels of a trust sweep, `postflop_load`, each postflop decision of My Hands.
- **A saved solve keeps the weight it was started with**, a flop saved with t^2 before this default goes on with t^2 (its `spot` then names `cfr_variant` `dcfr`), also with `resolve: true`. A head start between edited spots carries no averages, so the new spot runs its own weight.
- The GPU kernels take the weight as a number, so the rule is the same there.

At the same number of iterations t^4 is usually the more accurate as well (126 of 128 turns after 200 iterations). Under either weight the average can get worse again for a while late in a solve, below about 0.5 % of the pot: with t^4 on more turns
(13 of 96, against 6) and by more (the largest from 0.10 to 0.96 % of the pot). A solve that reaches its `accuracy` stops at a strategy it has just measured; one that ends at `max_iterations`, at `time_limit` or by a cancel can stop inside such a rise. The reported
exploitability is always that of the strategy returned.
`dcfr-g3` / `dcfr-g4` (also
`postflop_solve_multiway`'s `algorithm`) weight the average strategy by t^3 / t^4 instead of t^2
(`results/averaging_weight_fast_2026-12-24`); a solve continued or loaded under another weight starts its averages again, or
is refused (multiway). `dcfr+` is no better on real spots. Nine more methods, none of them better either, are not offered and are taken by name:
[research methods](reference/research-methods.md), with what was measured. Regret-based pruning (`prune`: skip
actions no hand plays at the traverser's decisions, revisit everything every 10th iteration) saves 8-16 % of the
work per iteration on a turn but slows convergence below 0.1 %; off by default. Exploitability is always measured
by an exact, unpruned best response, so a reported target is met. Tables: `results/kernel_2026-12-14.md`.

**Low memory** (experiment E3, `results/experiments_2026-12-14.md`):
`"low_memory": true` keeps no strategy sums: half the solver state, never allocated (the tree is built without
them), and the answer is the last iterate (the regret match of the regrets), with `cfr_variant` `dcfr+` unless
another variant that keeps regrets at or above zero is given (`dcfr`, `dcfr-g3`, `dcfr-g4` are refused). Measured to
0.3 % pot: 1.15x DCFR's time on a one-size flop, 1.5x on turns, 1.7x on the K72 flop with two sizes, at 0.53-0.55x
the peak memory of a flop: for trees that do not fit otherwise. On tiny polarised toys the last iterate may not
converge (exploitability is measured on the answer, so a solve says so). A `.theta`
save of a low-memory solve is a normal save (the last iterate as the strategy sums). It runs on the GPU too (`device`,
below; `dcfr+` without `prune`). theta-postflop: `KernelOptions::last_iterate`, `tree::build_without_sums`,
`Game::park_last_iterate`.
A solve in `low_memory` or `compact` that stops above its accuracy says so (`run.last_iterate_note`, `last_iterate_note` with the results, a line of the text, and a note beside the accuracy in the app; 3-way among the `warnings`): these keep no average
strategy, and `f32`, or `16bit` where f32 does not fit, gets nearer.

**Compact storage** (`"storage": "compact"`, speed pass 2026-12-17, `results/speed_pass_2026-12-17/README.md`): for
trees that do not fit even in low memory. It is `low_memory` (DCFR+, no strategy sums, the last iterate is the answer)
with the river's regrets in 8 bits: a 4-bit floating point (4 exponent bits, 4 mantissa bits) with one scale per
decision, rounded stochastically and without bias, so a decision's regrets keep 4 significant bits down to 2^-15 of
its largest. The flop and turn keep f32 regrets. A flop tree holds 99 % or more of its entries on the river, so the
solver state is about an eighth of f32 storage's (a GTO Wizard-exact flop tree, 14.5 million nodes: 77.6 GB with
f32, 39.7 GB with 16-bit storage, 9.2 GB compact, of which 9.0 GB are the regret rows and 0.12 GB the node metadata;
before 2026-12-18 the estimate said 80.1, 42.6 and 13.9 GB, before 2026-12-19 11.3 GB compact:
`results/arena_storage_2026-12-18`, `results/compact_river_2026-12-19`). Two memory levers (2026-12-19) cut it
further when, and only when, the compact tree does not fit the memory limit without them (they cost time per
iteration; a tree that fits runs the faster path without them): *trim*, a river row leaves out the hands that hold
the turn or the river card (they never reach it: about 8 % of the river's entries; the numbers move within the 8-bit
rounding), and *share*, each river deal keeps one shared subtree shape with each card's rows instead of every card's
own nodes (the walks visit each card's subtree as an ordinary one built for the visit; same answers bit for bit;
reading or locking a river node builds that deal's subtrees for good, a UPI command or the GPU all of them). The
solve takes the first of none, share, trim, both whose estimate fits; `run.estimate.compact_levers` (`off`, `share`,
`trim`, `on`) and `compact_levers_reason` say which and why, and `memory_bytes` is that layout's estimate.
`THETA_COMPACT_LEVERS` (`off`, `trim`, `share`, `on`; `auto`, the default) forces a set, for measurements. A `.theta`
save loads into a tree with other levers (the numbers are full rows). Accuracy: exploitability is measured on the stored answer, so a
reported accuracy is met exactly; reaching it takes about as many iterations as `low_memory` (the same on GTO
Wizard's Ks7d2c turn, about 15 % more on a one-size flop), and each iteration costs more (the river rows are decoded
and encoded). `run.estimate` then has `"storage": "compact"` and `memory_bytes_compact`. It runs on the GPU too
(`device`, below: the river rows decoded and encoded in place, the same encoder as the CPU's bit for bit), and
on a Mac's subtree kernel it takes about twice the compact tree (`estimate.gpu`, below); `cfr_variant` must keep
regrets at or above zero, as with `low_memory` (the GPU: `dcfr+` only). A `.theta` save
holds the decoded regrets as f32 (they load back to the same 8-bit codes). theta-postflop: `tree::build_compact`,
`fp8`, `Game::is_compact`.

**Dead-card rivers (on by default since 2026-12-23).** In the suit-isomorphic build (`isomorphic`, the default), two
river cards of one rank, in suits that cannot make a flush on that board, that no hand of either range holds, lead to
river subtrees the solver computes identically. Theta builds one and reads the other through it. The answers do not
change (same iterations, exploitability and EVs; on the GPU the same within f32), the tree gets smaller where both
ranges leave whole ranks out (a narrow 4-bet pot about 38 % fewer entries, a tight 3-bet pot about 31 %, a wide
single-raised pot none), and `run.estimate` (`memory_bytes`, `nodes`, the time) counts the merged tree. The bunching
effect, a nodelock on a river and a player model build those rivers one by one first (the estimate then counts the
tree without the merge for bunching), and the compact storage does not merge. `THETA_DEAD_RIVERS=0` turns the merge
off for the process (to compare, or to read a node count as before), `THETA_DEAD_RIVERS=1` turns it on for every device; a
`.theta` save records whether its tree was merged and opens into a game built the same way, whatever the setting or the
device is when it is opened.

**`storage: "compact_avg"`** (`auto` picks it only for a report against a player model that does not fit in f32; `results/storage_compare_2026-12-20`): the
compact storage without the levers plus strategy sums, u16 beside each 8-bit river row (2 bytes per river entry and a
scale) and f32 before the river, so `dcfr+` runs with its average strategy instead of the last iterate (no spike
guard needed). CPU only; not with `low_memory`; `run.estimate.storage` is `"compact_avg"`. theta-postflop: `Game::enable_compact_sums`, `tree::Packed::has_sums8`.

**Storage auto** (`"storage": "auto"`, the default since 2026-12-18; theta-study `spots::storage`): the first of
`f32`, `16bit` and `compact` whose estimate fits the memory limit (`memory_mb`, else `THETA_MEMORY_MB`, else the
available memory). A tree that fits in f32 is solved in f32 exactly as before (same bits: `tests/storage_auto.rs`); a
tree that did not fit, and was refused, is now solved in 16 bits (postflop-solver's i16 regrets and u16 strategy sums
with a scale per decision: half of f32, DCFR's average kept; theta-postflop `tree::build_16bit`), or failing that in
the compact storage (DCFR+ last iterate, with the spike guard). `run.estimate.storage` says which and
`run.estimate.storage_reason` why ("auto: f32 needs 23100 MB over the 9000 MB memory limit; 16bit 11600 MB fits"),
and a text answer adds a line when it is not f32. When nothing fits the solve is refused as before, naming f32's
size, with the others' in the reason. With `low_memory` auto chooses f32 regrets only, else compact (16-bit keeps
sums: `"storage": "16bit"` with `low_memory` is refused). **Estimates per OS** (2026-12-19, results/mem_xplat_2026-12-19): the memory
estimate is the peak memory of the solve, calibrated on macOS (macOS arm64 and x86_64 and Windows come in 1-14 MB under
it); on Linux it adds 21 MB plus 5 MB per solving thread on a tree that deals cards (the larger process and glibc's
malloc), so the fit check is honest there too. `THETA_MEMORY_OVERHEAD=none` leaves that out (the tests and goldens set
it, so recorded estimates are the same on every OS). `16bit` and `compact` solve on the CPU or the GPU (`device`; 16-bit on the GPU since 2026-12-21: the subtree kernels,
native Metal and CubeCL, with the CPU's rounding; with `marginal` bunching too, not `separable` or `exact`, nor on device both); a 16-bit solve takes no nodelocks (the refusal names what does:
`f32`, `low_memory`, or `compact_avg` for a player model). `"storage": "f32"` keeps the old behaviour (refuse what does not fit).

**16-bit rounding** (2026-12-20, results/sr16_default_2026-12-20/README.md). The 16-bit storage rounds its strategy
sums **stochastically** by default (up or down at random, without bias; the regrets to the nearest step): with sums
rounded to nearest, a hand whose sums are small against its decision's largest stops learning and a 16-bit solve
stalls at 0.3-0.65 % of the pot (results/storage_compare_2026-12-20). The random bits are a hash of each row's
numbers and the entry's index (no RNG, no seed), so a solve gives the same answer every run and on any thread
count. `THETA_STOCHASTIC_ROUNDING` sets it for the process: `strategy` (the default), `0` / `off` / `nearest`
(everything to nearest, the behaviour before 2026-12-20), `1` / `on` / `all` (regrets too; no faster, measured). In
code: theta-postflop `tree::set_stochastic_rounding(bool)` (true: all; false: off) and
`tree::set_stochastic_rounding_strategy_only(bool)` (true: the default; false: off). f32, low_memory and compact
storage are not affected (compact's 8-bit rows always round stochastically).
Two switches, **off by default** until the owner decides (2026-12-22, results/sr16_exact_2026-12-22/README.md):
`THETA_EXACT_DITHER=1` (`tree::set_exact_dither`) rounds with every bit of the random number (the default adds it in
f32, so near a row's largest entry only 8-9 of its bits count and a code steps up about 1/512 of a code too often;
docs/BUGS.md row 7), on the CPU, Metal and CubeCL alike; `THETA_MULTIWAY_STOCHASTIC=1`
(`multiway::tree::set_stochastic_rounding`) makes 3-way 16-bit solves round as 2-way ones do (the mode above), not
to nearest (row 8).

**Spike guard** (`"spike_guard"`, `"spike_grace"`; 2026-12-18, `results/spike_guard_2026-12-18/README.md`). Without
strategy sums (`low_memory`, `storage: "compact"`, a last-iterate-only variant) the answer is the last iterate, which
can spike for a few checks (a turn toy read 10.6 % of the pot at iteration 120 and was back under 0.3 % within 30-50
iterations). The reported exploitability is always measured on the final state, but a solve stopped by
`max_iterations` or `time_limit` in the middle of a spike would keep a worse strategy than it had a few checks
earlier. The guard, on by default for those modes (off for DCFR's average; `"spike_guard": true` turns it on for any
mode, `false` off), classifies every check: at the target, converging, plateau (oscillating), or **spike**: at least
twice the recent best, at least 0.02 % of the pot and half the target above it, and a robust outlier of the recent
trend (log exploitability against log iteration: Theil–Sen line, median absolute deviation, modified z-score over
3.5). When a limit arrives while the latest check is a spike, the solve goes on for `spike_grace` x the limit
(default 0.25: a quarter more iterations, and a quarter more time under `time_limit`) with checks twice as close, and
stops at the first check back in the recent best's band or at the target (`run.spike_guard`: limit, at_iteration,
spike_pct, best_pct, best_iteration, grace_iterations, grace_seconds, ending `recovered` / `target` /
`grace_exhausted` / `cancelled`; with a clock `run.stopped_by: "recovered"`). If the grace runs out still spiking it
stops anyway and flags the answer: `accuracy_warning` (top level and `run`) `{kind: "spike", exploitability_pct,
best_exploitability_pct, best_iteration, limit, grace_iterations, grace_seconds}`, `accuracy.unstable: true`, a
warning line in the text answer and the app's **Unstable** badge. `spike_grace: 0` only detects and flags. A solve
that goes on from a file judges by the checks the file has too, so it ends where one long solve would. Every solve
returns its checks (`run.checks`: `[{iteration, exploitability_pct, largest_gain_pct}]`: the average and the larger gain, this run's iterations) and their times
(`run.check_times`: `[iterations, ms since the start, ms spent iterating]` per check, `run.iterate_ms` the total
without the checks' exploitability walks: time to an accuracy and ms per iteration from one run); the job progress has
the last 100 of them (`checks_total` counts all), with `convergence` (the latest check's state, guard on) and `spike_guard` while extending. A solve that
meets no spike at a limit (and every solve that reaches its target) runs exactly as without the guard, bit for bit.
`postflop_solve_multiway` has the same arguments (on by default with `low_memory`; under a tournament model only the
relative tests apply), with `spike_guard` and `accuracy_warning` in its result. theta-postflop: `convergence`
(`Monitor`, `Guard`), `run::Limits::guard`.

**Check timing** (2026-12-22, `results/check_timing_2026-12-22/README.md`). A check (the exploitability walk, on a GPU
solve also the copy of the rows back to the CPU) changes nothing in the solve but costs time, and only a check can end
it. `postflop_solve` still iterates in the plain spacing's chunks (a quarter of the iterations done, 10 to 50), but
leaves out the checks that cannot be the last: from the Theil–Sen line through the recent checks (log exploitability
against log iteration) it predicts when the target will be met and checks next part of the way there (55 %, at most
as many iterations again as done and 6 chunks ahead); with no clear downward trend it checks every chunk. A solve still stops
only at a check that meets the target, at a chunk boundary the plain spacing also checks, so never earlier than with
the plain spacing (the same iteration, or a chunk or two later when the trend promised more time than it took). It
checks anyway at the iteration limit, when the clock runs out, on a cancel and while the spike guard extends, and
every chunk in the last quarter of a limit when the spike guard is on. A call's own `check_every` and the
settled-root check keep a check every chunk; `check_timing: "fixed"` (or `THETA_CHECK_TIMING=fixed`) forces it
(A/B, goldens). theta-postflop:
`check_timing` (`CheckPlan`).

**Settled-root check** (`"settle"`; 2026-12-18, `results/settled_root_2026-12-18/README.md`). An accuracy target
says how far the whole strategy is from an equilibrium, not that the frequencies a report shows are final: where a
node's actions have close values, a loose target (1.5 % of the pot) is met while that node's regrets are still
separating (a 44-flop report stopped every flop at 62-120 iterations with the big blind leading 52 % where GTO
Wizard's library leads 0 %). With `"settle": true` the solve records, at every exploitability check, the tracked
decisions' range-weighted action frequencies (each action's share of the acting player's range): the root and the
in-position player's first decision after a check (`r:0:c`), the two a flop report shows. It is **settled** at a
check when it has run at least `min_iterations` (100), every tracked action's frequency stayed within `band_pp` (5)
percentage points over the last half of the solve (`span` 0.5: every check from the latest one at or before half the
iterations so far; at least `checks`, 3), and the spike guard does not call the check a spike. A window in
log-iterations: DCFR's average moves roughly as a power of the iteration count, so the move over the last half bounds
how far the frequencies still are from where they are heading (measured: a flop that settled at 5 points was within
2.5 points of its 0.02 %-of-the-pot answer). The last-iterate modes (`low_memory`, `storage: "compact"`) average
`smooth` (3) checks first: their answer oscillates from check to check. The solve stops at its target only when it
is also settled; otherwise it goes on up to `max_iterations` / `time_limit`, and one that stops there unsettled carries
`settle_warning` (top level and `run`) `{kind: "unsettled", movement_pp, band_pp, checks, iterations, limit}`, a line
in the text answer ("unsettled: the first decisions' frequencies still moved 8.9 points over the last half of the solve ...")
and the app's **Unsettled** badge. `run.settle` has the verdict (`settled`, `movement_pp`: the window's largest band,
`settled_since`, `target_iteration`: the first check at the target), the thresholds, `decisions` and every check's
frequencies (`history: [{iteration, frequencies: [[root actions], [after-check actions]]}]`); the job progress adds
`settle: {settled, movement_pp}`. An object sets the thresholds: `"settle": {"band_pp": 3, "checks": 3, "span": 0.5,
"min_iterations": 100, "smooth": 1}` (`span: 0`: exactly the last `checks` checks). It works in every storage (f32, 16-bit, low_memory, compact) and on the GPU (it
reads the strategy the GPU writes back after each chunk). Off (the default for `postflop_solve`), a solve is exactly
what it was: same checks, same answer, no new keys. On in `postflop_report` (every flop) and in Play's postflop solves
(their reviews are graded only against a settled solve, §18). theta-postflop: `settle` (`Settle`, `SettleConfig`).

**Early stop** (`"settle": "early"`; 2026-12-20, `results/sims_settled_2026-12-20/README.md`; what the app's Sims
solves send). The other way round from `true`: the solve stops at its accuracy target exactly as without the check,
**or earlier**, at the first check where (1) the street's first decisions have settled: the root, the in-position
player's first decision after a check and every decision one step after those (the answers to the first bets and
raises; at most 12), each action's share of the range within `band_pp` (**2**) percentage points over the last half
of the solve (`span` 0.5, at least 3 checks), after at least `min_iterations` (100), not in a spike; and (2)
the gain `accuracy_of` names is at most `floor_pct` (**0.5 %** of the pot, Default mode's target): the minimum accuracy an early
stop always has, so a settled solve never stops while still far from an equilibrium. A floor at or under the target
never stops a solve early: at the app's default 0.5 % (and Fast's 1.5 %) the target always comes first, and the early
stop shortens only stricter solves (measured: 20-47 % fewer iterations at 0.05-0.1 % on turns and a 3-bet flop,
within 0.4 points of the full solve; none at 0.2-0.5 %, where the first decisions still move far more than 2 points). `run.stopped_by` is `"settled"` (the early
stop), `"target"`, or a limit (`"iterations"`, `"time"`, `"cancelled"`); `run.settle` adds `early: true`,
`floor_pct` and `stopped_early`; `accuracy.stopped_by` follows `run.stopped_by`. A solve that reaches its target
unsettled stops there, unflagged (its `run.settle.settled` is false and `movement_pp` says how much it still moved);
one stopped by a limit unsettled carries `settle_warning` as with `true`. An object: `{"early": true, "floor_pct":
0.3, "band_pp": 1.5, ...}` (`floor_pct` only with `early`). The app shows how a solve stopped as a short label,
**Settled** or **Target**, with the numbers in its tooltip (docs/GUI.md). Re-solves of the open spot (locks,
Exact, re-solve) keep the spot's `settle`.

**GPU** (`device`, macOS, a theta built with the GPU: `scripts/setup.sh` does it, or `cargo build --release -p theta-cli
-p theta-server --features gpu`): `"device": "auto"` (default; `THETA_DEVICE` sets another default) solves on the device measured faster on
this machine for the tree's class (street, size, chip EV / payoffs / exact bunching, storage, nodelocks; `theta tune`, §15
"Auto-tuning"; `run.device_note` names the class). A class not measured runs on the CPU, and the note says so and what measures it;
only with `THETA_TUNE=off` does a Mac keep its built-in rule (the GPU for exact bunching without nodelocks). Which is faster where, by device and
feature: README.md, "CPU or GPU", and [DEVICES.md](DEVICES.md). `"gpu"` forces the GPU
for any tree it supports (chip EV with rake, ICM / bounty payoffs, exact bunching; about 3x its CPU memory). Since
2026-12-20 every GPU kernel (Metal breadth-first and subtree, CubeCL) solves the suit-isomorphic tree as the CPU builds it
(paired and trips flops, two-tone and monotone boards: a third to two thirds less GPU memory; results/
gtopen_port_2026-12-20); with exact bunching and on device both it builds the full tree, as before (`marginal` bunching keeps the reduced tree); separable bunching, Pio's algorithms, or a theta built without the feature fall back to the
CPU, and `run.device_note` says why. `"cpu"` never uses it. `run.device` reports where the solve ran. **Node locks run
on the GPU** (2026-12-21, Metal and CubeCL; results/gpu_parity_2026-12-21). Under `auto` a nodelocked solve is a class of its own (since 2026-12-25;
before, a fixed rule kept it on the CPU): the device is chosen again at the start of every solve, so a lock, a frequency target, a ladder step or a
player model on an open spot moves the re-solve to the device `theta tune` timed faster for nodelocked solves, and taking the nodelocks off brings the open
spot's device back. Where the nodelocked class was not measured, it goes by the same tree without nodelocks, and `run.device_note` says so. With device `gpu`, a lock after a GPU solve (`postflop_lock`,
ladders, `postflop_play_as_model`) re-solves on the GPU from the solve's regrets, as the CPU does (averages restarted,
locked hands playing their rows exactly, per combo, class or range; a lock that breaks a suit symmetry expands the
reduced tree on both). Locks still need f32 rows (16-bit refuses them; compact locks only the f32 rows before the
river, except a player model's, which hold on the river too); device `both` refuses them, and the solve runs on the CPU with the reason. Same results as the CPU to float noise (tests `crates/theta-api/tests/gpu.rs`).
3-way solves (`postflop_solve_multiway`) take nodelocks and timed unlocks (`until_iteration`) on the GPU too since 2026-12-25
(`auto`: `theta tune` times a nodelocked turn; else the same tree without nodelocks decides). A locked hand's best response is its locked row on every
device, so a locked player's `best_response_gain` no longer counts leaving the lock, and a locked solve can stop at its target.
**Tiny compatible ranges run on the CPU** (2026-12-21). The GPU kernels keep the showdown and fold sums in f32, where
the CPU uses f64. A hand whose compatible opponent mass is a tiny remainder of large blocked masses loses that
remainder to rounding. On such spots a GPU solve measured per-hand EVs up to 5 % of the pot (and strategies up to 0.16)
away from the CPU's. For comparison, two CPU solves of inputs 1e-6 apart differ by 2e-5 %. Every GPU kernel (and so
device `gpu`, `both`, the tuned auto classes and the GPU batch worker) now refuses a spot where some hand keeps under
0.1 % of the opponent's range compatible at the root. Such a spot solves on the CPU, with the reason in
`run.device_note` (an error under `gpu_only`). This is a heuristic: it reads the root's ranges only. It stays until the
GPU sums are double-float. Per-hand readouts (EV, EQ, EQR, reports, saves) were never affected by the rounding itself:
they are always the CPU's f64 evaluation of the solved strategy.

**Which GPU kernel** (2026-12-20, `results/gpu_speed_2026-12-20/README.md`): theta has two Metal kernels and runs
the faster one that takes the tree. The breadth-first kernel (one pass per tree level, prefix-sum showdowns since
2026-12-20) runs turns, flops and river trees of 64 nodes or more in every storage but 16-bit (f32, `low_memory`,
`storage: "compact"`; 1.0-2.1x the subtree kernel's speed there), exact bunching and ranges under 64 hands. The
subtree-major kernel (each threadgroup walks a slice of the tree depth-first) runs smaller river trees (1.0-1.5x the
breadth-first kernel's speed there) and, needing about 16x less GPU memory beyond the tree, whatever tree the
breadth-first kernel's working rows would not fit in half the available memory; it alone runs `storage: "16bit"`
(2026-12-21; the CPU's 16-bit rounding, results/gpu_cubecl_storage_2026-12-21). `run.gpu_kernel` says which ran
(`breadth_first` or `subtree`) and `run.gpu_kernel_note` why; a CPU run has
neither key. `auto` picks the GPU only where `theta tune` measured it faster on this machine (on an M3 Pro: exact
bunching); a machine where the GPU is faster gets it from `auto`. `run.gpu_sums` is the terminal sums the kernel used: `split` (double-float) or `f32`, with the reason in
`run.gpu_kernel_note` and on stderr. `THETA_GPU_SUMS=split` makes a kernel that would use f32 refuse the solve (the CPU
solves it; `gpu_only` errors): use it for training labels. `THETA_GPU_SUMS=f32` forces the old sums (A/B only).

**GPU kernel off the Mac: CubeCL** (decided 2026-12-20): a theta built with `--features gpu-cubecl` (Vulkan 1.2 or later; on Windows it comes with the graphics driver) or
`gpu-cubecl-cuda` (NVIDIA: CUDA first, then Vulkan) runs `device: "gpu"` on the CubeCL kernel (`run.gpu_kernel:
"cubecl"`, `run.gpu_kernel_note` the runtime and device, e.g. "CubeCL cuda: NVIDIA GeForce RTX 4090 (plan-checked)": Theta proved
before the first launch that the kernel stays inside its buffers; CubeCL itself checks that on neither CUDA nor Vulkan),
with chip EV with rake, ICM / bounty payoffs, DCFR and `low_memory`, flops and suit-isomorphic trees kept reduced
(2026-12-22) plus, since 2026-12-21 (results/gpu_cubecl_storage_2026-12-21), `storage:
"compact"`, `storage: "16bit"` and exact bunching (not both together: CPU); since 2026-12-24 `marginal` bunching in every storage. `THETA_GPU_KERNEL` = `metal` | `cubecl` picks the
kernel family where a build has several (default: `metal` on macOS with `--features gpu`, else `cubecl`); `metal-bf` or
`metal-subtree` forces one Metal kernel (breadth-first or subtree) instead of the engine's routing (a tree the subtree
kernel cannot take is refused loudly, not moved to the other one);
`THETA_CUBECL_RUNTIME` = `cuda` | `wgpu` (Linux, Windows: SPIR-V kernels on Vulkan) or `metal` (macOS, the only one there) picks CubeCL's runtime. On a Mac
`wgpu` (CubeCL's WGSL route) is refused on every path, preflop included, with the two routes a Mac has: native Metal and CubeCL's Metal
runtime (decided 2026-12-24). A value this build lacks is the reason of a
loud CPU solve (`run.device_warning`). docs/PLATFORMS.md, "GPU kernels off the Mac: CubeCL".

**The hand-written WGSL kernel was retired 2026-12-22** (the owner's decision: native Metal on the Mac, CubeCL
everywhere else, once CubeCL did everything it did, each tested against the CPU): `--features gpu-wgpu` and
`THETA_GPU_KERNEL=wgsl` are gone (`wgsl` is now an error naming `cubecl`); `scripts/setup.sh` / `setup.ps1` build
`gpu-cubecl` whenever they find a GPU. `THETA_GPU_ADAPTER=nvidia` (any part of the adapter's name) still picks one of
several GPUs for CubeCL's wgpu runtime, and `THETA_GPU_FALLBACK=1` allows a software one (docs/PLATFORMS.md).

**Never silent about the GPU** (decided 2026-12-19: users never have to know or decide about the GPU, never wait for it,
and are never left on the CPU silently when a GPU is there):
- **Hardware is found without a GPU API** (`theta_runtime::sysinfo::gpu_hardware`: Linux `nvidia-smi`,
  `/proc/driver/nvidia/version`, `/sys/class/drm` vendor ids with `lspci` names; macOS the Apple GPU; Windows the video
  controllers), so a GPU theta cannot use is named with what it lacks: "NVIDIA L4 (driver 595.112.13) found, but no
  Vulkan driver (install the NVIDIA Vulkan ICD: libnvidia-gl-595, or the driver's full package); solving on the CPU",
  "Apple M3 Pro found, but this theta was built without the GPU (cargo build --release --features gpu)", AMD / Intel
  "install Mesa's Vulkan driver (mesa-vulkan-drivers)". `theta tune --show` prints the GPU line (`gpu`: hardware,
  whether usable, the adapter, `why_unused`).
- **Loud fallbacks**: when a GPU is there and a solve runs on the CPU for any reason but auto's measurement (an explicit
  `gpu` or `both` that cannot run, an unusable GPU, a tree the GPU does not take, locks), the reason is in
  `run.device_warning`, in the answer's `warnings`, once per process on stderr, and on the app's device badge.
  `THETA_DEVICE_WARNINGS=off` silences it (the test suite sets it: the goldens do not depend on the machine).
- **A GPU that fails during a solve** (a timeout, out of memory, a lost device, or work that never ran): nothing it left
  is used. `gpu`, `both` and `auto` start again from the first iteration on the CPU and say so in `run.device_note`, the
  warnings above and `run.gpu_failure` (`device`, `error`, `lost_ms`); a `time_limit` keeps counting from the first
  start. `gpu_only` gives the error.
- **`"device": "gpu_only"`** (or `THETA_DEVICE=gpu_only`): the GPU or an error (`device refused: ...`), never a CPU
  solve; for benchmarks and scripts, so a missing driver fails fast. `"gpu"` keeps solving on the CPU with the warning.
- **auto says why**: "CPU: measured 1.8x faster than the gpu on this machine (theta tune; solve/2/turn/small/chipev/none/f32)";
  "CPU while the GPU is being measured" (first run, a stale tuning file, or a class the file lacks: the measurement
  starts in the background, below).
- **No waiting**: the first solve on a machine (or after the hardware, driver, build or theta version changed) starts
  the quick calibration in the background (a detached `theta tune` at low priority, or a thread of a server), which
  waits up to 10 minutes for a quiet machine (`THETA_TUNE_BACKGROUND_WAIT` seconds) and saves the file; the solve
  itself runs at once on the built-in thread counts with postflop on the CPU. (With a valid file its choices stay in use meanwhile.) A class the valid file lacks starts the
  default profile in the background where the file is a quick one's, or, when the file is from before that class was measured, its own profile
  again; once per process, and only where it measures the class and there is a GPU. The thorough profile runs only when you ask for it.
  A solve that starts meanwhile, in any Theta program, has the machine at once: the calibration stops at its next iteration (it watches
  `tuning.json.solving`, a lock beside the file that every solve holds), waits for a quiet machine and goes on where it was; only the run that was
  cut short is made again. It stands still the same way while other programs keep half the cores busy. After 30 such pauses, or an hour of waiting in all, it saves what it has beside what the file had (`interrupted` in the file
  names it); the next one goes on from there. After three such files Theta leaves it: `theta tune` measures the rest.
  A class the file has from a busy or throttled machine is used with a note; nothing measures it again by itself, `theta tune` does. (`theta tune` by hand never waits for a calibration in the background: that
  one ends, with what it has saved. Nor for other programs: it measures and marks what it measured, and `theta tune --show` names those classes.) A running website takes
  the new file up by itself.
- **Learning from real solves**: every theta-kernel solve of 10+ iterations that ran at the tuned thread count (or
  more) and alone in its process records its cost (seconds per iteration per GB of the tree) under its class and
  device in `observed.json` beside the tuning file (the last 20 per class and device, this machine and build only). A
  `threads: 2` solve, or one beside another solve (several at once in theta-website), is several times slower than
  the calibration's machine and is not recorded (review 2026-12-20, `representative` in theta-study `spots/device.rs`). When at least 5 real solves of auto's choice cost more than another path
  (its own 5+ real solves, else its calibrated cost) by `max(5 %, twice their noise)`, auto switches and says so in
  `run.device_note` ("learned"). Costs from before 2026-12-26 were per GB of the process's memory: they are not compared with new ones (`"per": "tree"` marks
  the new ones), so a class raced before then keeps its race's choice until `theta tune` measures it again.
- **A warm race (a few iterations on each device, then continuing on the winner) was not built**: the GPU accumulates in
  f32 and the CPU in f64, so handing the state from one to the other is not exact (the answer would depend on the
  race), and racing from one start needs a copy of the whole tree's state.

**Both** (`"device": "both"`, 2026-12-19): the CPU and the GPU on one solve, the river subtrees of a turn or flop tree
divided between them each iteration (`gpu_share`: the GPU's share, 0-1; absent, the engine measures it in the solve;
`run.gpu_share` is the share used). It needs the CPU+GPU split engine (docs/ROADMAP.md; not in this theta yet) and a
tree the GPU takes without exact bunching (`marginal` is fine). Where it cannot run, the solve goes where auto would put it (CPU or GPU) and
`run.device_note` starts `device both refused:` with the reason. auto picks both only for a class `theta tune` measured
it fastest on (never by a built-in rule), so theta is never slower for it. `run.device` is `cpu`, `gpu` or `both`:
where the solve ran.

The last-iterate modes run on the GPU too (2026-12-18, `results/gpu_compact_2026-12-18/README.md`): `low_memory` and
`storage: "compact"` with `cfr_variant` `dcfr+` (their default) and no `prune`. The GPU shares the game's regret arenas
(f32 rows and the river's 8-bit rows, no copies; only each 8-bit row's scale is copied back after each chunk).

**Memory of a GPU run**: `estimate.gpu` (also with `estimate_only`) says what it needs with the tree (`memory_bytes`), on which `kernel`, and whether that
is inside the memory limit (`fits_in_memory`); the same number decides, and a refusal names it. On a Mac it is counted for the kernel that will run: the
breadth-first one keeps rows for the whole tree, the subtree one only for the pieces it walks, so a tree too big for the first runs on the second. It is
an upper bound (in 32 bits, with sums or without, the kernel works on the tree's own rows; in the other storages a copy of them is counted; a tenth is added but for `compact`); a built tree that still needs more than the limit leaves
is refused before a buffer is made, and the CPU solves, with the reason (`theta_postflop::gpu_need`, results/gpu_memory_count_2026-12-25). On NVIDIA and Vulkan
(`kernel: "cubecl"`) it is the older count, 1.5x the tree in 32 bits and the breadth-first rows in the other storages: too high for `compact`, and it does not
look at the graphics card's own memory. The CPU and the GPU on one solve (`device: "both"`) keep that count as well, which can be too low.

auto's classes have a
`-lowmem` or `-compact` suffix (`theta tune` measures them); not measured, the CPU, as for f32. Measured on an M3 Pro: exact bunching 7.4-7.6x per iteration on a river and 4.7-5.0x on a turn
(1.7-1.9x for whole solves with the CPU's exploitability checks); chip EV and ICM 0.5-0.97x (the CPU is faster).
Agreement: the 8-bit encoder is the CPU's bit for bit; a compact solve differs from the CPU's as much as the CPU's
differs from itself with other rounding (action frequencies near the root 0.3 vs 0.3 points on a river, 0.018 vs
0.017 on a turn); low_memory agrees to 0.06 points. The spike guard reads the same checks on either device.

    theta --json call postflop_solve '{"board":"Ks7d2c5h9s","pot":100,"stack":150,"oop_range":"...","ip_range":"...",
      "bunching":{"default":"8max","in_pot":["BTN","BB"],"depth_bb":20,"method":"exact"},"device":"auto"}'

## 10. Multiway postflop solving

Exact-cards postflop solving for 3-way pots (2-way and 4-way work too): the postflop
engine's 3-player mode, `theta_postflop::multiway` ([reference/multiway.md](reference/multiway.md) has the full
schema, algorithm and limits; it was the crate theta-multiway until refactor phase 2). No card
abstraction: every combo is its own hand and card removal between all players (folded ones included) is exact.
Unequal stacks with side pots, rake, live bet caps, node locks, and every payout model of section 6 (ChipEV, ICM, MTT
ICM, FGS, knockout and progressive bounties) through theta-preflop's hand-end valuation. Algorithm: Discounted CFR over
vectors of hands (as the 2-way engine), with an exact three-way showdown evaluation; external-sampling MCCFR is
available for comparison (`"algorithm": "mccfr"`).

Operation `postflop_solve_multiway` takes that JSON (plus `cash`, a preset that fills `rake` and `caps`, section 7);
`estimate_only: true` first gives the memory and time:

    theta --json call postflop_solve_multiway @spot.json
    theta --json call postflop_solve_multiway '{"board":"Kc Qd 7h 4s 2c","pot":30,"players":[{"name":"A","stack":40,"range":"KK,QQ,AK,65s"},{"name":"B","stack":100,"range":"AA,KK,AK,KQ"},{"name":"C","stack":70,"range":"QQ,TT,AQ,KJ"}],"bets":{"bet":"50,a","raise":""},"estimate_only":true}'
    cargo run --release -p theta-api --example multiway_bench_eval -- spot.json   # times the showdown evaluators

A player's `range` is text or `{"gtow": {file, line, actor}}`. `bunching` and `seats` are section 9's (three `{"gtow"}` ranges at one
closed line, or `"seats":{"in_pot":["CO","BTN","BB"]}` with `big_blind`, turn it on by themselves); multiway
always uses the marginal model (each live hand weighted by the folded players' card removal; the interactions between
the live hands' cards are left out, about 5-10 % of the effect), and the result reports `bunching`. A `method` of
`exact` or `separable` (2-player methods) is solved with `marginal` too, on the CPU and the GPU; the answer's `bunching.method` says `marginal`. A spot in which
the ranges, the board and the folded players' cards leave no hand for every player at once is refused before solving,
and the error names the player or the cards that are the reason.

**GPU for 3-way solves** (`device`, 2026-12-21; macOS, a theta built with `--features gpu`): `"device": "gpu"` solves a
3-player spot on the native Metal kernel (off macOS on an NVIDIA card, `--features gpu-cubecl-cuda`): every `equity` model
(chip EV with rake, ICM, tournament ICM, satellites, bounties, FGS; side pots and unequal stacks included), any betting menu, every
storage (16-bit games are solved in f32 on the GPU and written back in 16 bits), `low_memory`, and the `dcfr`,
`dcfr+`, `cfr+` and `vanilla` algorithms, and `bunching` under every one of these models, nodelocks included. Other
algorithms, 2 or 4 players, and spots over half the GPU's working memory solve on the CPU, with the reason in
`run.device_note`. `"gpu_only"` is an error instead of that fallback, `"auto"`, the default since 2026-12-25 (`THETA_DEVICE` sets another), takes what `theta tune` timed faster
for the class of the solve, and without a measurement the CPU, or on NVIDIA the GPU for trees of some size (docs/DEVICES.md). `"cpu"` is the CPU, with the
same bits on every run: name it to compare solves of a fixed number of iterations. The answer has `run.device` (not where a file is only read), and
`run.gpu_kernel` (`metal`) after a GPU solve. When the GPU fails during the solve (a device error, work it never
wrote, values that are not numbers, or a final gain far above what it measured), the spot is built again and solved
from the start on the CPU, with `run.gpu_failure` and the reason in `run.device_note`; under `gpu_only` it is an error. `THETA_GPU_KERNEL` applies as in section 9. `THETA_GPU3_DF=0` sums the
showdowns in compensated f32 instead of double-float: faster, less exact, for experiments. Design, agreement with the
CPU and timings: `results/gpu_3way_2026-12-21/README.md`; tournament payoffs: `results/3way_icm_gpu_2026-12-24/README.md`,
with bunching: `results/3way_icm_bunching_2026-12-24/README.md`.

    theta --json call postflop_solve_multiway '{"board":"Qh 9c 5d 2s","pot":12,"players":[...],"bets":{"bet":"66,a","raise":""},"device":"gpu"}'

A 3-way single-raised pot on the river (100bb, CO opens 2.5, BTN and BB call, SB folds; BB ante 1bb posted on top of
the stack, so the pot is 9bb and everyone has 97.5bb behind; every player's full preflop range; file
`results/multiway_2026-12-14/river_srp3.json`):

```json
{"board": "Ks 8d 4c 7h 2s", "pot": 9,
 "players": [{"name": "BB",  "stack": 97.5, "range": "99-22,A9s-A2s,K9s-K2s,..."},
             {"name": "CO",  "stack": 97.5, "range": "99-22,ATs-A2s,KTs+,..."},
             {"name": "BTN", "stack": 97.5, "range": "TT-22,AQs-A6s,KTs+,..."}],
 "bets": {"bet": "33,75,a", "raise": "100"}, "cap": 3, "round_to": 0.1,
 "iterations": 300, "check_every": 50, "target_exploitability": 0.3}
```

Result (250 iterations, 255 decisions, 1 MB): EV BB 2.32, CO 2.94, BTN 3.75 bb (they add up to the 9bb pot), and each
player's best-response gain 0.14 / 0.20 / 0.29 % of the pot.

- **Players** by seat in any order, else first to act after the flop first: `name`, `stack` (behind), `range` (any syntax of section 3,
  or 1326 weights), optional `invested` (chips put into the pot before the board: who can win which pot when a player is all-in already, `stack` 0, and the stack at the start of the hand under tournament payoffs; for every player or none), `seat`.
- **Bets:** exactly as for two players (section 9): the same text is the same game. `{"bet": "33,75,a", "raise": "60 | a"}` for every street, or per
  street (`flop`, `turn`, `river`), raises by level, `donk` bets (into whoever bet last on the street before, while that player still has to act), and one
  player's own under the player's name: `{"flop": "33", "BTN": {"flop": "33,75"}}`. Left out: bets 33 and 75 %, raises 60 %. `""` is none.
  `cap` (bets + raises per street), `allin_commit`, `allin_threshold` (of the pot, against what is
  left of the most an opponent still in can call: with 1,000 against 100 and 300 all-in is 300), `round_to` (bet totals rounded to
  this many chips; left out: whole chips, or hundredths where whole chips would move a bet by more than 3 %).
- **Cash games:** `rake: {"fraction": 0.05, "cap": 3}` (each pot, main and side, raked with the per-hand cap shared, so
  about fraction x the contested pot up to the cap; a postflop pot is always raked, uncontested too) and
  `caps: {"max_bet": 300, "max_raises_per_street": 3, "bet_increment": 1, "min_bet": null, "max_bet_total": null}`
  with section 7's meaning (Washington: bet + 3 raises, $300 max wager), the largest bet rounded down to a whole `round_to`.
- **Tournaments:** `equity` exactly as for `nash` (section 6); `others` (stacks of the seats not in the hand) or
  `table_stacks` + each player's `seat` (`fgs` needs these; with `small_blind`, `big_blind`, `ante`, `ante_type` and
  `moving_button` for the next hands); bounty lists in table order. Example:
  `"equity": {"model": "icm", "payouts": [40,25,15,10,6,4], "bounty": {"type": "progressive", "bounties": [10,10,10,10,10,10]}},
  "others": [20, 15, 50]`. EVs are then in the payout unit.
- **Node locks:** `locks: [{"line": "x-b3", "player": "CO", "strategy": {"x": "AA,KK", "b9": "QQ"}, "combos": null,
  "until_iteration": null}]`. `line` is the action path (`x` check, `c` call, `f` fold, `b<total>` bet/raise to that
  street total, `/Kh` a dealt card), joined by `-`. Each combo's weights over the actions are normalised; only the
  combos given (or `combos`) are locked, the others keep learning; `until_iteration` lifts the lock and the solve
  continues.
- **Stopping and resources:** `iterations`, `target_exploitability` (% of the pot, chip EV), `check_every`,
  `threads`, `algorithm` (`dcfr` default, `dcfr-g3`, `dcfr-g4`, `cfr+`, `dcfr+`, `vanilla`, `mccfr`; [research methods](reference/research-methods.md) by name),
  `low_memory` (no strategy sums: about half the solver state, the last iterate is the answer; about 1.3x the
  iterations of `dcfr` to 0.3 % pot on the 3-way river, experiment E3), `spike_guard` / `spike_grace` (on with
  `low_memory`: an `iterations` limit that arrives while the largest gain spikes is extended by a quarter, checks twice
  as often, until a check is back near the recent best; `accuracy_warning` if it lasts; "Spike guard" in §9),
  `memory_limit_mb` (default: `THETA_MEMORY_MB`, else the memory available without swapping; a solve over it is
  refused before allocating, with the estimate),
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

**Reading the exploitability.** 2-way, CFR converges to a Nash equilibrium and one exploitability number says how far
away it is. With three players there is no such guarantee: CFR's average strategies converge to a coarse correlated
equilibrium, which need not be a Nash equilibrium. theta therefore reports, **per player, how much that player would
gain by switching to a best response while the other two keep their strategies** (computed exactly). Small numbers
for all three (a few tenths of a percent of the pot) mean nobody can profit much by deviating alone: a usable
equilibrium. A gain that stays high while iterating means the solution is not a Nash equilibrium for that player;
treat its strategy with care. The gain does not measure what two players could gain by colluding.

**Save and open** (`.theta`, theta's own format): `"save": "spot.theta"` on `postflop_solve_multiway`
writes the arguments (cash preset and bunching included) and every regret and strategy sum and lock of the solved
game, compressed (`"save_precision": "strategy16"`: only the average strategies in 16 bits, smaller, for viewing).
`postflop_load_multiway` rebuilds the game from the file's arguments, puts the numbers back (exact: the same
strategies, EVs and gains as the solve that wrote it) and returns the same report; `iterations` solves on that many
more, `lines` / `hand_evs` / `detail_depth` choose what to report, `save` writes it again. Players with names of people come back as P0, P1, ... (the save says so). `postflop_load` on a
multiway file says to use `postflop_load_multiway`.

    theta --json call postflop_solve_multiway '{"board":"Kc Qd 7h 4s 2c", ..., "ante":0, "save":"three.theta"}'
    theta --json call postflop_load_multiway '{"file":"three.theta","lines":["x-x"]}'
    theta --json call postflop_load_multiway '{"file":"three.theta","iterations":200,"save":"three-more.theta"}'

Limits: turn trees are ~45x a river tree and flop trees ~2000x (flops: one bet size; full preflop ranges fit (rainbow
1.9 GB, monotone 0.55 GB); a monotone flop reaches 0.7 % / 0.2 % of the pot max gain in ~6 / ~12 minutes on an idle
M3 Pro, a rainbow one ~3.5x that, `results/engine2_2026-12-14.md`;
two sizes on a rainbow flop need ~11 GB); ICM solves
take about 1.4x the CPU of chip EV; suit-isomorphic cards are solved once (`isomorphism`, on by default, off with locks; tournament solves from the flop or turn made
before 2026-12-24 with it on were wrong and need solving again, docs/reference/multiway.md); 4-way pots are exact too (a river with 350-590 combos a player: 1.2 s for 50 iterations for chips, about 20 s under ICM, on 4 cores),
on the CPU only. Benchmarks: `results/multiway_2026-12-14.md`.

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

**Reference set and comparison** (2026-12-17): `fixtures/gtow/` holds GTO Wizard library solutions with per-hand
strategy, EV, EQ and EQR (8-max MTT ChipEV preflop 20 / 40bb, heads-up push/fold, six 40bb BTN vs BB flops with their
turn and river subtrees; README there: definitions, ante mapping, GTOW's trees). `node scripts/compare_gtow.js
<fixture>... --theta <bin>` first diffs theta's tree against GTOW's on every saved node, then compares strategies, EV,
EQ and EQR (theta's own EQR, which is GTOW's since 2026-12-17: no conversion); its EQR check exits 1 when theta's $P$
differs from GTOW's or GTOW's EQR is not its EV / (EQ x $P$). `--turn` / `--flop` also solve the turn / flop root
from GTOW's ranges (`--flop --light --lighter --cap 3` keeps a flop tree near 3 GB: GTOW's c-bet size and all-in on the
flop, one size and all-in raises below, with `--memory-mb 3500`; `--estimate` prints the tree's memory and stops;
`--reuse` reads the .theta files of an earlier run in `--out` again; `--no-river` skips the rivers; `--river-menus
saved|preset|RULES.json` sets the river menus below a turn or flop solve: the saved river's, `tree_preset
gtow_library`, or `runout_bets` rules read from GTO Wizard; `--gtow-rounding` rounds the turn and flop sizes to GTO
Wizard's whole % with `chip_unit` 5). Results in `results/gtow_reference_2026-12-17/` and `results/eqr_gtow_pot_2026-12-17/`.

**GTO Wizard match suite** (2026-12-20; run it before a release): `scripts/gtow_suite.sh --theta <bin> [--tier
quick|standard|full]` solves GTO Wizard library spots on GTO Wizard's own trees and grades each against GTO Wizard's
answer with limits set by GTO Wizard's accuracy (its library is solved to 0.3 % of the pot): `quick` (about a minute)
= heads-up push/fold 5.125bb and the river roots of the six 40bb flops (whole river subtrees, exact trees);
`standard` (about 20 minutes) adds the six turn roots with `tree_preset gtow_library` below and the Ks7d2c4h turn
root on GTO Wizard's exact per-runout tree; `full` adds the six turn roots with the saved river menu (controls: graded for the table, never failing).
Exact trees pass at an EV gap up to 0.3 % of the pot (warn 0.6 %), root actions within 3 points (warn 6), per-class
strategies within 5 points on average (warn 8); approximate trees (the turn roots whose rivers are not GTO Wizard's)
at 0.6 % / 8 / 10 (warn 1.2 % / 12 / 15). A tree difference or an EQR-check failure fails. It prints a table and
writes `suite.txt` / `suite.json` and each check's `compare_gtow` output under `--out` (default
`results/gtow_suite_<date>/run/`); exit code 1 on a failure. Results: `results/gtow_suite_2026-12-20/`.

### Sims Library: ready-made solutions (2026-12-20)

The Sims tab's **Library** lists ready-made solutions by format (Cash, MTT ChipEV, MTT ICM by stage, Bounty), players and
depth, from two kinds of source (`theta_library::sims`):

- **Theta**: theta's own library solves, a folder with `index.json` (format `theta-library/1`: per entry the format,
  stage, players, depth, the preflop line before the decision, exploitability in % of the pot, the ante structure, the
  tree, theta's version, `included` or `downloaded`, the file and the chart) and the solved files beside it. An entry whose
  file is missing is listed as not downloaded. `favourites.json` in the same folder keeps the favourites of every source.
- **Reference** (read-only, never copied into theta): folders the user names, read in place: Range Library packs
  (`{src, depth, model, ante, nodes}` with the 2 %-step encoding) and saved GTO Wizard / Octopi preflop trees (`kk/1`).
  Every 2-way decision of a pack is an entry (first in, vs a limp, vs an open, vs 3-, 4- and 5-bets); of several
  saves of the same run only the newest is listed. Labelled by source (Range Library, GTOW pack, Octopi pack), no
  exploitability ("—"), the ante as the pack has it (GTO Wizard posts from the stack, Octopi on top).

Every entry spells out its ante: "BB ante 1bb · from stack", "0.125bb each · on top", "No ante". Seats use the last n of
U9 U8 U7 LJ HJ CO BTN SB BB; sizes are "to Xbb"; chart actions run all-in, raises big to small, call / check, fold.

    theta --json call library_spots '{"library": "~/theta/library", "reference": [{"path": "/packs/gtow"}], "query": "BTN vs BB 25bb ICM bubble"}'
    theta --json call library_spot '{"library": "~/theta/library", "reference": [{"path": "/packs/gtow"}], "id": "theta:chipev-8max-25-bb-vs-btn"}'
    theta --json call library_mark '{"library": "~/theta/library", "id": "theta:chipev-8max-25-bb-vs-btn", "favourite": true}'

- `library_spots`: the search is read into filters (seats, depth `25bb`, `ICM` / `chipEV` / `cash` / `bounty`, `near
  bubble` / `bubble` / `ITM` / `final table`, `8-max` / `6-max` / `HU`, `theta` / `GTOW` / `Octopi` / `range library`,
  `open` / `limp` / `3-bet` / `4-bet`; other words must be in the name) and combined with the tree's filters (`format`,
  `stage`, `players`, `depth`, `kind`, `sources`, `favourites_only`, `on_disk_only`). Returns the spots, `tokens` (what
  the search read), `tree` (counts by format › stage › players › depth over the sources shown), the source counts, the
  favourites and `problems` (files that could not be read). When a search finds nothing, `near` lists the same spot at
  other depths (nearest first), other stages and other formats. Packs are kept in memory between calls (registry
  `library.packs`, 400 files, an hour idle) and read again when a file changes.
- `library_spot`: one entry with its chart (`grid`: each action's share of the 169 hands, chart order), `others` (the
  same spot from the other sources: same format, players, depth, seats and decision) and `resolve`: for a Theta spot
  its file; for a reference spot the `nash` arguments of its game (stacks in big blinds, the ante as the pack has it,
  a simple tree with the pack's sizes) with `locks` that make every decision on the line before the spot take its
  action as often as the pack says, so a re-solve starts from the pack's ranges; `ranges` (the two players' ranges at
  the spot) and `notes` (an ICM pack has no payouts: chip EV until they are set).
- `library_mark`: `favourite` true / false (any source), `remove` deletes a downloaded Theta spot's file (included and
  reference spots cannot be removed).

The server's confinement applies: the reference folders must be inside its root or granted by the desktop app
(Library › Reference folders…, a folder panel).

## 12. Saved hands, exports and analysis

| Task | Operation (CLI) |
|---|---|
| Open a saved hand, sample more | `load` (`theta load`). The same `seed` deals new hands: the deals the hand has had are part of it (a repeated call on the same file repeats itself with `threads: 1`; `rng_state` is taken as given). A leafnet or realization save is shown, not sampled on (section 5). |
| Convert between `.hrcz` and `.theta` | `convert` (`theta convert`) |
| Solve from a postflop decision of a saved hand | `subtree_from` (`theta subtree-from`) |
| Hands filtered by EV edge, EV graph | `filter_by_edge`, `ev_graph` |
| Line statistics (VPIP, c-bet, ...) by playing the solution | `line_stats` (`theta line-stats`), `line_stats_control` |
| Cards left after a line (bunching) | `bunching` (`theta bunching`) |
| Hand histories from a solution | `hand_histories` (`theta histories`) |
| A 2-way flop for a postflop solver | `pio_export` (`theta pio-export`) |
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

A live hand (`/api/live/<id>/save`) takes `"precision": "strategy16"` too (a `.theta` path). Postflop: `.theta` (section 9); multiway: `.theta` (section 10).

Reference: [solver reference](reference/solver.md) ("Save files", "theta's save format", "Hand views and node commands") and
[structures, ranges and exports](reference/structures-ranges-exports.md).

## 13. Hand histories

    theta import hands.txt                          # PokerStars, GG, Winamax, iPoker, 888, ... (14 sites)
    theta review hands.txt --icm 50,30,20           # hero's push/fold decisions against Nash ranges

Operations: `import_hands` (each hand with the `nash` arguments to solve it), `review_hands`, `tracker_import`
(HM2/PT4 queries). Reference: [hand histories](reference/hand-histories.md).

**My hands** (`my_hands`; the GUI's My hands page, `M`): the hero's decisions checked against theta's solves. Paused since January 2027: it has known faults, and the app hides it for now.

    theta --json call my_hands '{"path":"hands.txt","max_postflop":12}'
    theta --json call my_hands '{"path":"hands.txt","payouts":[50,30,20],"max_push_bb":12,"postflop":false}'

- Preflop: the push, call and overcall decisions of stacks up to `max_push_bb` (default 15) against push/fold Nash at
  the hand's stacks, blinds and antes (`review_hands`), chip EV, or ICM with `payouts` (losses then in prize units).
  Deeper preflop decisions are counted in the stats (VPIP, PFR, 3-bet) but not graded.
- Tournament hands under ICM: with `payouts` (two prizes or more) the postflop decisions are graded under ICM too
  (`postflop_icm`, on by default then; `postflop_icm: false` grades postflop in chip EV; `true` without payouts is
  refused).
  Each flop is solved with the payouts and the hand's stacks (`postflop_solve`'s `equity` and `table`: the two
  players' chips behind, everyone else's stack at the table less antes and blinds), so the EVs are prize money; each
  postflop decision gets `units: "prizes"`, `loss` and `ev_loss` in prize units, `prizes_per_bb` (what a big blind of
  this pot is worth in prizes: `pot_value / pot` per chip) and `loss_bb`, the loss in those big blinds. Without
  payouts, or with `postflop_icm: false`, postflop is chip EV (`units: "bb"`).

      theta --json call my_hands '{"path":"hands.txt","payouts":[50,30,20]}'                          # postflop under ICM
      theta --json call my_hands '{"path":"hands.txt","payouts":[50,30,20],"postflop_icm":false}'     # postflop in chip EV

- Postflop: 2-way pots that reach the flop with chips behind (at most `max_postflop`, the most recent first).
  The flop is solved exactly through the solve cache with a small tree (flop 50 %, turn 70 %, river 70 %, raises
  all-in; over the memory limit, one flop size and check or all-in after; `accuracy` default 1.5, `max_iterations`
  200 as the time budget) with ranges ASSUMED from the preflop line
  (top shares by role: open by position, call, BB defend, 3-bet, call a 3-bet, 4-bet, limp; `ranges` overrides a share
  or gives a range text), the hero's own combo always included. The hero's line is followed (each bet to the tree's
  nearest size by the chips it puts in, the turn and river as dealt) and every hero decision graded with Play's grading
  (`play::review::grade`): the EV of the best action minus the action taken for his exact combo; an action theta plays
  10 %+ of the time with it is part of its mix and costs 0. A bet that is not all-in is read as the tree's all-in only
  when it puts in at least half of it (2026-12-17: a 7.5bb river bet with 34bb behind was graded as the all-in in the
  smaller tree, whose river has check and all-in only). The walk stops where the line leaves the tree, and `notes`
  says where and why ("graded up to the river: your bet 7.5 bb (1500) is not in the solved tree, which has Check,
  All-in 34.3 bb"); the smaller tree is said in `notes` and in each of its decisions (`tree_note`).
- Postflop decisions are in big blinds: `action`, `best` and `mix[].label` ("Bet 3.13 bb (50%)", "All-in 34.3 bb",
  the amount the action puts in now), `mix[].ev_bb`; the solve's chip labels stay beside them (`action_chips`,
  `best_chips`, `mix[].label_chips`). `played` is the hand's own action ("Bet 7.5 bb") and `mapped` says when it was
  graded as another size ("graded as Bet 8.75 bb (70%), the nearest size in the solved tree"). Each replay action
  carries its poker words (`verb`: fold, check, call, bet or raise; a hand history's "raise" is a bet when nobody has
  bet on the street), `text` in bb ("bets 2 bb", "raises to 7.5 bb") and `chips` (the same in the hand's chips).
- WHY at each graded postflop decision but a fold (`why`, default true; after GTOpen 1.49.0): while the flop's solve
  is open, `postflop_why` splits what the hero's bet or raise gains over the check or call for his own combo (after
  a check or call: the bet or raise the solve makes most there, so you see what you passed up) into value, bluff,
  equity denial, called by better (`draw`) and the costs (pays, bloat, raised, lost), in bb, with the kinds of hand each part comes
  from (`decisions[].why`: target, base, gain_bb, kind, bet, frequency, parts, who, notes). `why: false` skips it (one
  best-response walk per decision; seconds on a wide flop).
- WHY against every other choice (`decisions[].whys`, with `why`; after GTOpen 1.52.0): at each graded postflop
  decision, folds included, the hero's action against every other action the solve has there that is solved (the
  fold, or one the range takes at least 5 % of the time), each the exact split of the louder action over the quieter
  (`postflop_why` with both): `other`, `target`, `base`, `yours` (which of the two the hero played), `edge_bb`
  (EV(yours) - EV(other) for the combo), `best` (the other is the solve's best and yours is not; it comes first, then
  the others by how often the solve plays them with the combo), `closes` (a call against the fold, in the call's
  parts), and the fields of `why`. docs/reference/my_hands_odds.md.
- ODDS (`decisions[].odds`, after GTOpen 1.53.0 / 1.54.0; formulas in docs/reference/my_hands_odds.md): facing a bet,
  `call` with the hand's own amounts in bb (`pot`, `call`, `bet`, `before`, `raise`, `to`) and `pot_odds` = call /
  (pot + call), `equity` (the combo against the betting range, no more betting), `gain` = EV(call) - EV(fold) in bb,
  `got` = (gain + call) / (pot + call), `eqr` = got / equity (the call's EQR, not the range viewer's) and `net` = got -
  pot_odds, with net x (pot + call) = gain exactly; `mdf` (`mdf` = before / (before + bet) beside `defends` = `calls`
  + `raises`, the share of the hero's range the solve continues with); `bluffs`, the hero's own bet or raise and the
  ones the solve makes with the combo that are bluffs or semi-bluffs with it: `needs` = risk / (risk + pot) beside
  `folds`, how often the solve's other player folds to it against the hero's two cards (two at most).
- A hand read twice (the same site and hand number: one file dropped twice, or a newer export of the same tables) is
  kept once; `duplicates` counts the copies dropped, and a note says so.
- Result: `decisions` (street, spot (c-bet or check, facing a c-bet, bet or check, facing a bet, push or fold, call a
  push), position, line, action, theta's best, verdict, `loss_bb`, theta's mix for the combo (each with `name` in Theta's names, `kind`), `open`: the spot and
  path to open in Postflop, `table`: the table as faced for Practice (board so far, `pot_bb`, `to_call_bb`, `behind_bb`, `at`: the
  action's index in the hand, `line`: the postflop actions so far in Theta's names), preflop `edge_bb`: what the play gained
  over the other action, chip EV only), `mistakes` worst first, `leaks` grouped by street, spot, line, hand class and position,
  `stats` (you and theta on the same decisions: VPIP, PFR, 3-bet, short-stack pushes and calls, flop c-bet, fold to a
  c-bet), `trend` (loss by day, per 100 hands), `replays` (players, positions, actions, board per hand, and `end`: how the
  hand ended — `how` showdown or fold, `pot`, `won` per player, what came back uncalled, the cards shown and the
  site's words for them, the hero's net, and `rake`: the pot less what was paid out, only where it can be rake, at
  most 15 % of the pot or 1 bb, else `unexplained`; read from the text by `theta_history::ending`, from the actions
  alone when the text says nothing), `notes`. A postflop decision's `open.sizes` holds the hand's own bet and raise
  sizes by street (% of the pot; raises % of the pot after calling; `a` all-in) for Open in Postflop.

## 14. GUI, HTTP API and MCP server

    theta-website                       # the app and its HTTP API at http://127.0.0.1:8787/ (`--root DIR`, `--addr HOST:PORT`, ...: `theta-website --help`)
    theta-website mcp --root DIR        # MCP server on stdin/stdout (Claude Code, Claude Desktop, ...)
    theta-website http --root DIR       # the same as without `http`, for scripts that say it

### Desktop app

The same GUI in its own window, with its own built-in server (Tauri 2; macOS, Windows, Linux):

    cd crates/theta-desktop
    cargo install tauri-cli --version "^2"     # once
    cargo tauri build                          # macOS: target/release/bundle/macos/theta.app (about 26 MB)

Open `theta.app` like any Mac app. The data files are compiled into it, so the app can be moved or copied anywhere. Unsigned builds: right-click, Open the
first time (macOS), or "More info, Run anyway" (Windows SmartScreen). Windows and Linux builds come from building on
those systems (or CI).

Saving and opening work the desktop way (2026-12-18; sims are expensive, so they are saved once and opened):

- **File menu** (macOS: the menu bar; Windows and Linux: in the window, Ctrl for ⌘): New Sim ⌘N (the Sims home),
  Open… ⌘O, Open Recent (Clear Menu), Close Window ⌘W, Save ⌘S (into the sim's file: its autosave or the file it was
  saved as), Save As… ⇧⌘S, Save Setup Only… (preflop: the hand config, .json), Export (HRC .hrcz for a preflop hand), Show Sims Folder ⌥⌘R. Items
  that do not apply to the page are greyed out.
- **The system's Open and Save panels.** Save As first asks theta's two choices, Format (preflop: theta .theta, or HRC
  .hrcz) and Precision for .theta (Exact: the same numbers, can keep solving;
  Small: strategies only), then the system's panel names the file and the folder (it starts in the Sims folder).
- **Double-click** a `.theta` or `.hrcz` in Finder or Explorer to open it in theta (the app bundle registers
  both; macOS draws their icons from the app's icon, the bird), or **drop** one on the window. A file named on
  the command line (`theta-desktop FILE`) opens too.
- **The Sims folder** (`~/Documents/Theta Poker/Sims`: the folder keeps its name whatever the brand, so saved sims stay put; or the documents folder of Windows and Linux; Settings, Library
  files: Change…, or `THETA_SIMS_DIR`): every finished solve is saved there on its own, exact (a Monte Carlo preflop
  hand after each solve or Continue, a postflop tree after Solve or Exact, a finished flop report), never over
  another file; saved and opened files are listed under Continue on the Sims home and in Open Recent.
- **Unsaved changes** (a solve running, a lock edit not saved yet) show as the dot in the close button on macOS; the
  window title stays "theta". Closing asks first, as before.

The page reaches the shell only through a few commands of its own (`crates/theta-desktop/src/bridge.rs` says which
and why that is safe: no Tauri core or plugin commands, files only as the user picked them). The web GUI in a
browser keeps the in-page Save and Open dialogs. `crates/theta-desktop/check-files.sh THETA_BIN` checks Save, Open,
the autosave and the recent files in the real window.

**Practice** (`practice_round`, `practice_grade`, `practice_score`; the GUI's Practice page, `X`; after GTOpen 1.60.0,
reimplemented): your own decisions from a My hands review, dealt again one at a time; paused with My hands. Nothing is solved: the review
has already graded every decision against Theta's solves.

    theta --json call practice_round '{"review": REVIEW, "by": "spot", "leak": "Flop · facing a c-bet", "hands": 12, "seed": 7}'
    theta --json call practice_grade '{"item": ITEM, "choice": "Call 1.95bb"}'
    theta --json call practice_score '{"answers": [ANSWER, ...]}'

- `practice_round`: `review` is a `my_hands` result. `leaks`: the decisions grouped `by` spot (street and decision,
  default), hand class, position (your seat against the other player's), street or line, each with `decisions`,
  `misses`, `loss_bb` (EV lost at the table) and `loss_per_decision`, worst first. `items`: a round of `hands`
  (default 12) from `leak` (none: every leak), the misses (worst first when there are more than fit) mixed with
  decisions played right (`mix_right`, default on: one for every two misses), shuffled by `seed`; `close_only` keeps
  hands whose two best actions are within `close_bb` (default 0.3 bb); `only` deals given item ids (Repeat my misses).
  An item: `id` (hand:n), `spot_label`, `seat`, `villain`, `cards`, `board` so far, `pot_bb`, `to_call_bb`,
  `behind_bb`, `ante` and `big_blind` (chips; the ante is each player's), `line` (the actions so far: preflop "to
  2.2bb", postflop in Theta's names), `choices` most aggressive first (All-in, raises and bets biggest first, Call or
  Check, Fold; bets bNN and raises rNN as % of the pot, the raise after calling, with the amount: "b33 (1.95bb)", "r50
  (6.8bb)"), `table` (what you played and its loss), `open` (the spot for Postflop) and `answer` (Theta's mix: each
  choice's frequency and EV in bb against folding now; EQ, EQR and pot odds for a call faced) for `practice_grade`.
- `practice_grade`: My Hands' grading (`theta_grade::grade`): Theta's best action, or one it takes at least 10 % of the
  time, plays `as_theta` with `loss_bb` 0; otherwise `loss_bb` = best EV − your EV. Also `mix` (frequency, EV and
  `cost_bb` per choice, best and picked marked), `theta_does` in words ("r50 (6.8bb) 27.6% of the time"), the hand's
  `ev_bb` with Theta's mix, `equity`, `eqr`, `pot_odds` and `table`. Grading the action played at the table gives My
  Hands' own loss (tests/practice.rs). Preflop push / call decisions under ICM have no bb EVs (My Hands grades them in
  prizes): they are graded by Theta's action alone.
- `practice_score`: from a round's answers (the first answer of each hand counts): `done`, `as_theta`, `misses`,
  `share`, `loss_bb` beside `table_loss_bb` (what the same decisions cost when played), `by_spot`, `miss_ids`.

### The GUI

Start `theta-website` and open http://127.0.0.1:8787/: it opens the **theta app** (`/app/`), theta's one GUI. The
top bar has the sections Sims (the Sims home: start a tournament, postflop or cash spot, open a file, continue a
recent sim; Preflop `P`, Postflop `F`), Play (`G`), Review (Import `I`) and Tools (Tools `K`, Range
editor `R`, Files `D`; Practice `X`, My hands `M` and Models `O` are paused for now), a breadcrumb (Sims › Postflop › the board) or the section's pages as tabs,
Settings (`⌘/Ctrl+,`), the shortcut list (`?`) and the ⋯ menu (Help, Check for updates, About). The app has one light theme. Every range grid fits the window: no scroll to see or edit a range. A dialog
closes with Escape, Cancel or a click outside it; one holding work (an edited range, Settings or Save with a field
you changed) asks "Discard changes?" first; the browser's Back closes it too, an option-only one (Quick analyze, exports) closes at once. Everything runs in the server on your machine; files are read and
written in its folder (`--root`). (The older interfaces, Classic, Studio, Lab and the first postflop page, were
merged into the app on 2026-12-16; their addresses, `/?classic`, `/studio/`, `/lab/`, `/postflop/`, open the
matching page of the app.)

**Quick MTT** (Preflop, the first of Quick MTT / Tournament / Cash; 2026-12-17): one compact section for an MTT spot,
in GTO Wizard's order. Up front, large: **players left**, **places paid** and entries, with where the table stands
(from the money, the bubble, in the money, final table). Then players left, total entries and the prize pool; the
**payouts**: a standard ladder (12.5 % of the field paid; tick **WSOP** for 15 %; the share can be edited) or the
**lobby ladder** pasted as text (§4, Payout ladders: a real ladder always wins), and **Day 1
flight** (the flight is its own tournament: its entries and a standard ladder of its prize pool); the **field**: its
average stack (the other tables' stacks are generated by `mtt_stacks` at Solve) or the field's stacks pasted
(chips or bb; pasting sets players left to the table + the list), with **Generate from the average** to fill the
list and edit it; the **table**: 2-10 seats named by position counted back from the BB (U9 U8 U7 LJ HJ CO BTN SB
BB), stacks in chips or big blinds (a bb hint beside each chip stack), small blind, big blind and ante in chips, and
the ante: **BB ante** (blind first or ante first), **every player** (online events) or none, always from the stack.
Short tables (2-7 handed) keep the names counted back from the BB (5-handed: HJ CO BTN SB BB; heads-up: SB BB); a
seat fewer drops the earliest seat, so BTN, SB and BB keep their stacks, and with the field's stacks listed, players
left follows the table + the list.
The last line says what Solve does: MTT ICM over the whole field, or ICM at a final table (players left = the
table), push or fold. **Open spot file…** loads a GTOW ICM spot (`fixtures/gtow/icm/*.json`, its README; the form's
request then equals the spot's `theta_request` exactly; a spot whose seats are not the positions counted back from
the BB, in action order, is refused), a `theta_request` or plain nash arguments. **Full form…**
opens the spot in the Tournament form (raise trees, bounties, FGS). The form is kept across reloads.

**Preflop** (`P`). Left: the spot. Pick a preset (final table, money bubble, satellite bubble, PKO late reg; cash:
Washington 1-3, 3-5-10) or enter players, stacks in bb by seat, small blind, ante and who posts it (BB ante:
the big blind posts for the table, after its blind unless you pick "Ante first"; everyone; none; always from the stack), the payout model (Chip EV, ICM with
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
- where a call closes the preflop betting 2-way with chips behind (cash and full trees), a "Flop after Call …"
  button opens Postflop with the pot, the effective stack and both players' ranges of that line (OOP and IP set by
  position, the rake carried over);
- on the right: node locking (Frequency lock: how often each action is taken; on a push/fold solve the server chooses the hands that lose least, as
  after the flop; Edit a range: paint the hands that take an action in the range editor; Unlock all), the ranges of the
  players who have acted (Edit opens one in the range editor), each player's equity before the hand and EV, and
  after a lock the change. Locks work on push/fold and full (Monte Carlo) trees alike.

More on Preflop:
- **The spot form** keeps the usual fields in view and the rest in folding sections: a name; up to 10 seats with ⋯
  per seat (duplicate, delete, move up / down / to a seat), Add player, Button ← →, Clear stacks, a chips column and
  a summary line; **From a hand history…** (paste a hand: stacks, blinds, antes, straddle and bounties are filled);
  BB ante order ("Blind first", the default, or "Ante first"); straddle (single, double, button); splash (bb; a
  tooltip says what it is); dead small blind; moving button. FGS: players left is the
  table, the depth comes from the rules in Settings (shown in words), or set it by hand with the 3-way depth and
  "blinds go up at depth N". A satellite can be valued by FGS. **Structure ▾**: pick a built-in or saved structure,
  load one from a file (HRC JSON, SharkScope), save the payouts as a structure, a typical curve, clear. PKO: the share
  paid at once and the paid (KO-P$) column. **MTT stacks** (ICM with players left): from the field average or typed
  / pasted in bb, Generate… (total, players, average, randomize, shape), the server's summary and a distribution
  chart. **Engine**: Monte Carlo or enumerated for either tree, how many hands to deal (until it has settled, or a number), stop at a CI, iterations, play after the flop
  and its bet size. **Betting tree** (full trees and cash): quick, HRC simple (open / 3-bet / 4-bet / 5-bet sizes,
  flats per raise, all-in threshold, SB complete), HRC advanced by position, or a script with its settings; postflop
  off / simple / advanced (per street, donk bets, final betting round); abstraction (buckets per street, or by hand
  class); what a player who may check is offered; players per pot; HRC's settings files (load, save, reset) and all
  settings as JSON; **Preview tree** (the actions, counts per street, the memory per street against free memory).
  Every size is checked as you type. Cash adds one stack for every seat, a third blind, a button straddle, a splash ($), bet steps,
  smallest bet and the engine. "?" beside a section opens its Help topic. Opening a `.json` setup fills the form
  (a push/fold one also solves at once).
- **Solving**: the progress shows the confidence interval (CI) of a full tree; afterwards a line gives the
  iterations and largest exploitability, or samples, CI and whether it stopped early. **Run options…**: more samples
  (+2M / +10M / +50M or any) to a CI target, reset strategies or regret, the sampling algorithm; on push/fold
  continue, reset or start over with fictitious play or CFR+, iterations and seed. A full tree refreshes on screen
  while it samples; a few seconds in, a long solve shows when it will end and lets you stop at a smaller sample
  count. Starting a new solve over an unsaved full tree asks first. `⌘/Ctrl+S` saves, `⌘/Ctrl+Shift+S` saves as,
  `⌘/Ctrl+O` opens.
- **The browser**: Grid / **Tree** (the decision tree with amount, player, range text and a strategy column: off,
  range, EVs, EVs vs best, all actions, continuation; arrows, Enter steps in); a ▾ on each past step of the line takes
  another action there; the unit of a tournament (prize money, table equity %, regular prizes %; the default in
  Settings); grid displays EV vs fold, EV vs best other action and Continuation, and "vs best" in the hand panel.
- **Node menu** (right-click a cell, an action, a line step or a tree row; Shift+F10): copy range `⌘C`, paste range
  `⌘V`, copy / paste strategy `⇧⌘C` / `⇧⌘V`, edit range `Alt+E` (lock it or not), lock / unlock as played
  `Alt+L`, set strategy, frequency lock (target % or an edge), best response `Alt+B`, prune `⌘D`, prune children
  `⇧⌘D`, reset strategies / regret, and the Hand tools of the decision.
- **Postflop decisions of a full tree** are shown on a board you type or pick: each class averages its combos by how
  often they get there, with a per-combo table and class / suit filters; locks there take the board.
- **Side panel**: the players (exploitability, stack details, seat chance in a satellite; click a seat to go to its
  decision), the table (stacks, bets, pot, the line by street), the hand's settings and **Compared with chip EV**
  (the same spot under chip EV: two grids and the differences).
- **Hand ▾** (Preflop's spot header): Save (viewer `.hrcv`, setup `.json`, download to this computer, rename);
  Export (copy as CSV, the grid as PNG / HRC HTML / CSV, the range, every strategy as a zip, a flop to Pio, self-play
  hand histories); Analyse (quick graph of EV by hand, the four node plots: hot/cold equity, range vs players, range
  vs hands, range vs best response; line EV sampling with HRC's stats; bunching; bubble factors); Postflop (create a
  postflop calculation from a flop or later street, change the abstraction, add postflop strategy data); Tree (add or
  replace an action `Alt+Shift+A`, solve the selected branch); the hand's history. An item that does not apply is
  greyed with the reason.

**Open and Save** (Preflop and Postflop, buttons in the spot header). Save writes theta's own format (`.theta`) by
default: the dialog offers HRC's `.hrcz` too for a preflop hand and, for `.theta`, the precision (Exact f32: everything, solves on after opening; Small strategy16:
the average strategies in 16 bits, several times smaller, for viewing). A bare file name is in the theta folder. A
push/fold (enumerated) preflop solve is saved whole as `.theta`: it opens at once with the same numbers and solves on; or as
its setup only (`.json`), which solves again. Open takes
`.theta`, `.hrcz`, `.hrcv` (HRC's viewer save), and a recent file from the list: a preflop hand opens on
Preflop and a postflop tree on Postflop, and a multiway `.theta` on the 3-way page, whichever page
you opened it from. The Sims home lists the recent files under Continue. The format and precision
you chose are remembered in this browser. Both dialogs browse the theta folder (Up, New folder, Upload from this
computer, all files or only openable ones); Save asks before replacing a file and can also download a copy.

**Files** (`D`): every file in the theta folder, newest first, with search and kinds (preflop, spots, postflop,
hand histories, other); `⋯` renames, moves and deletes (it always asks); Theta's own files show when asked for; Open goes to the right page, Download saves a copy on this computer, Import sends a hand
history to the Import page, and files dropped on the page are uploaded.

**Import** (`I`): hand-history files (several at once, from this computer or the theta folder) or pasted text. (Rows of a
tracker database: `tracker_import`; the page does not offer it until it has been tried on a real one.) The tournaments and their hands (sort, filters: text, position, result, max bb, push/fold
only), the import log, Show history (`H`). **Quick analyze** (`Alt+A`) checks the hero's push-or-fold decisions
against Nash ranges (`review_hands`: prizes, KO bounty, warning and mistake thresholds, max effective bb, strict
all-in): a verdict per hand, EQDiff, the Nash range grid. **Open in Preflop** (`Alt+O`, Enter) fills the spot form
with the hand. My hands also takes several files and files of the theta folder (a hand read twice is kept once), and
opens a preflop decision in Preflop ("Solve in Preflop"). An opened hand replays from the deal (`←` `→`; `N` jumps to
the next mistake's decision): the seats still in the hand stand out, folded ones fade, and the last step tells how
the hand ended (showdown or fold, who won what, your result, rake where it can be rake). Each postflop decision shows
theta's mix and WHY for your hand; **Open in Postflop** fills the bet sizing with the hand's own sizes and common
ones (33 / 75 / 125 % bets, 60 % raises), as many as fit in memory by theta's tree-memory estimate (the flop overbet
goes first, then the turn's and the river's common sizes).

**Tools** (`K`): **ICM** (stacks, payouts, a structure or a typical curve, satellites with seats, seat value and the cash
behind the seats; equities, seat chances, bubble factors, what each bust is worth to a player "folding into a seat", and whom
the chips go to (the biggest stack, a seat, the others, you); "Use my tournament spot", which
says what this page cannot hold of it: bounties, a target stack, FGS),
**Bubble factors** (stacks, blinds, ICM or multi-table ICM, KO / PKO, dead SB, moving button, or a saved hand; the
grid of bubble factors or risk premiums, copy as CSV / JSON, export to a file), **Equity** (two or three ranges,
win / tie / lose, three-way finishing orders, the hero's equity by hand, copy report), **Badugi** (heads-up Play vs the solver bot, last-round solve, and ranking), **Structures** (built-in, and a
custom library to edit, organise, import and export: `theta-structures.json` or the file in Settings) and the **API
console** (any operation with JSON arguments, `⌘/Ctrl+Enter`).

**Settings** (`⌘/Ctrl+,`): threads, how often a full tree's working file is written, the unit of tournament EVs,
ask before leaving while a solve runs, FGS depth rules (HRC's by default), the saved-ranges and structures library
files. **Help** (`#/help`) explains the concepts (chip EV, ICM, FGS, satellites,
bubbles, bounties, engines, Monte Carlo, exploits, abstraction, Pio, EVs, rake, caps, review) and lists the keys.
**About** shows the version, the server and its memory. The update line says when a newer
theta is released (Check for updates, Update now, Build and restart). In the desktop app, closing the window while a
solve runs (or with results not saved) asks first, other downloads (CSV, PNG) go to the Downloads folder, and Settings
shows the Sims folder.

**Postflop** (`F`). Build the spot: board (click cards, type "Kh7d2c", or Random flop), pot and effective stack in bb,
OOP and IP ranges (click the mini grid to edit, Paste HRC/Pio/GTO Wizard text, or From preflop: a player's range
at the node you last looked at in Preflop), bet sizes per street (% of the pot, "a" all-in; presets with their memory at 100 bb:
single-raised pot ≈ 0.75 GB, SRP with a 60% flop raise or two flop sizes ≈ 1.3 GB, 3-bet pot, simple ≈ 0.3 GB), bets and raises per street, rake or a Washington preset, Chip EV, ICM or FGS (every stack in preflop order; the positions say who is in the hand)
(payouts, other stacks), accuracy (% of the pot), iterations and threads. The tree's memory is shown under the
form as you type; a tree over 1 GB or half the free memory asks before it runs. Solve, then browse as in Preflop;
at a chance node pick the turn or river from the deck and step through cards with `←` `→`. Under the grid, every
combo with weight, equity, EV and each action's frequency, sortable by any column and narrowed to the pinned hand.
Lock a node (`L` locks it as it is; Set frequencies fills the overall frequencies per combo by EV; Set <hand>
gives one hand class a mix; Unlock): the spot is solved again and the game values before and after are shown; step
on to see how the other player adapted.

**Exploit tools** (Postflop):
- **Grid view** switch above the actions: *Solved*, *Best response* (`B`: each hand's best reply to the other
  player as he plays now, locks included, without a re-solve; the panel gives the solved EV, the best-response EV and
  the gain a hand) and *Why* (`W`: how often each hand bets, coloured by what the bet gains over the check: value,
  bluff, equity denial, called by better, split; hover a hand for its parts and the kind of bet). The WHY lines under the grid,
  one per kind of hand, show the gains (right) and costs (left) per betting combo; hover a line to see only those
  hands, click to keep them; with several sizes, pick the size to explain.
- **Nodelock panel** (`N` or *Nodelock…* at a decision; `app/js/nodelock.js`): Set by *Whole range* (a slider per
  action with its theory value; pin one while the others rescale; the hands are chosen by EV) or *Paint hands* (a mix
  and presets; click cells, hand classes or combos); *Which hands* (All hands / Only painted hands); *Earlier play*
  (Re-solve the whole hand / Keep earlier play fixed / Keep the player's earlier play fixed); *Every runout* on a turn
  or river line; tabs Range, Hand classes (made hands, draws, equity buckets, suits) and Combos (EV, EQ, EQR); theory
  vs nodelocked frequencies; the sim's nodelocks (× removes one, Undo last, Unlock all); *Nodelock and re-solve*.
- **Locks bar** under the line: a chip per locked node (who, where, its mix; click to go there, × to remove), Undo /
  Redo of lock edits (`⌘/Ctrl+Z`, `⇧⌘/Ctrl+Z`). Lock options: *Solve after locking* (off: lock now, an amber line
  says the strategies are the older solve's until *Re-solve*) and *Freeze earlier decisions* (locks the line to this
  node as solved). Set frequencies offers *Least EV loss*, *Scale* or *Least exploitable* (which hands change). One
  frequency typed is `postflop_lock`'s `frequency`; with several (*Least EV loss* only) its `frequencies`.
- **Trust the read** (hand panel, when there are locks): the villain's locks are the read; a slider (5 % steps),
  *Solve at N%*, *Sweep* (100 to 0 %) and a chart of the hero's EV against the read (solid) and in the worst case
  (dashed) by trust; click a point to solve at that level.

**Study tools** (Postflop and Preflop):
- *Study this node* (under the postflop grid): **Summary** (the node in words; range and nut advantage of OOP and IP),
  **Equity graph** (each player's combos sorted by equity, x = share of the range; EV view; hover for the combo,
  its class, category, equity and EV of both players), **Buckets** (strong/good/weak/trash, thresholds editable:
  each bucket's share of both ranges and the player to act's strategy in it), **Hand categories** (made hands and
  draws, same columns). Click a bucket, category or draw to show only those combos on the grid, in the hand panel
  and in the combo table (the pill above the tabs clears it).
- **Quiz** (`Q`, Preflop and Postflop; on Postflop's Sims screen under the current card): a hand dealt from the range of the player to act; pick an action (click or
  `1`–`9`); the solver's mix, each action's EV, your EV loss and a verdict, `Space` for the next; the session score
  is kept in this browser (Reset score); a choice that is not judged, for an action has no EV, is no part of it. Postflop it deals combos (and respects a study filter: quiz yourself on
  flush draws only); preflop it deals hand classes (every combo of a class plays alike).
- **Flop report…** (Postflop, spot header): the spot of the form on 13, 44, 47, 95, 184 or all 1755 flops with a small
  tree; Estimate time first, then Run: progress per flop, the table fills as flops finish; averages by texture or by
  hand class (Group by) with stacked bars, or Why (with Explain the bets: what each kind of hand's bet gains, over
  the flops); Compare with another report of this visit (bet frequencies and OOP's EV
  share flop by flop); Best size… (a best size sweep of OOP's first bet: the best size per flop, ≈ where the solves
  cannot separate sizes, the best-size mix and the cost of always using one size); click a flop to put it on the
  board; CSV export. Reports are cached by the server. **In short** on top of an open report says its main points in
  words (fold it away by its heading; a flop named in it is a link). **Tree**: GTO Wizard sizes (the default: GTO Wizard's
  library flop menu, `sizes: "gtow"`), Standard report sizes (the shared report bet menu) or Setup form sizes. Under the form, "Takes about N min" (the pace of your newest report of
  this spot) or "Takes roughly" (another spot's), nothing before the first report. One report runs at a time: while one
  runs, Run reads **Add to queue**; waiting reports are listed with a × to take one out; STOP stops the running report
  only and the next one starts. The queue is the server's (`report_queue`): it outlives the dialog and a restart.
- **Turn cards…** (Postflop, at the turn card after the flop, or at a turn decision): the decision by kind of turn
  card (overcard, pairs the top card, pairs a lower card, flush card, straight card, blank), with the frequencies, EV
  and equity per kind; click a kind for its cards, a card to go there (`postflop_turn_cards`).
- **Grid filters** (Hand categories tab): click rows to show only those combos (several rows: any of them),
  shift-click to leave a row out, hover to preview; suit buttons (♠ ♥ ♦ ♣: combos holding that suit). The pills above
  the tabs list the filters (× removes one, Clear all).
- **Blockers** tab (Study this node; `web/app/js/blockersmodel.js`, all client side from `postflop_node` with `hands: true`
  and the tab's `postflop_study` data, no new operation): the card grid is the main view. The **Action** selector (most
  aggressive first) sets the grid's colours and the ranking; **Show** picks what a cell says: Frequency Δ (how many points
  more or less often the combos holding the card take that action than the whole range; red more, green less), EV Δ (the
  action's EV for those combos minus the range's, bb) or Blocks value (the share of the other range's value hands the card
  removes). The small number in a cell is the share of the other range the card removes. Click a card (or a ranking row)
  for its panel: EV / EQ / EQR of the combos holding it; every action's range share, share with the card, Δ points and
  EV Δ in bb; and the other range by hand class (share of the range, share of the class removed) with the value and
  bluffs removed. The classes are a fixed map: flush or better, straight, sets, two pair, overpair, top pair = value;
  weaker pair = showdown; combo draw, flush draw, straight draw (flop and turn, hands with no pair) and air = bluffs.
  The ranking lists the 8 best blockers (the card raises the action's frequency most) and the 8 best unblockers (lowers
  it most) with Δ points, EV Δ, value and bluffs removed. Tests: `crates/theta-server/tests/study_views_model.mjs`.
- **Fold** view (Sims, Insights panel: segments Bets and Fold, shown where the player faces a bet; `web/app/js/foldmodel.js`):
  `postflop_why` with the fold as `base` and the call as `target` (default `aside`, flagged when the call is under 5 % of
  the time), shown as what the call gains over the fold: **Favourite** (`value`), **Underdog, gains** (`draw`),
  **Chops** (`split`, shown only when nonzero somewhere), **Underdog, loses** (`pays`) and **Favourite, loses** (`bloat`): the
  words of My Hands (`whymodel.js`), favourite = more than half the all-in equity. They add to
  Call − Fold = EV(call) − EV(fold) (the Parts check tile is the largest gap). Tiles: Call − Fold, pot odds, EQR needed
  (pot odds over EQ), best action, parts check. EQR (call) is the call's own EQR, what it brings back over EQ times the pot
  with the call in it, so it compares with EQR needed; under ICM both and the pot odds are left blank. Below: the selected class's parts with bars, the table by hand class
  (each class with its combos over a line of numbers: how often it calls, the five parts, Call − Fold, to one decimal; two, the full words and the fold share in the tooltips) and the 13 x 13 grid coloured by Call − Fold
  (green: the call gains); click a cell to select the class. Chops needed no engine change: `postflop_why` already
  splits the same-hand ties out as the `split` part (GTOpen 1.56.1's idea).
- **Cell height** (`H`, toolbar): Weight (the hand's weight), Normalized (relative to the heaviest hand, for thin
  ranges) or Full.
- **Combo columns** display (grid menu): each cell split into one vertical bar per combo (suits left to right), its
  height by the combo's weight and its actions stacked (most aggressive on top).
- **Breadcrumb branching** (Postflop): the ▾ after a past step lists the other actions of that decision; picking one
  takes that line instead.
- **Side by side** (`V`, in the grid toolbar): another player's range beside the strategy grid (the opponent
  2-way; preflop multiway, pick the player), hover synchronised between the two grids.
- **Combos** display (grid menu): each cell split into its combos (2x2 suited, 3x2 pairs, 4x3 offsuit), each drawn
  with its own strategy and weight, so suit and blocker effects show at a glance; the hand panel lists every combo
  with its strategy bar, weight and EV (preflop every combo of a class is the same).
- **EV in cells** (`E` on the grid, toolbar toggle, on by default): each hand's EV in the bottom-right corner of its
  cell in the Strategy display, in the node's unit (bb, or $ under ICM and bounties), when cells are at least 30 px
  (never in the small grids).
- **Large EVs in the grids** (here, Sims, the range editor) are written to fit their cell: 1000.02 as 1000.0 or 1000,
  then in smaller type, and only when that is still too wide as 12.3k or 1.2M. The exact EV is in the hand panel
  (hover or tap the hand); Sims and the range editor also show it as the cell's tooltip.
- **CSV** above the combo table downloads the combos shown (hand, weight, equity, EV, each action).

**Ranges** (`R`), the range editor: the grid, sized to fit the window, and beside it the brush and the tools in
tabs (Select, Text, Combos, Saved, Compare, and EVs when the editor was given EVs). Drag over the grid to paint at the brush weight (100/75/50/25 %, `1`–`4`, or a
custom %), `E` the eraser, `B` the brush; clicking a hand that already has the brush weight removes it.
Right-click (or Alt-click) a hand to set its suit combos one by one; suit filters (only ♠, no ♥, ♦♦ suited) work
on that hand or the whole range. Select by rule (pairs, suited, offsuit, broadways, suited connectors, connectors,
suited gappers, Ax, invert) or the top X% (live % and combos). The text box (Text tab) follows the grid and the grid follows
the text (HRC "22+, A2s+, KTo:0.5", Pio "AA,AKs:0.5,AsKd", GTO Wizard text or a 1326-number array). Import from a
GTO Wizard saved tree (file in the theta folder, line, player) or from a solved node; copy as HRC, Pio or GTO
Wizard text; save to and load from `theta-ranges.json` (folders with "/", search); undo/redo (`⌘/Ctrl+Z`,
`⇧⌘/Ctrl+Shift+Z`); compare with a second range (right-click a saved range, or paste one): both, only this, only the
other. A link `#/ranges?range=<text>` opens a range. The same editor opens wherever a range is an input.
Shift-click paints a hand and every better hand of its kind. The top-% fill is exact ("from the top") or grows /
shrinks the range; given EVs (a lock's editor), it ranks by EV and adds Filter by edge (`⌘/Ctrl+E`) and an EV view
of the grid. Range warnings show under the text. **Manage…** (`⌘/Ctrl+B` to the library) edits the saved-ranges
library: new category, rename (`F2`), delete, copy / cut / paste, move, import and export HRC range files, another
library file.

### HTTP and MCP

- MCP: every operation is a tool with the same name and schema. Add it to Claude Code with
  `claude mcp add theta -- /path/to/theta-website mcp --root ~/theta`.
- HTTP: `POST /api/<operation>`; long solves as jobs (`POST /api/jobs/<operation>`, poll `GET /api/jobs/<n>`, cancel);
  hands kept in memory with `/api/live`.
- The server has no authentication and listens on localhost only.

Reference: [agents.md](agents.md) and [server and GUI](reference/server-and-gui.md). GUI design: [GUI.md](GUI.md).

## 15. Speed: threads and memory

**Environment variables.** Every `THETA_` variable, with its values and what happens without it: [environment](reference/environment.md). A program
does not start with a value it cannot read (it says which there are), and tells of a `THETA_` name it does not know.

**One thread setting.** Every parallel part of theta takes its thread count from one place
(`theta_preflop::resources`): the enumerated and Monte Carlo preflop solvers, end valuation, FGS, DE-ICM, hand reviews,
hand histories and line statistics, the 2-way postflop kernels, theta-upi and the multiway solver.

| Setting | Where | Meaning |
|---|---|---|
| `threads` (any operation) / `--threads` (CLI) | per call | the thread budget of the whole call: nothing inside starts more threads (a `nash` with `threads: 4` and FGS uses 4 threads for FGS too). 0 or absent = the default below. 1 = repeatable single-thread Monte Carlo. |
| `THETA_THREADS` | environment of `theta`, `theta-website`, `theta-upi`, `theta-data` | the default when a call gives 0 or nothing (e.g. `THETA_THREADS=5` to leave the efficiency cores of an M3 Pro free, or to run two jobs side by side) |
| neither | | the value measured for that part on this machine (`theta tune`, "Auto-tuning" below), else every core (`available_parallelism`: all P and E cores on Apple silicon; the cgroup quota in a container) |

theta-upi's `set_threads N` overrides it for its session, as in Pio. Monte Carlo hands out deals in batches of 1024
from a shared counter, so performance and efficiency cores both stay busy until the end.

**One memory setting.** `memory_mb` (`postflop_solve`, Monte Carlo `nash`), `memory_limit_mb`
(`postflop_solve_multiway`), `--memory-mb` (CLI `nash`, `postflop solve`): refuse a solve whose predicted memory is
above this many MB, before anything is allocated, with the estimate in the message. Default: `THETA_MEMORY_MB`
(environment), else the memory available when the solve starts (`theta_preflop::sysinfo::available_memory`: what
the machine gives without swapping; it counts container limits on Linux; on macOS free + purgeable + the file cache
above the kernel's floor + what compressing idle pages frees while the compressor has room. Half of it before
2026-12-18: docs/PLATFORMS.md, "Memory budgeting").

    THETA_THREADS=5 THETA_MEMORY_MB=4000 theta nash ... --engine mc --iterations 100000000
    theta nash ... --engine mc --threads 4 --memory-mb 2000

**What a long-running theta keeps in memory** (server, GUI, MCP, an agent's session; refactor phase 4). Everything a
process keeps between calls is in theta-runtime's resource manager and has a limit, so memory goes back down once
the work is done (`scripts/soak.sh` measures it). The limits: an environment variable, else the tuning file's
`limits` object (e.g. `"limits": {"open_solves_mb": 4096}` in `tuning.json`), else the default. They decide what stays
in memory, never an answer.

| What | Setting (default) | Over the limit |
|---|---|---|
| Open postflop spots (`postflop_solve`, `postflop_load`, reports' solves while they run) | `THETA_OPEN_SOLVES_MB` (a quarter of the machine's memory, at least 1 GB) | the spots used longest ago and not in use are written to `spill/<process>/` in theta's cache directory (`.theta`, exact) and freed; the next call on a handle reads it back. Spots solved with Pio's algorithms, on the GPU, with trust set or touched by `upi` stay in memory. Handles are never closed for you |
| Finished flop reports (repeat questions answered from memory) | `THETA_REPORT_CACHE` (64 reports), `THETA_REPORT_CACHE_MB` (256) | the least recently used report is dropped (asked again, it is solved again) |
| Play vs theta's preflop blueprints | `THETA_PLAY_BLUEPRINTS` (8) | dropped, read back from its file when needed |
| Play vs theta's per-session locks | `THETA_PLAY_LOCK_IDLE_S` (600 s) | forgotten when idle (the session itself is a file) |
| Background jobs (the server's jobs, `theta_api::control::start`) | `THETA_JOBS_KEEP_S` (3,600 s) | a finished job nobody asked about for that long is forgotten with its result |
| Live preflop sessions | `THETA_LIVE_SESSIONS`, `THETA_LIVE_IDLE_SECONDS`, `THETA_LIVE_MAX_BYTES` (§14) | as before |

- **Estimate first.** `estimate_only: true` reports what a solve needs before it runs.
  - `postflop_solve`: `estimate` {`memory_bytes` (and `memory_bytes_compressed`), `memory_parts` {`rows`, `metadata`,
    `tables`, `scratch`, `base`}, `available_memory`, `memory_limit`, `fits_in_memory`, `nodes`, `hands`,
    `seconds_per_iteration`, `est_iterations`, `est_seconds`, `est_seconds_range`, `threads`, `method`} from
    theta-postflop's estimate: the tree is counted, not built, nothing is allocated. `memory_parts` splits the chosen
    storage's figure: the regret (and strategy-sum) rows and the node metadata, both exact; one showdown table per
    river board; the solving threads' scratch (about 2 KB per thread and hand of the larger range, 256 bytes on a
    river); the process (13 MB, 23 MB for a tree that deals cards). Memory is within 2 % of the measured peak on turns
    and flops in every storage (2026-12-18, `results/arena_storage_2026-12-18`); time about +-50% (more on a loaded
    machine). A normal solve gives the same
    estimate in its first job progress report and in `run.estimate`, and refuses a tree above the memory limit
    (`memory_mb`; default the memory available without swapping) with the estimate in the message.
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
  a time side by side (`theta_payout::equity::icm_many`), and under ICM and DE-ICM (MTT ICM with more than 20 players
  left) the ends of a tree are too. The numbers are the same to the last bit as the classic order of work, which
  stays selectable for comparisons: `THETA_FGS=classic` (FGS recursion as HRC does it), `THETA_ICM=classic` (ICM and
  DE-ICM's field one at a time), `THETA_ENDS=classic` (tree ends one at a time). Measured on final tables (push/fold): FGS
  depth 1 3-3.7x faster, depth 2 1.8-2.5x, depth 3 1.75x; MTT ICM with 1000 players at other tables 2x (most of it
  setting up DE-ICM's field); a little more memory (up to ~35 MB at 9 players depth 2) (`results/batch_2026-12-14.md`). No GPU path: Metal has no double precision, and single precision changed solved
  strategies beyond the 4th decimal in tests.
- **Preflop internals (2026-12-15).** The same numbers to the last bit, faster and smaller
  (`results/pre_perf_2026-12-15/README.md`): the preflop equity tables load without intermediate copies (about 95 MB
  less peak memory in every preflop run) and FGS's range table is built from one parallel gather (table load
  0.34 -> 0.25 s); the enumerated engine's three-way showdown updates keep their sums in registers (6-max 25bb raise
  tree 1.5x, 230 -> 154 MB); DE-ICM works out only the coefficients of paid places (1000 players at other tables
  2.8x); FGS's threshold solver reads flat arrays and reuses its memo per thread (depth 2-3 about 10%). Plain Rust,
  no platform-specific code; thread counts come from the tuned `threads.*` knobs.
- **DE-ICM window (2026-12-16).** MTT ICM by DE-ICM integrates each table only as far as its smallest stack needs
  (the rest is below 1e-19 of the prize pool) instead of the paper's window for stack ratios up to 1e9: the same
  numbers to the last bit on everything measured, DE-ICM 2.1-2.3x faster, an MTT ICM Nash tree with 1000 players at
  other tables 0.18 -> 0.12 s (`results/speed_fgs_icm_2026-12-16/README.md`, [reference/solver.md](reference/solver.md)).
  `THETA_DEICM_WINDOW=paper` keeps the whole window, for comparisons.
- CPU-tuned builds: `scripts/build-native.sh` (`.ps1` on Windows), which `scripts/setup.sh` runs by default after the portable build (`--portable` skips it). Platform notes: [PLATFORMS.md](PLATFORMS.md).
- **x86_64 (Intel / AMD) with AVX2** (2026-12-18; on by default since 2026-12-20): `scripts/build-x86-v3.sh` builds an x86-64-v3 copy of
  `theta`, `theta-upi`, `theta-website` and `theta-data` (AVX2, FMA; processors since Intel Haswell 2013 / AMD 2015) into
  an `x86-64-v3/` folder next to the portable programs and checks that both give the same bits (`scripts/same-bits.sh`).
  The portable programs start that copy on a processor that has those instructions (`THETA_X86_LEVEL` unset or `auto`;
  `baseline` runs the program as it is): 5-15 % faster on Intel and AMD machines (results/cpu_x86_2026-12-20), answers
  identical either way. On x86_64 `scripts/build-native.sh` builds without gather / scatter instructions (they made the
  tuned build twice as slow on an Intel Xeon). A v3 program on a processor without AVX2 stops
  with a message (`THETA_X86_UNCHECKED=1` overrides, for emulators such as Rosetta 2 that run AVX2 without reporting
  it). [PLATFORMS.md](PLATFORMS.md), "x86_64: AVX2 and FMA".

### Auto-tuning: speed settings measured for this machine

theta's speed-only settings ("knobs": they never change an answer beyond what is already accepted) are measured on
each machine and saved in a tuning file; every later call uses them when the setting is not given or is `auto`.

    theta tune                 # measure every knob and the device classes of river and turn, a flop if there is time (some minutes)
    theta tune --quick         # the short profile (~15 s, about a minute with a GPU; what runs before the first solve)
    theta tune --thorough      # the full mode: more candidates and repeats, larger workloads, flops of every kind
    theta tune --show          # the file, and each knob's value now and where it comes from
    theta tune --reset         # delete the file
    theta tune --no-save       # measure and report only
    theta call tune '{"profile": "quick"}'     # the same as an operation (HTTP, MCP): `tune` {profile, show, reset, save}

**Where a value comes from**, first match wins: (1) an explicit argument of the call (`threads`, `device`; 0 or
`"auto"` is not explicit); (2) the knob's environment variable (below; `auto` is not a value); (3) the tuning file,
when it was written for this machine and this theta; (4) the built-in default (what theta did before tuning). The
whole-call `threads` budget still wins everywhere inside the call. Code: `crates/theta-runtime/src/tuning.rs` (registry,
file, accessor), `tuning_plan.rs` beside it (which profile measures which class, and why the rest is not measured), `crates/theta-api/src/tune.rs`
(calibration).

| knob | environment | default | what |
|---|---|---|---|
| `threads.mc` | `THETA_THREADS_MC`, `THETA_THREADS` | every core | Monte Carlo preflop sampling |
| `threads.nash` | `THETA_THREADS_NASH`, `THETA_THREADS` | every core | enumerated nash: end valuation and tasks |
| `threads.fgs` | `THETA_THREADS_FGS`, `THETA_THREADS` | every core | FGS batches and end equities |
| `threads.icm` | `THETA_THREADS_ICM`, `THETA_THREADS` | every core | DE-ICM (MTT ICM) fields |
| `threads.postflop` | `THETA_THREADS_POSTFLOP`, `THETA_THREADS` | every core | theta's postflop kernel (`postflop_solve`, reports) |
| `threads.pio` | `THETA_THREADS_PIO`, `THETA_THREADS` | every core | `postflop_solve` with Pio's algorithms |
| `threads.multiway` | `THETA_THREADS_MULTIWAY`, `THETA_THREADS` | every core | 3-way postflop solver |
| `threads.realize` | `THETA_THREADS_REALIZE`, `THETA_THREADS` | every core | equity realization's flop solves (not measured: minutes per round; independent flops) |
| `mc.deal_batch` | `THETA_MC_DEAL_BATCH` | 1024 | deals a Monte Carlo thread takes at a time |
| `fgs.chunk` | `THETA_FGS_CHUNK` | 64 | most FGS hands a thread takes at a time |
| `icm.lanes` | `THETA_ICM_LANES` | 8 | ICM states side by side (4, 8, 16) |
| `deicm.lanes` | `THETA_DEICM_LANES` | 4 | DE-ICM tables and field nodes side by side (2, 4, 8) |
| `postflop.split` | `THETA_POSTFLOP_SPLIT` | 5 | the kernel splits action nodes across threads while the board has fewer cards (4 flop only, 5 flop+turn, 6 all) |
| `batch.device` | `THETA_BATCH_DEVICE` (`cpu`/`both`) | CPU workers only | `postflop_report` `device: auto`: `{"flop": "both"}` runs a GPU worker beside the CPU worker (measured on a 4-flop report, `theta tune` and `--thorough`; not by `--quick`); `"flop+locked"`: the same for a report against a player model, measured by `--thorough` |
| `device` | `THETA_DEVICE` (`cpu`/`gpu`/`both`) | the CPU (GPU only with exact bunching without a tuning file) | every path's `device: auto` (format 3), per class `path/players/street/size/payoff/bunching/storage`: path `solve` (`solve/2/...` postflop_solve, with `+locked` for any nodelock or player model; `solve/3/...` postflop_solve_multiway), `report` (postflop_report's flops, `report/2/flop/*`), `realize` (equity realization's flop solves), `label` (leaf-net labels), `preflop.nash` (the enumerated engine's three-way updates, §5 "On the GPU"; extras `+alg=fp|cfrplus+tree=pushfold|raise`; `theta tune` measures the exact classes and writes the faster device; the CPU without a measurement, for a class the kernel refuses and always for fictitious play on raise trees), `preflop.mc` (the Monte Carlo engine's deals, §5 "On the GPU"; extra `+tree=pushfold|raise`; measured by `theta tune`, the CPU kept without a measurement), `preflop.fgs` (FGS's future hands, §5 "On the GPU"; extra `+depth=1|2|3`, the size always `small`; measured by `theta tune`, the CPU without a measurement); size small < 64 MB, medium < 1 GB, large (3-way: under 600 decisions, under 3,000, more); payoff `chipev` or `icm` (ICM, bounties, FGS); bunching `none`, `marginal`, `exact` or `separable` (the CPU's) (`preflop.nash`: `none` or `folded`); storage `f32`, `lowmem`, `compact`, `16bit`; e.g. `solve/2/turn/small/chipev/exact/compact`. Values: `cpu`, `gpu`, `{"gpu": "metal-bf"}` (one kernel), `{"both": share}`, `{"workers": {"gpu": 1, "cpu_threads": 0}}` (a GPU worker beside the CPU workers of a batch). An unmeasured class takes the nearest smaller measured size of the same class, else its path's wildcard (`report/2/flop/*`), else the CPU, named in `run.device_note` with the profile that measures it. Stated defaults for a class not measured: nodelocks and `marginal` bunching go by the same tree without them; on NVIDIA (CUDA) a 3-way solve goes to the GPU from 3,000 decisions, and from 600 after the first 3-way solve of a run. A CPU that won on a smaller size does not stand against a default that says GPU; else it is kept for the bigger one, and the note says which race times that size |

Why each is answer-neutral: thread counts, chunks and splits only change who computes which independent piece (each
written to its own slot, combined in a fixed order: the same bits; multi-thread Monte Carlo was never repeatable,
`threads: 1` still is, at any deal batch); lanes do each lane's scalar operations in the same order (the same bits);
the GPU runs the same DCFR in f32 (agreement within the bounds of `theta-api/tests/gpu.rs`). **Not tuned**, because
they change results and stay your choice: `cfr_variant`, `prune`, `runouts`, iterations / accuracy / seed, the
bunching method, 16-bit storage and save precision, the card abstraction; also not: `isomorphic`
(a memory setting), `memory_mb`, the solve cache, the `THETA_FGS/ICM/ENDS=classic` comparison switches (batched
measured faster everywhere), the allocator (mimalloc, compiled in, no run-time setting). `theta tune --show` lists
them with the reason.

**File format 3** (2026-12-22, GPU everywhere): one device table for every path (`knobs.device`: `value` the class
table, `costs`, `classes` with every path's runs). A **format-2** file (2026-12-19: `postflop.device` with
`street/size/feature` keys, `batch.device`) is still read and keeps its choices: `turn/small/chipev` is
`solve/2/turn/small/chipev/none/f32`, `payoffs` is `icm/none`, `exact` stands for exact bunching under both payoffs (as
format 2 meant it), `-lowmem` / `-compact` / `-16bit` are the storage, and `batch.device`'s `{"flop": "both"}` is
`report/2/flop/*` = workers; its observed real-solve samples are read under the new keys. A format-1 file (CPU and GPU
only) is not read: the first solve measures again, so auto never picks a mode the file did not measure.

**Flop solves of the realization rounds and the leaf-net labels** (2026-12-22): `theta tune` (default profile and up)
races a batch of 4 flops at the rounds' settings (2 % of the pot or 60 iterations) on the CPU workers and on the CPU
workers plus a GPU worker (what a GPU choice runs on both paths), for `realize/2/flop/<size>/chipev/none/f32+target=2`
and `label/2/flop/<size>/icm/none/f32+target=2` (`--thorough` also the other payoff of each). The class carries the
solve's target: a measurement at 2 % says nothing of labels solved to 0.05 %, which stay on the CPU until measured. A
GPU path must agree with the CPU on every hand within the CPU's own **one-step spread** (how far one more CPU iteration
moves the answer: GPU labels only where they are as precise as the CPU's) and within 2 % of the pot, with the check-down
EVs equal, and win by max(5 %, twice the noise). With a GPU choice, a realization round's flops run on the shared
worker queue (Metal or CubeCL); each round's report says what ran (`rounds[i].run`: `device`, `workers` with the flops
per worker). `THETA_DEVICE=gpu_only` runs every flop on the GPU and fails with the reason where it cannot. Rounds that
may run on the GPU are cached under their own key.

**The device: the fastest path on any machine** (2026-12-19, `results/tune_any_machine_2026-12-19/README.md`;
the "never slower" promise on any machine rests on it). Per class (street, size, chip EV / payoffs (ICM and bounties) /
exact bunching, storage f32 / `-lowmem` / `-compact` / `-16bit` (chip EV and payoffs), nodelocks; 3-way by street, decisions and payoff); `marginal` bunching follows the class without bunching, `theta tune` races every
path this build has: `cpu`; `gpu` (the kernel the engine routes the tree to: Metal's subtree kernel, else its
breadth-first one; elsewhere the CubeCL kernel on its runtime's device: CUDA, or the adapter wgpu picks on Linux and Windows,
`THETA_GPU_ADAPTER` to pick another; the kernel and device are part of the tuning file's fingerprint, so switching
`THETA_GPU_KERNEL` measures again); `both`
at the GPU's share 0.3 and 0.5. A software GPU (Mesa lavapipe / llvmpipe, a virtual machine's paravirtual
Metal device) is never measured and never chosen.
- **Time to the target**, not per iteration: each run is a whole `postflop_solve` to an exploitability target (0.3 %
  of the pot, 0.5 % with exact bunching or the quick profile, 1 % for the quick profile's turn), so tree building, the
  copies to and from the GPU and the checks count, and a path that needs more iterations pays for them. A path that
  does not reach the target within its cap cannot be chosen. Nodelocked classes time the solve after the lock; 3-way classes a
  `postflop_solve_multiway` of 50 iterations (a flop 20), its set-up in it. The warm-up builds the GPU's kernels: the first 3-way GPU solve of a
  program takes 1 to 2 s more on NVIDIA than what is timed.
- **Statistics**: a warm-up, then at least 3 runs per path, interleaved; medians; noise = half the runs' spread over
  the median. A path other than the CPU must agree with the CPU's answer and beat its median by `max(5 %, twice the
  larger noise)`; ties go to the CPU.
- **Memory**: a path whose estimate (the CPU's tree; the GPU's full tree at 1.5x, on a Mac `estimate.gpu`; both on one solve: 1.5x the full tree) is over what the calibration may use
  is not run and cannot be chosen; each path's estimate and the process's peak after it are in the file.
- **Classes not measured**: the choice of the nearest *smaller* measured class of the same street and feature (a
  smaller tree is harder for the GPU and both: a win there carries up; on a Mac only preflop and with exact bunching, as its GPU falls behind on big postflop trees), else the CPU or a stated default (above), and the note says so. With no tuning
  file at all (`THETA_TUNE=off`) Metal keeps its built-in rule (the GPU for exact bunching without nodelocks).
- **Fingerprint**: also the build's GPU features, the date its GPU kernels last changed speed (`gpu_kernels`), the GPU with its driver (`gpu_adapter`: the Metal device and macOS
  version; off macOS CubeCL's runtime and device), and the CPU's river walk this build runs by default (`cpu_walk`). A Mac's file from a
  build with CubeCL before 2026-12-24, which could hold the WGSL route's times, is measured again. Any change measures again; a solve that found the file stale says so
  in `run.device_note`.
- **Quiet machine**: the load other programs make (not the calibration's own, nor that of one that just ended) and (macOS) the thermal state are read before each class; measured busy or throttled,
  the file says `confidence: low` and every choice from it says so in `run.device_note`. For timings that matter, run
  `theta tune` on a quiet machine (here: under `scripts/bench.sh lock --quiet`).
- **Holdout** (default and thorough profiles): other spots of the measured classes, every path on each; `device_holdout`
  reports the regret of the table's choice (its median over the fastest path's, minus 1).
- **Order**: the devices have 10 minutes (quick 2, thorough 45); a class not started by then is listed as not measured. All that quick measures comes first, then the other
  exact turns, turns past 64 MB, preflop, the short rivers and turns, big tables' FGS, the 2-way flop, the report's GPU worker, the realization and label flops, and the
  holdout. An M3 Pro does not get through all of it: the default profile may end before the last of these, and on a slower machine before the flop.
  `theta tune --thorough` has the time, and the notes name it where the default profile ran and left a class out. What the file had of such classes stays.
- **Profiles**: quick (first use, about a minute: the river's chip EV, payoffs and exact bunching, the turn with exact
  bunching, a nodelocked river and turn, both with `marginal` bunching), default (some minutes: river and turn in every feature and storage, turns past 64 MB, nodelocks
  under chip EV and ICM, 3-way rivers and turns, a nodelocked 3-way turn; as far as its time goes, one 2-way flop, the batch device and the holdout), thorough (the full mode: also
  flops under ICM, with bunching, nodelocked and 3-way, 3-way rivers from 3,000 decisions, the CPU and the GPU together on turns, reports
  against a player model, and the rarer combinations). `theta tune --show` lists the classes this machine's file has no measurement for, and
  the ones no profile measures with the reason. Every file made before 2026-12-25 is measured again
  (`races` below). A file whose profiles measured fewer classes than this theta's (`device_plan`) stays valid: the first solve that meets a new class has
  the profile run again in the background. On Linux the medium 2-way turns of a quick or default file from before 2026-12-26 count as new: small ones were raced under that name. The text table shows each class's choice, its margin over the CPU, and every
  path's median and noise.

**How it measures.** Small representative workloads through the real operations: Monte Carlo push/fold (6 players,
10 bb, SB 0.5 / BB 1, ante 0.125 bb from every stack, "regular", chip EV), enumerated ICM and FGS (a 6- or 9-player
final table, BB 100 / SB 50, no ante), MTT ICM with 300-1000 players at other tables, theta-check's turn_srp and
river_srp (pot 1000, stack 2000, no ante) on every device path (above), Pio's
pio_cfr, a 3-way turn. Each candidate value is run after a warm-up, interleaved with the others and repeated (3 times,
5 with `--thorough`); the median wall time counts. A value is accepted only if its answers agree with the default's on
the same inputs (bit for bit for the deterministic parts; Monte Carlo frequencies within 3x the spread of two default
runs; the GPU within the GPU tests' bounds) and it is at least 3 % faster; otherwise the default stays. Knobs are
measured one after another with the values already chosen in force. Thread candidates on Apple silicon: every core,
the performance cores, and between (plus half the P cores and all but one with `--thorough`); elsewhere every core,
a half and three quarters. The calibration also measures one-thread speed against the M3 Pro the time estimates were
fitted on (`speeds`: `mc_estimate_scale`, `postflop_estimate_scale`); `estimate_only` of Monte Carlo `nash` and of
`postflop_solve` multiplies its time by them (`estimate.speed_scale`), so estimates follow the machine.

**Resource limits** (refactor phase 6). A calibration should not starve the machine's other work, and the quick
profile keeps to its time on a loaded machine. At the start it reads the 1-minute load average, the memory available
and theta's memory limit (`THETA_MEMORY_MB`, else half of what is available). **Busy** (other work keeps half the
cores or more busy; `THETA_TUNE_BUSY=1` / `0` forces it): the time limit is the profile's budget itself (15 s quick,
75 s default, 300 s thorough; 1.5x that when not busy), the quick profile repeats each candidate twice instead of 3
times and halves its Monte Carlo deals and turn iterations, and the one-thread speeds run once. In every case a knob
whose runs would pass the time limit (its warm-up time x candidates x repeats) is not started and keeps its default
(`note`: "not measured: it would take about ... s"); the first knob is always measured. A workload that needs more
memory than the calibration may use (the smaller of theta's memory limit and half of what is available) is skipped
the same way. `THETA_TUNE_THREADS=N` caps the thread counts a calibration tries at N (N itself is tried; the tuned
value is then at most N). What it found is in the file's `machine` {`cores`, `load_1m`, `load_1m_end`, `busy`,
`available_memory_mb`, `memory_limit_mb`, `calibration_memory_mb`, `time_limit_s`}; `theta tune --show` prints the
limits in force now (`limits`: threads, memory limit, available memory, load, busy, `tune_threads`). Measured on a
loaded M3 Pro (load ~19 on 11 cores): the quick profile took 17-18 s before and 10-13 s after
(`results/refactor_phase6_small_2026-12-17`). Times measured on a busy machine are noisy: run `theta tune` again when
it is quiet for the best values.

**The file.** `THETA_TUNING_FILE`, else `~/Library/Application Support/theta/tuning.json` (macOS),
`$XDG_CONFIG_HOME/theta/tuning.json` or `~/.config/theta/tuning.json` (Linux, BSD), `%APPDATA%\theta\tuning.json`
(Windows). JSON: `format`, `fingerprint` {`cpu`, `cores`, `performance_cores`, `memory_gb`, `os`, `arch`,
`theta_version` (crate version and release number), `knobs` (a hash of the knob names), `races` (how the races are run: 2 since 2026-12-25,
every run from nothing; before, the CPU's repeats of a 2-way postflop spot started from its last answer and the GPU's did not, so the CPU was chosen
where the GPU was faster), and, recorded but not
compared, `gpu`, `build` (the executable that tuned; theta, theta-website and theta-upi share the file), `gpu_path`},
`tuned_at` (Unix seconds), `profile`, `seconds`, `knobs` {name: {`value`, `default`, `workload`, `repeats`,
`speedup`, `candidates` {value: {`median_ms`, `runs_ms`, `agrees`}}}}, `speeds`, `machine` (above), `excluded`. A file that is not JSON,
has another `format`, or whose compared fingerprint differs (another machine, another theta version, a theta with
other knobs) is ignored and measured again.

**First use.** Before the first solve (`nash`, `subtree_from`, `postflop_solve`, `postflop_solve_multiway`,
`postflop_report`, `postflop_study`, `review_hands`, `hand_histories`, `line_stats`, `bunching`; not `estimate_only`,
not a cache hit) with no valid file, theta runs the quick profile (~10-15 s on an M3 Pro), saves the file, then does
the requested work. It says so first: a line on stderr ("first run on this machine: measuring speed settings (~15 s,
saved to ...)...") and, for API, MCP and GUI jobs, a progress event `{"phase": "tuning", "status": ...}`. If the
measurement fails or the job is cancelled, nothing is written, the call runs on the built-in defaults, and the next
solve tries again. A lock file beside it (`tuning.json.lock`) keeps two theta processes from measuring at once: the
second waits up to a minute for the file, else runs on the defaults (a lock older than 10 minutes is taken over). The
quick profile measures the main thread counts and the river GPU classes; run `theta tune` (or `--thorough`) once for
the rest. `THETA_TUNE=off` skips the measurement and ignores the file (built-in defaults; `cargo test` sets it in
`.cargo/config.toml`); `theta --no-tune ...` skips the measurement for that run but uses a valid file.

### Fast mode and Default mode

Two study modes (specified 2026-12-17): **Default** for exact answers at home, **Fast** for answers within a
tournament break. The mode is an argument of `postflop_solve` and `nash` (`"mode": "fast" | "default"`, default "default"),
a CLI flag (`theta postflop solve --mode fast`, `theta nash --mode fast`) and an app setting (Settings → Study mode,
or the Fast / Default switch in the postflop spot form; remembered on the device). Code: `crates/theta-study/src/mode.rs`
(what a mode means), `crates/theta-api/src/mode.rs` (the cache side). Measurements and the reasons for each number:
[results/break_mode_2026-12-17](../results/break_mode_2026-12-17/README.md).

- **Default** is the solve as without a mode: the same arguments give the same answer, bit for bit, and the solve cache
  answers both from one entry. The result only gains `mode` and `accuracy` (below). Its accuracy target, when the call
  gives none: **0.05 % of the pot on a flop**, 0.5 % on a turn or a river (`mode::default_accuracy_pct`; the flop's
  was 0.5 until 2026-12-20, when we decided on more accuracy: results/flop_target_2026-12-20). The app's postflop
  form leaves "% of pot" blank for the same default (the placeholder shows it for the board).
- **Fast, postflop:** stops when exploitability is at most **1.5 % of the pot** (the spec: about 1-2 %), or after
  **60 seconds** (`time_limit`) with the accuracy it reached. When theta's estimate says the tree would not reach the
  target within a third of that time (the estimate is about 2x optimistic at 1-2 %), it solves a **simpler tree**:
  first at most two bet sizes per street, one raise size and 3 bets + raises per street; then one size on the turn
  and river; then one size everywhere (the middle size; an all-in is kept). The flop's sizes go last. The result's
  `run.simplified` says what changed ("turn bet 66 (was 33,66,100)"). An explicit `accuracy` or `time_limit` wins
  over the mode's.
- **Fast, preflop (`nash`):** the enumerated engine runs **150 iterations** instead of 300, Monte Carlo **250,000
  deals** instead of going on until the hand has settled, unless `iterations` is given. The equity model (ICM, MTT ICM, FGS depth, bounties)
  is never changed: the mode changes how far the solver runs, not the question. Fictitious play does not converge
  evenly: measured 1.6 % of the pot on an 8-max MTT ICM spot (0.33 % at 300), 0.45 % on 6-max 25bb chip EV.
- **The accuracy is always shown.** Every mode call returns `"mode"` and `"accuracy": {exploitability_pct, worst_gain, target_pct,
  accuracy_of, reached (by the gain it names), stopped_by (target / time / iterations / cancelled / recovered), simplified, text, exact_available,
  default_from_cache}` (and `unstable: true` when the spike guard flagged the solve),
  and the text answer starts with it: `Fast mode: accurate to 1.4% of the pot on average (weaker side: BB, 1.5%)`, and where the solve ended above its target
  `(iteration limit reached before the target 0.5 % for each player)`. Postflop it is the solve's
  exploitability as a share of the pot (under ICM, of what the pot is worth). Preflop it is the largest gain a
  player has from deviating, as a share of what the pot before the first action is worth to him (`pot_swings` of the answer, by seat: chips; under a
  tournament model his equity with the pot won, less the average with it won by another; null where it is worth nothing to him, and then he has no
  share; with FGS and continuation the pot is valued by plain ICM while the gains are in the model's own values, a few per cent apart in the
  spot measured: FGS of depth 1, three players); of a sampled hand it is an estimate from
  new deals, all players together, of the blinds and antes at the table's average value of a chip (docs/reference/quality.md).
- **Exact:** the same call in Default mode. On the handle of a Fast postflop solve that kept the full tree, theta
  continues that solve instead of starting again: the iterations and the points where exploitability is measured are
  the ones a Default solve from scratch goes through, so the answer is the same as Default's, sooner (`run.continued_from`;
  checked in `crates/theta-api/tests/fast_mode.rs`). After a simplified tree, a lock, the GPU or Pio's algorithms it
  solves anew.
- **Edited spots start from the last answer** (head start, after GTOpen 1.62; results/warm_resolve_2026-12-22): a
  `postflop_solve` under the handle of an open, solved spot that differs only in stacks or bet sizes starts from that
  spot's regrets, matched by action (fold, check and call alike, all-in with all-in, a bet with the nearest old size),
  scaled by the pot, with no average strategy and DCFR's clock at 20. Only where it was measured: the same board and
  ranges, a stack-to-pot ratio from 2/3 to 2 times the old one, chip EV (not ICM or other payoffs), bunching off or `marginal` with the same folded players on both,
  theta's default DCFR in f32 storage, no nodelock on the old spot, on the CPU. It is still solved to the same target,
  measured on the new tree, so only the time changes (1.4-2x fewer iterations on 8 chip-EV turns; under ICM no
  reliable gain, so refused). `run.head_start` says what was carried, or why not (`refused`); `THETA_HEAD_START=0`
  turns it off.
- **A Fast question already solved in Default mode** (a fast pack below, or any earlier Default solve still in the cache)
  is answered by that exact answer at once: `"cached": true, "mode": "default", "accuracy.default_from_cache": true`.
- **Determinism:** a Fast solve that stops on the clock depends on the machine's speed (`stopped_by: "time"`); one
  that stops at the target is repeatable like any solve.

    theta postflop solve --board Ks7d2c --pot 6.1 --stack 37.7 --oop "..." --ip "..." --mode fast
    theta nash --stacks 3000,2500,2000,4000,1500,3500,2200,1800 --blinds 100,50,100 --ante-type regular --mode fast ...
    theta --json call postflop_solve '{"board":"Ks7d2c", ..., "mode":"fast"}'

### Fast packs

A fast pack is a list of spots solved ahead of time, overnight, in Default mode into the solve cache, so that during a
break the same questions answer at once (in Fast mode too). Operation `fast_pack` (CLI `theta fast-pack`; the app's
Postflop page → Packs…):

    theta fast-pack list                   # the built-in packs, how many spots are ready
    theta fast-pack show mtt-40bb          # every spot: label, operation, its arguments, ready or not
    theta fast-pack run mtt-40bb --progress   # solve the spots not ready yet (exactly; a job in the app)
    theta fast-pack status my-pack.json    # a pack of your own (a .json file)
    theta fast-pack clear mtt-40bb         # remove its answers from the cache

- **Built in: `mtt-40bb`.** GTO Wizard's 40bb library ranges (MTTGeneral 8-max ChipEV; `fixtures/gtow`): BTN opens to
  2.3bb and BB calls (SRP: pot 6.1bb, 37.7bb behind) or 3-bets to 9.2bb and BTN calls (3-bet pot: pot 19.9bb, 30.8bb
  behind), each on theta's 12-flop subset (`flopsets`, texture-weighted) with the app's "Single-raised pot" and
  "3-bet pot" sizes; and 8-max push/fold at 10 and 15bb (chip EV). **Ante:** postflop GTO Wizard's library structure,
  0.125bb from every player out of a 40.125bb stack (1bb in the pot); push/fold a 1bb BB ante, blind first, from the
  stack. Measured on an M3 Pro: 26 spots in 8 minutes (SRP flops 17-76 s each), 4.3 GB on disk; a Fast question
  about a ready spot then answers in about 3 s (reopening the tree).
- **The SRP's BB range has no pocket pair, by design.** In GTO Wizard's 40bb library the BB never just calls a pair
  over the BTN's 2.3bb open: 22, 33, 77 and 88 jam 100% of the time, 44, 55 and 66 jam or 3-bet to 9.2bb, 99 and up
  3-bet (the pack has no BB-jam pot). Every pack range is checked against the library by hand name, and the SRP ranges
  against the ranges at the flop roots of GTO Wizard's own postflop library (`results/pack_ranges_fix_2026-12-17`,
  `snake results/pack_ranges_fix_2026-12-17/check_pack.sn`; theta-study's
  `builtin_pack_ranges_are_the_gtow_library_by_hand_name`).
- **Your own pack:** JSON `{"name", "title", "description", "ante", "items": [{"label", "operation": "postflop_solve" |
  "nash", "args": {...}, "boards": [...] | "flops": N}]}`; `boards` or `flops` (theta's N-flop subset) make one call per
  board. The generator of the built-in pack is `results/break_mode_2026-12-17/make_pack.sn`.
- **Same question:** the cache answers a spot asked with the same arguments (spaces in ranges do not matter). The app's
  Open button fills the spot form with a pack spot exactly; `show` lists every spot's arguments for the CLI and agents.
- **Pinned, smaller, and per build:** a pack's answers are pinned in the cache (`cache_pin`): the cache's size limit
  never evicts them and does not count them (`theta cache stats` lists them under `pinned`). Their trees are kept with
  16-bit strategies (`save_precision: "strategy16"`, about a quarter of the exact save: 0.5 GB instead of 1.8 GB for a
  40bb SRP flop; reopened, EVs within about 1e-4bb of the exact solve). Like every cache entry they are misses after
  theta is rebuilt or updated: run the pack again after an update (`status` says how many spots are ready).
  Answers the cache already had are pinned too (one another pack keeps stays that pack's). A spot whose answer cannot be
  kept (the cache is off, `cache: false`, `load` or an export in its arguments, a full disk) is listed under `failed` with the reason.

### Solve cache

A `save` over a file marked read-only is refused, before anything is solved, whether the answer is new or from the cache.

A question solved once is answered from disk the next time, instantly: `nash` (enumerated and Monte Carlo),
`postflop_solve`, `postflop_solve_multiway` and `postflop_report`, through any front end (CLI `theta call`, HTTP, MCP,
GUI). A hit returns the stored result with `"cached": true` and `"cache": {"key", "solved_at" (Unix seconds),
"solve_seconds" (the original solve time), "version", "provenance"}`; the text starts with "(cached: solved
... ago in ... s)".

    theta call nash @spot.json          # solves (e.g. 190 s) and stores
    theta call nash @spot.json          # answers from the cache in well under a second
    theta call nash '{..., "cache": false}'   # solves again (and replaces the entry)
    theta cache stats                   # entries, MB used of the limit, the directory
    theta cache clear                   # empty it

- **Same question** = the same operation with the same arguments after normalising: key order, defaults (an argument
  left out = its default written out), `20` = `20.0`, spaces in ranges. Arguments that cannot change the result are
  not part of it: `threads`, `progress`, `memory_mb` / `memory_limit_mb`, `estimate_limit`, `refresh`, `handle`,
  the `save` path. theta's version and the program build (a rebuilt `theta` starts a fresh cache) are, and so is `THETA_DEVICE` where the answer depends on it: the call names no `device`, or it is a `nash` hand with
  realization, whose flops follow the variable alone (`postflop_solve_multiway` reads only its argument). Until 2026-12-24
  `THETA_DEVICE=gpu_only` could be answered by an earlier CPU solve; the files of the realization rounds are kept apart
  for it too.
- **Files named in the arguments** (`runout_bets: {"file"}`, `{"gtow": {"file"}}` ranges, `bunching`'s `from_gtow` and
  `from_preflop`, and a report's `spot` with any of these) count by what they hold: the file is read once, its content
  is part of the question, and that same read is what is solved and saved. So an edited file is a new question, and a
  saved spot keeps the ranges it was solved with (until 2026-12-21 the cache looked at the file's name only and could
  answer an edited file from before the edit).
- **Solved trees.** `postflop_solve` keeps its tree in the cache (theta's `.theta` save): a hit opens it again as a
  session, under the call's `handle` or a new one, so `postflop_node`, `postflop_lock` and `postflop_save` work as after
  a solve. With `save` (a `.theta` path, or `.hrcz` / `.theta` for `nash`, `.theta` for multiway) the saved file is
  kept too, and a later hit writes a copy to the call's `save` path (`saved.from_cache: true`); a call that saves but
  whose entry has no file solves again.
- **Monte Carlo** results are noisy, so the seed is part of the question (`seed`, default 1, as the solver uses): the
  cache answers only the same number of deals from the same seed. With `threads: 1` the stored result is exactly what
  a new run gives; with more threads it is an equivalent run of that seed (another run differs by sampling noise
  only). `cache.provenance` says which: `{seed, deals, runouts, threads, repeatable}`. For a fresh sample change the
  `seed` or pass `cache: false`; benchmarks that time repeated runs must do so too.
- **The two stop rules share answers** (`accuracy_of`): one kept by `"largest gain"` that reached the accuracy also answers the same call by `"mean gain"`; the other way round only where the larger gain
  happened to be within the accuracy too (in a report: on every flop). The answer says the rule asked for, which it meets. A solve that ran to its limit answers its own rule only, and a
  call with `save` solves, so that its file says how its solve stopped. (The open spot of a served answer, saved later with `postflop_save`, names the rule asked for.)
- **Spot fingerprint** (`spot_fingerprint`): the spot a solving call's arguments describe, as 16 hex digits, normalised
  as the cache key is but without what only sets the solving or the output (accuracy, `accuracy_of`, iterations, `mode`, seed,
  algorithm, threads, files, detail). A front end keeps the fingerprint of the arguments it solved with and asks again
  after each edit of its form; with `result` (that fingerprint) the answer says `stale: true` when the form's spot is
  no longer the result's. The app's Preflop and Postflop pages mark such a result ("The spot in the form has changed
  since this solve", the page's `data-stale`), 2026-12-17.

      theta --json call spot_fingerprint '{"operation":"postflop_solve","args":{"board":"Ks7d2c","pot":6.1,"stack":37.7,"oop_range":"AA","ip_range":"KK"}}'
      theta --json call spot_fingerprint '{"operation":"nash","args":{...},"result":"0e6bb2dbe590d33f"}'   # {"fingerprint", "stale"}

- **Not cached:** `cache: false`, `estimate_only`, `nash` with `save_viewer`, `export`, `json_export` or `pio_export`
  (files the cache does not keep), errors, and runs stopped before their end (a cancelled job). `postflop_report` with `refresh: true` solves again.
- **Where and how much:** `THETA_CACHE_DIR`, else `~/Library/Caches/theta` (macOS), `$XDG_CACHE_HOME/theta` or
  `~/.cache/theta` (Linux), `%LOCALAPPDATA%\theta\cache` (Windows). `THETA_CACHE_MB` (default 2048), and never more than a tenth of
  the free disk space (free + what the cache holds; `theta cache stats` shows both): after each store the least
  recently used entries go until the cache fits (a hit counts as a use). `THETA_CACHE=off` turns it off
  (`cargo test` does, in `.cargo/config.toml`). An entry that cannot be read or comes from another version or build
  is ignored and removed. Code: `crates/theta-api/src/cache.rs`.
- **Preflop tables (a separate cache in the same directory).** The three-way all-in table (85 MB) and FGS's range
  table (92 MB) are decoded once into `tables/` in that directory (`3wh-theta.tmap`, `fgs3-*.tmap`,
  177 MB) and then memory-mapped read-only: every theta process running preflop solves at
  the same time shares one copy in RAM, and a start with the files present maps them instead of decoding (about
  0.25 s saved per process). The first run after an install or a data change builds them; a file that is stale
  (other data, another format) or damaged (checksum) is rebuilt by the next process that needs it. `THETA_TABLE_CACHE=off`
  keeps the tables in each process's own memory as before; `THETA_TABLE_CACHE_DIR` puts the files elsewhere. The
  solve cache's limit, `theta cache stats` and `theta cache clear` do not count or remove them; deleting the folder is
  safe at any time. The numbers are the same bits either way. Code: `crates/theta-preflop/src/native/mapped.rs`;
  details in [the solver reference](reference/solver.md#preflop-tables-shared-between-processes).

### Quality suite: solver-quality regressions (2026-12-22)

52 fixed spots solved through the API, each to its own target, in a fresh process each (`crates/theta-api/examples/quality_suite/`;
the spots are `spots.json`, generated by `gen_spots.sn` beside it): 2 players to the flop in single-raised pots (BTN vs BB and
CO vs BTN at 100bb, BTN vs BB at 40bb, a raked cash pot, a bunching pot) and 3-bet pots, turns, rivers, 3 players to the flop,
ICM (a 9-handed final table on a real payout ladder, 3 left, an MTT bubble with the whole field), nodelocked spots (a frequency
nodelock and strategy nodelocks, the whole hand solved again) and preflop (push/fold chip EV, ICM and FGS, a raise tree). Each
records exploitability (% of the pot; preflop and 3 players: the largest player's gain), iterations, solve time, peak memory
and fingerprints (game values, the first decision's frequencies). Postflop spots use 1bb = 10 chips and no ante; preflop spots
say their ante in `about` (BB ante 1bb first, from the stack, where there is one).

    cargo build --release -p theta-api --example quality_suite
    target/release/examples/quality_suite list
    target/release/examples/quality_suite run OUT [--group srp100|3bp|srp40|turn|river|icm|3way|nodelock|preflop] [--only a,b] [--reps 3]
    scripts/bench.sh lock --quiet -- target/release/examples/quality_suite run OUT --reps 3     # timings that count
    target/release/examples/quality_suite compare results/quality_suite/baseline-macos-aarch64.json OUT

`compare` exits 1 and names the reason when a spot's exploitability rises beyond the noise (`ACCURACY`), it needs more
iterations than the baseline plus one check interval (`CONVERGENCE`), a fingerprint number moves (`ANSWER`), its median solve
time rises past the baseline's noise band (`SPEED`: three times the spread of the baseline's repeats, at least 5 %; judged
only when both runs were timed quiet under `bench.sh lock --quiet`, on the same platform), its peak memory rises (`MEMORY`), or
it fails. A baseline from another processor is compared with wider tolerances (floating-point sums differ in the last bits).
Settings are fixed (4 threads, no solve cache, no tuning), so the answers do not depend on the machine. The public CI runs the
suite nightly on Linux x86_64 (`.github/workflows/quality.yml`; timings there are reported, never judged); a deliberate change
of an answer is a new baseline (`quality_suite baseline OUT results/quality_suite/baseline-<os>-<arch>.json`, committed with the
reason). Results and the first baseline: `results/quality_suite_2026-12-22/`.

## 16. Versions and updates

    theta version                    # the version this program was built from
    theta update check               # check for a newer release; `theta update --help` to install it

Releases are published from the public repository; an installed copy updates itself with `git pull` and a rebuild.
Reference: [updates](reference/updates.md).

## 17. Troubleshooting

| Message | Fix |
|---|---|
| `3wh.tdat or 3wh.dat not found (looked in ...)` | only in a slim build (`--no-default-features`): set `THETA_DATA_DIR` to `crates/theta-preflop/data` of your checkout. Normal builds carry the data inside the program |
| `invalid arguments: missing field ...` | check the operation in [operations.md](operations.md) |
| `unknown operation` | `theta ops` lists the names |
| a decision path is in `selection.missing` | use the action labels exactly as a result prints them |
| results differ slightly between runs | Monte Carlo noise; use `threads: 1` and a `seed` to repeat a run exactly |
| `run.device` is `cpu` although you asked for `"device": "gpu"` (`run.device_note`: built without the GPU, or no GPU adapter) | run `scripts/setup.sh` (Windows: `scripts\setup.ps1`): it builds with the GPU feature, installs the GPU's Vulkan driver of the running driver's version (Linux), looks for Vulkan 1.2 (Windows: it comes with the graphics driver), and its summary says what is still missing (docs/PLATFORMS.md, "Setup") |
| a result comes back instantly with `cached: true` | the solve cache (section 15) answered; `cache: false` or another `seed` to solve again |

Differences from HRC and known gaps: [hrc-differences.md](reference/hrc-differences.md).

## 18. Play vs theta

Play heads-up no-limit hold'em against theta, for study and sparring (no site connectors, no live assistance).

    theta play --ante none                       # 100bb, no ante, theta thinks up to 10 s per decision
    theta play --stack 40 --ante live --time-ms 6000 --seed 7
    theta play --ante online                     # 0.125bb from each player (0.25bb dead)
    theta play --stack 60 --ante-bb 0.2 --ante-type bb --ante-mode on_top   # a custom ante (BB ante, blind first)
    theta play --resume p1a2b3c4d5e6             # continue a stored session
    theta play --structure turbo                 # a heads-up tournament (below)

Moves at the prompt: `f` fold, `x` check, `c` call, `b 7.5` bet or raise *to* 7.5bb (the street total), `a` all-in,
`d` deal the next hand, `r [hand]` review a hand, `s` session stats, `q` quit. In the GUI: the **Play** tab (`G`).

- **Settings** (`play_new`): `stack_bb` (10-200, every hand starts with it; the big blind is 200 chips), `ante`
  presets, always from the stack: `none` (blinds 0.5/1bb, pot 1.5bb), `online` (0.125bb from each player, pot
  1.75bb), `live` (a 1bb big-blind ante that the big blind posts after its blind, so it moves with the big blind
  every hand; pot 2.5bb; a big blind too short for both posts the blind first and the ante from what is left), or
  `custom` with `ante_bb`, `ante_type` (`regular`, `bb` = BB ante blind first, also `bb_blind_first`;
  `bb_ante_first` = ante before the blind) and `ante_mode` (`from_stack`, `on_top`). The table, the review and the hand log state the ante
  setting; the starting pot is shown every hand. Chip EV (heads-up ICM gives the same strategy). `time_ms`
  (theta's budget per decision, default 10000, at most 10000) or `iterations` (fixed solver work: reproducible
  games), `seed` (the same seed deals the same cards), `first_button`, `duplicate` (each deck twice, cards
  swapped).
- **theta's play**: preflop, a strategy solved for that stack and ante (once, about a second, then cached per ante
  setting and stack in `<play dir>/preflop-*.json`); a raise size it does not know is mapped to its nearest. After the
  flop it solves each street when it starts, and again when you bet a size its tree does not have, with both players'
  ranges updated along the hand: the flop depth-limited (turn and river valued by equity), the turn and river exactly.
  It then samples its mixed strategy.
- **Operations**: `play_new` (settings; returns the table and `session`), `play_act` (`action`: fold, check, call,
  bet / raise with `to` in chips or `to_bb`, allin, or deal for the next hand; theta answers until it is your turn),
  `play_state`, `play_review` (with `hand`: each of your decisions with theta's frequency and EV of every action for
  your combo, your EV loss and a verdict, the range grid, the PokerStars hand history; without: bb/100 with a 95%
  interval, all-in-adjusted EV, total EV loss, biggest mistakes, theta's thinking times), `play_end` (`delete` removes
  the file), `play_structures` (the tournament presets with every level's blinds, for a setup form). The table's
  `hand` carries `blinds` in the compact form (`100/200(200)` BB ante, `100(25)/200(25)` an ante from everyone,
  `100/200` none) and `big_blind` in chips (for amounts in chips).
- **Reviews only against settled solves** (2026-12-18): every postflop solve runs the settled-root check (as
  `postflop_report`, "Settled-root check" in §9): at its target it stops only once the street's first decisions have
  stopped moving, else it keeps solving up to theta's thinking time (or `iterations`). A decision reviewed against a
  solve that had not settled is shown with `settled: false`, verdict `unsettled` and no EV loss (`movement_pp`: how
  much the solve's first decisions still moved), and is left out of the EV loss and the biggest mistakes;
  `stats.unsettled_decisions` counts them. Short thinking times on a busy machine, or a few fixed `iterations`
  (under 100), leave most postflop decisions unsettled. Preflop decisions (the blueprint) are always graded.
- **Sessions**: stored as JSON in `THETA_PLAY_DIR` (default `play/sessions` in the cache directory), or passed whole
  (`stateless: true` on `play_new`, then `state` on each call) so a server keeps nothing.

    theta --json call play_new '{"stack_bb": 50, "ante": "online", "seed": 1}'
    theta --json call play_act '{"session": "p…", "action": "raise", "to_bb": 2.5}'
    theta --json call play_review '{"session": "p…", "hand": 1}'

**Tournament mode** (a heads-up freezeout, chip EV): stacks carry over, blinds and antes rise by level, the match ends
when a player is out.

    theta play --structure turbo                 # HU SNG turbo: 1,500 chips, 5-minute levels
    theta play --structure hyper --level-hands 10   # hyper blinds, a level every 10 hands
    theta play --structure live                  # 20,000 chips, BB ante, 20-minute levels
    theta play --structure levels.csv --starting-stack 3000 --level-minutes 8   # your own levels
    theta --json call play_new '{"tournament": {"preset": "turbo", "count_thinking": false}}'
    theta --json call play_structures '{}'      # the presets and their levels, blinds as 100/200(200)

- `tournament`: `preset` (turbo, hyper, live), `starting_stack` (chips, at most 32,767), `levels`
  `[{sb, bb, ante, ante_type: none|regular|bb|bb_ante_first}]` (`bb`: BB ante, blind first) or `csv`
  ("sb,bb,ante,ante_type" lines), `level_minutes` or
  `level_hands`, `count_thinking` (theta's thinking counts toward the level clock; default true). In the GUI: Mode
  "Match", a structure in one click (HU turbo, HU hyper, Live (BB ante), Custom), blinds up by time, by hands or
  fixed, your own levels typed as `100/200(200)`, "Import CSV or JSON", "Save as my structure" (GUI.md, Play).
- `play_act` `pause` / `resume` stop and restart the level clock (terminal `p` / `u`, GUI `P`). The table shows the
  level, blinds and ante (`tournament.blinds`, and `next_blinds` for the next level, null at the last), the time
  (`ms_to_next_level` of `level_length_ms`) or hands to the next level, both stacks in chips and bb; hand histories carry the
  level; `stats.tournament` has the results by level and by effective stack, with all-in-adjusted results.
- theta's preflop uses a strategy solved per effective stack (every bb under 25bb, coarser above) and ante, cached.

**Safe re-solving** (`resolve`): when you bet or raise a size theta's solve does not have on the flop or river, theta
re-solves what follows with the resolve gadget, so the new size gains you nothing over the sizes it knew
(`resolve: "refined"` adds a refinement, `"unsafe"` re-solves the street with your size added, as the turn does).

Reference: [play.md](reference/play.md) (rules, theta's policy, safe re-solving, tournament mode, review grading, latency and results).

## 19. Player models

A player model is a saved opponent: preflop frequencies by position and spot, and postflop tendencies by street.
Every number carries its evidence: **measured** (counted in hand histories, with the sample size `n`), **estimated**
(typed in, a preset, or worked out from other numbers), or **equilibrium** (no number: the seat plays theta's
equilibrium there). Study only: no HUD, overlays or site connectors. After GTOpen's player models (ideas only). Paused since January 2027: player models have known faults, and the app hides them for now.

**Manage models** (`model_list`, `model_get`, `model_save`, `model_copy`, `model_delete`; the GUI's Models page, `O`).
Profiles are JSON files in the models folder (`THETA_MODELS_DIR`, else `models/` in theta's user data dir:
`~/Library/Application Support/theta/models` on macOS). Four presets are built in and read-only: `station`, `nit`,
`maniac`, `reg` (estimated, typical values).

    theta models list
    theta models show nit
    theta models copy nit "my nit"                    # copy a preset to edit it
    theta models save villain1 villain1.json --overwrite
    theta models delete "my nit"
    theta --json call model_save '{"name": "villain1", "profile": {"preflop": {"BTN": {"rfi": {"raise": 0.55, "call": 0.05}}}, "postflop": {"any": {"cbet": 0.8, "fold_to_bet": 0.3, "bet_size_pct": 66}}}}'

**From VAULT** (`model_from_vault`): one player, or the population (every opponent), optionally by site, format,
tournament type, table size, stack depth and date. VAULT's database is opened read-only (sqlite3 `mode=ro`,
`query_only`), never written. Spots seen fewer than `min_n` times (default 20) are left out.

    theta models vault --save "acr pop" --site acr --format mtt
    theta models vault --player SomeName --save "SomeName" --min-n 10
    theta --json call model_from_vault '{"tour_type": "PKO", "min_bb": 15, "max_bb": 40, "save": "pko 15-40"}'

**Raise corrections** (profile version 2, after GTOpen's measured raise corrections). A VAULT model also counts, for
every spot facing a raise, how the answer changes with the raiser's position, the raise size (as % of the effective
stack) and the effective stack, and, for a model of the hero, with the hand group. When the model plays a seat facing a
raise, the most specific measured cell corrects its numbers; the node says "Corrected for this raise" with the cell's
`n`, or `fallback` when no cell fits. `--no-corrections` (`corrections: false`) leaves them out; models without them
play exactly as before.

    theta models vault --save "pop" --format mtt                  # corrections included
    theta models vault --player <hero name> --save "me"           # + hand groups (the hero's cards are always known)

**Models on seats before the flop** (`nash` `models`, enumerated engine; the Preflop page's Player models section).
A first solve without models ranks the hands; each modelled seat's decisions then take the model's frequencies,
filled by least EV loss; decisions the model has nothing for play the equilibrium. Without `trust` the models are
locked and everyone else adapts (the maximal exploit). Seats by name as in the result's `seats` (older names too: UTG, BU) or index.

    theta --json call nash '{"stacks": [20, 20], "big_blind": 1, "small_blind": 0.5, "ante": 1, "ante_type": "bb_blind_first", "equity": {"model": "chip_ev"}, "tree": {"type": "simple", "preflop_sizes": ["2.5bb", "all-in"], "allowed_flats_per_raise": [1, 1, 0]}, "models": {"seats": {"SB": "nit"}, "hero": "BB"}}'

The example: heads-up 20bb, BB ante 1bb posted by the big blind after the blind, from the stack. The result's
`models` says, per decision of a modelled seat, the spot, the model's numbers with their evidence, what the seat
plays and what the equilibrium played.

**Trust the read before the flop** (`models.trust`, `preflop_trust`): each modelled seat plays its model with
probability `trust` and adapts freely otherwise; the hero solves against both (restricted Nash response). 1 is the
locked solve, 0 the equilibrium. `preflop_trust` sweeps the levels 1, .9, .8, .7, .5, .25, 0 and reports the hero's EV
against the reads, against the mixture, against adapting seats, and (heads-up, chip EV) the worst case.

    theta --json call nash '{..., "models": {"seats": {"SB": "nit"}, "hero": "BB", "trust": 0.5}}'
    theta --json call preflop_trust '{"hand": {..., "models": {"seats": {"SB": "nit"}, "hero": "BB"}}, "sweep": true}'

**Play as model after the flop** (`postflop_play_as_model`; Postflop page, Play as model box). A model's postflop
tendencies are locked onto every decision of one player of a solved spot (theta's kernel), fitted from the solved
strategy (on all cores: each deal's subtree in parallel, the same locks as one thread's walk), and the spot is solved again (`accuracy` and `max_iterations` default the spot's own, at least 2000 iterations on a flop, 1200 on a turn or a
river). Where the model (with the user's own nodelocks) fixes every decision of that player, the other player's
answer is his exact best response, written in one walk over all cores (`run.exact_best_response: true`, no
iterations; his EV is then the best-response value; results/model_lock_br_2026-12-22); where it leaves a decision
free, or a read is trusted, the spot is solved again (`exact_best_response_refused` says why) with the other player's
regrets restarted from nothing (GTOpen's cold-hero restart, `run.cold_restart: true`; each `postflop_trust` level below 1
too; fewer iterations and a hero EV nearer the answer, results/cold_hero_2026-12-22). A re-solve stopped before its
accuracy (cancelled or out of iterations) says so in `run.cold_restart_warning`: the hero's strategy is then a partial
re-solve; `postflop_resolve` goes on. The model is the first
chip in the locks list; a click on it opens trust the read, and `postflop_trust` takes it as the read. `off: true`
removes it.

    theta --json call postflop_play_as_model '{"handle": "pf1", "model": "station", "player": "ip", "aggressor": "ip"}'
    theta --json call postflop_trust '{"handle": "pf1", "sweep": true}'
    theta --json call postflop_play_as_model '{"handle": "pf1", "off": true}'

**Reports against a player model** (`postflop_report` `villain_model`): every flop is solved with the model on one
player, optionally with trust. With `device` `both` the flops are shared between the CPU and the GPU like any report's
(since 2026-12-24): both solves of a flop run on its worker's device, and the memory check counts the model's locks
(`run_device.memory.model_locks_mb`); the CPU worker's flops stay on the CPU, also where auto would pick the GPU. Each row's `villain_model.solved_again` says where the answer to the model ran
(`device`, `iterations`, `exploitability_pct`, `note`); where the model fixes every decision of its player
(`exact_best_response: true`) that answer is one walk on the CPU, whichever device solved the flop. Not shared: `trust`
below 1 (no GPU kernel runs a partly trusted read). `auto` shares these reports only where `theta tune --thorough` measured that faster (`batch.device`,
`flop+locked`); a plain report's measurement does not count for them, and `run_device.why` says when it is missing.
The model is fitted to the solved strategy, so these reports want a storage that keeps the average strategy: the automatic one is
`f32`, else `compact_avg`, else `compact` (never 16-bit, which takes no nodelocks), the first that fits the memory limit with the
model's nodelocks counted (`estimate.memory_parts.model_locks`; for a trusted read the free player's own rows too). A report that does
not fit with them is refused before anything is solved, as are `"storage": "16bit"`, `trust` below 1 where f32 does not fit (that read
needs f32 rows), Pio's algorithms and an unknown `player` or `aggressor`. `compact_avg` gives the model f32 gives, to what two f32
algorithms differ by; it runs on the CPU only: with `device` `gpu` the flop is solved there and the row's `device_note` says so, and
`both` leaves every flop to the CPU worker (`run_device.why`). `compact` keeps the last strategy instead of the average (as
`low_memory` does): the model bets as often, but other hands and sizes. `storage_note`, and `villain_model.fitted_to` in the row, say
so. Every row names its `storage`, the report counts them in `flops_by_storage` (measured: results/report_model_fit_2026-12-24).

**Which hands make up the numbers.** A player who folds too much folds the hands that lose least by it first, combo by combo, so blockers
count (`fit: "folds"`, since 2026-12-28); bets and raises change by one factor for every hand. `fit: "scale"` in `villain_model` or
`postflop_play_as_model` does that to the folds too, as all reports before that date did; `"ev"` puts bets on the EV as well. The farther
a told rate is from the solve's own, the rougher the numbers. Details: docs/reference/models.md.

**Give the model a `bet_size_pct`.** A model that says how often a player bets but not how big takes the sizes from the solve, scaled up. A
size the solve takes 0.05 % of the time is solver noise, and scaled up it can decide the EV (deep, an all-in of ten times the pot).
`size_warning` in the report, in the row's `villain_model` and in `postflop_play_as_model`'s `model` says where: the decision, how often
the solve and the model take the size, and the number to give (`bet_size_pct`, or `raise_size_pct` for raises); the figures are in
`model.sizes_from_noise`. It is given where sizes taken under 3 % of the time put 5 % of the pot in at a decision of the spot's first
street, or 50 % on the later streets together. The fit is not changed by it. Deep, a size
is not a full cure: which hands bet is scaled up from the solve too (60bb behind, two solves still 8.6 % of the pot apart with a size, 16 % without).

    theta --json call postflop_report '{"spot": {...}, "flops": "quick", "villain_model": {"model": "station", "player": "ip", "aggressor": "ip"}}'

Reference: [models.md](reference/models.md) (the profile format, spots and tendencies, the fits, the trust engine,
VAULT, limits).


## 20. Leaf-net data fleet

Many machines (the Mac, Runpod pods, later Colab and collaborators) make leaf-net training records with no
collisions and upload them to one Hugging Face dataset. Design and file formats: [datagen/README.md](../datagen/README.md).

- A record is (mix, number). A **mix** is a recipe in `datagen/mixes.json`, frozen once the mix is open (draw, payoffs, solve settings,
  accuracy target); its `sha256` is checked on every load, so an edited recipe is refused and must become a new mix.
  Every mix is `proposed` until the owner opens it. A recipe names the blinds, the ante and who pays it; one that does not is
  refused. Lines of the generator before this one (removed on 2026-12-31) are refused by their version.
- Spot `n` of a mix is drawn with integers only, so it is the same spot on every chip (a test compares 1,000 draws
  per mix with `datagen/fixtures/draw_fixture.txt` on macOS arm64 and x86-64 CI). Every record embeds its spot; the
  validator redraws it.
- **Blocks** (`datagen/blocks.json`): block `b` owns numbers `b * 2^24 ...` of every mix (0 the Mac, 1 Runpod,
  2 Colab, 3+ collaborators once listed). Slot `k` of `S` takes `first + k`, `first + k + S`, ... Reserved ranges
  (9,000,000-9,099,999: the accuracy test spots) are never made, accepted or trained.
- Every mix says **what kind of data** it is with required tags (`net`, `pot_players`: who sees the flop,
  `table_size`, `payoff`, `players_left`, `game`, `ante`, SPR, tree, solver, accuracy target); records, shard headers,
  status files and folders (`data/flop-leaf/2p/icm/mix-2/...`) repeat them, and `validate --net flop-leaf/2p/chip`
  refuses data of another net, pot size or payoff.
- Every record carries its **complete spot**: `inputs` is the list of settings a `.theta` file holds (board, pot, stacks, blinds, the ante
  and who pays it, ranges, bets, prizes and every stack, rake), `run` how it is solved. It can be solved again from the record alone,
  and the same code builds it as builds a spot you type.

Commands:

    theta datagen mixes                                   # mixes, blocks, reserved ranges
    theta datagen draw --mix 1 16777216 --count 3         # the spots of numbers (canonical JSON)
    theta datagen validate FILE.jsonl[.zst] ... [--mix M] [--block B] [--slot K --of S] [--net flop-leaf/2p/chip]
    theta datagen worker --mix 1 --block 1 --slot 0 --of 4 --work DIR --machine runpod-l4 (--hub | --dry-run DIR)
    theta datagen export --out LINES.jsonl FILE ... [--net flop-leaf/2p/chip] [--all]   # what the trainers read
    theta datagen built                                   # this program's solver id, commit, target, label version
    theta datagen check-secret [--write]                  # PASS / FAIL lines for HF_TOKEN and HF_DATASET

`validate` checks a shard against its header and checksum, then each record: form, checksum, tags, recipe, solver and label
version, settings, number, block and slot, the spot drawn again, and the values worked out again from its own combos
(datagen/README.md, "What the validator refuses"). It exits 1 with counts per refusal when any line is refused. Solves above
their target are counted by kind and kept (`--converged` refuses them); kinds this build does not know are passed over and
counted.

`export` turns the records of any number of shards, one worker's or several's, into the lines `leafnet_train` and `leafnet3_train`
read, ordered by number, without solving. Each line has the number of its form and says what it was made for (`made_for`); the trainers
take no other lines, and none made with two bet trees or two sets of rules. It leaves out solves above their target (`--all` keeps them) and refuses a
number met twice.

THETA_DATAGEN_MIXES=FILE adds recipes from a file of the form of `datagen/mixes.json` (trials, private lists).

`worker` lists what the dataset has for its block, refuses a different `--of` than the block already uses, uploads
waiting shards first, resumes a partial shard, then makes its numbers in order: one exact flop solve each under the
mix's settings (`--device cpu`), up to the larger of `max_iterations` and `retry_max_iterations`; a solve that fails is kept
with its `error`, one above its target with `converged: false`. Shards (`data/NET/Pp/PAYOFF/mix-M/block-B/
slot-K/ofS-FIRST-LAST-COUNT.jsonl.zst`, a header first) close at `--shard-mb` (400) or `--shard-minutes` (60) and are validated again
before upload. It writes `status/M-B-K.json` locally every two minutes and uploads it with each shard and at least
every `--status-upload-minutes` (30). A file `control/STOP` (every worker) or `control/STOP-B-K` (one worker),
in the work folder or the dataset (checked every `--control-minutes`, 5), stops it after a final upload.
`--max-spots` and `--stop-at` (unix seconds) bound a run. The program reads its commit from the checkout it was built in and
makes trials only when it is not that commit's or its solver is not in `datagen/label_versions.json` (a proposed mix
into a folder, never uploaded nor trained on: `--allow-proposed --dry-run DIR`); `--git-sha SHA` refuses to start on another commit; `--machine` is a class such as `runpod-l4`, never a host name.

`--hub` uploads to HF_DATASET (`owner/name`) through the Hugging Face HTTP API with the token from **HF_TOKEN
only** (never on a command line, in a URL, a file or a log; requests go through `curl` with their configuration on
standard input; the token is sent only to HF_ENDPOINT, default https://huggingface.co, never to the storage URLs
of LFS uploads). `--dry-run DIR` writes the dataset's files and `DIR/.plan/commits.jsonl` instead.
`check-secret` prints the account and the token's scoped repos, reads the file list and, with `--write`, sends
the preupload step of a commit (nothing is committed). On Runpod: `scripts/gpu-cloud/runpod.sh launch --script
scripts/gpu-cloud/datagen_pod.sh --hf-secret NAME` sets the pod env `HF_TOKEN={{ RUNPOD_SECRET_NAME }}`; the pod
checks the secret first (`datagen_pod.sh --check-secret`: PASS / FAIL lines) and stops on a FAIL.

    theta datagen resolve-check (--hub | --dry-run DIR) --out latest.json [--previous latest.json] [--percent 1]

`resolve-check` validates every record of the shards the previous result has not seen and re-solves `--percent`
of them on the CPU with this build; a combo-weighted mean label difference above `--tolerance` (0.02 of the pot)
counts as a disagreement. `.github/workflows/fleet-resolve.yml` runs it (no schedule until enabled) and publishes
latest.json (counts only) on the branch fleet-checks.

`python3 scripts/datagen/judge.sn RECORDS...` (numpy; on the Mac `snake`) holds records against numbers of its own, with none of Theta's code: the
prizes, every check-down, on rivers every hand's EV, best response and the gains, and small spots solved again. Recipes with ranges narrow
enough: `datagen/fixtures/judge_kinds.json`.

The fleet page is a Hugging Face static Space, packaged in `datagen/space/` (deploy: `scripts/datagen/deploy_space.sh`,
a plan unless `--yes`; target fixed to kkhuong/theta-fleet; Mac only). It reads the status files from the dataset
(public: directly; private: after "Sign in with Hugging Face", the short-lived token kept in session storage only)
and shows progress per mix, rate and ETA per block and slot, stale workers, skip and error rates and the re-solve
check. Read-only. Tests: `node scripts/datagen/test_fleet_space.mjs`.
