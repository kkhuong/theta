# Play vs theta

A human plays heads-up no-limit hold'em against theta: in the terminal (`theta play`), in the GUI (the **Play**
tab), or through the operations `play_new`, `play_act`, `play_state`, `play_review`, `play_end`, `play_structures` (CLI `theta call`,
HTTP `POST /api/<operation>`, MCP). Code: `crates/theta-play/` (a service crate without theta-api; the operations' schemas are theta-api's `play.rs`). Task guide: [USAGE.md §18](../USAGE.md#18-play-vs-theta).

**Use.** Study and sparring. theta plays only inside theta: there are no site connectors, no screen reading and no
"assist" overlay, and none will be added. A bot that plays or advises at real-money tables is out of scope.

## The game

- Heads-up no-limit hold'em. Big blind 200 chips, small blind 100 (so a 0.125bb ante is a whole 25 chips); amounts in the results are in big blinds (and
  chips where a size is given). Every hand starts with the configured stacks (`stack_bb`, 10 to 200 bb): the
  session is a series of independent hands, as in heads-up cash or a deep-stack sparring session.
- **Ante** (`ante`, always to be said; a tournament's levels say theirs): three presets, always taken from the stack, and a custom one.
  - `none`: blinds only, 0.5 / 1bb; starting pot 1.5bb.
  - `online`: 0.125bb (25 chips) from each player every hand (`regular`); 0.25bb dead, starting pot 1.75bb.
  - `live`: a 1bb big-blind ante (`bb`): the big blind posts it, so it moves with the big blind every hand; 1bb
    dead, starting pot 2.5bb. Order: the blind goes in first, then the ante from what is left (blind first, theta's
    default since 2026-12-16, the 2024 TDA order), so a big blind short of blind + ante (but not of the blind) has
    a live full blind and is all-in for part of the ante (tested). Before 2026-12-16 Play posted the ante first. The order matters only when
    the big blind is short of blind + ante.
  - `custom`: `ante_bb` per poster (0 for none) and, above 0, `ante_type` `regular`, `bb` (BB ante, blind first; also `bb_blind_first`) or
    `bb_ante_first` (BB ante before the blind: a short big blind pays the whole ante and is all-in for part of the
    blind), `ante_mode` `from_stack` (theta's convention,
    USAGE §5) or `on_top` (added to the stack, GTO Wizard's convention).
  The antes are dead money in every pot (preflop and postflop); the table shows the starting pot each hand and the
  ante setting; the review and every hand history state it ("Ante setting: ..." in the summary). The preflop
  strategy is solved and cached per structure (stack, blinds, ante amount and who posts it), so a changed ante
  never reuses another's strategy (the cache key covers the ante).
- The **button** alternates every hand (`first_button`: `human` or `theta` in hand 1). Heads-up the button posts the
  small blind, acts first before the flop and last after it.
- **Rules** (`rules.rs`): the minimum bet is the big blind; the minimum raise is the last full bet or raise increment;
  an all-in for less than a full raise does not reopen the betting for a player who has already acted (that player may
  only call or fold); a player may not raise an opponent who is all-in; an uncalled bet is returned; split pots give
  the odd chip to the big blind (the first seat after the button); a hand where nobody can bet any more is run out.
- **Payoff: chip EV only.** Heads-up ICM is linear in chips (2nd + stack / total x (1st - 2nd)), so ICM, a heads-up
  final, a winner-take-all and a one-seat heads-up satellite all give exactly the chip EV strategy; Play has no
  payoff setting.
- **Bunching**: none, and that is right: there are always two players, so nobody folded before the flop.
- **Random numbers**: SplitMix64 from the session's `seed`. The deck of hand *n* depends only on (seed, n), so the same
  seed deals the same cards whatever anyone does; theta's choices use a second stream (seed, hand, decision).
  `duplicate: true` deals each deck twice with the seats' cards swapped (hands 2k-1 and 2k), which removes most of
  the card luck from a comparison.
- **Hand log**: every finished hand is written as a PokerStars tournament hand history ("Hero" in seat 1, "theta" in
  seat 2, both hands shown) that `import_hands` reads back (tested).

## theta's policy

### Preflop: a solved blueprint

`preflop.rs`. For the table's structure (stack, blinds, ante, who posts it) theta solves the heads-up preflop game
over the 169 hand classes with Discounted CFR (`crates/theta-play/src/matrix.rs`, 3,000 iterations at most, to 0.1% of a big blind).

- Tree: the button opens to 2.5bb (2bb at 25bb or less) or limps or folds; the big blind raises a limp to 3.5bb;
  3-bets to 3x and 4-bets to 2.3x the bet faced; then all-in only. All-in is offered at every raise; a size within
  15% of the stack behind becomes the all-in.
- Terminal values: a fold is exact; an all-in by the hand classes' all-in equity (theta-preflop's two-way table, card
  removal included); a pot that sees the flop with chips behind by equity, except that the player out of position after
  the flop (the big blind) keeps only `1 - d` of its share, `d = 0.10 x min(1, SPR / 6)` (`PREFLOP_DISCOUNT`): a
  simple model of the positional edge in equity realization.
- Solved once per structure (about a second) and kept in `<play dir>/preflop-<key>.json` (the key: SHA-256 of the
  structure, the model constants and a version number; not the build, unlike the solve cache, because the blueprint
  does not depend on the program's speed settings) and in memory.
- **Off-tree sizes (preflop only).** A human raise that is not a blueprint size is mapped to the blueprint raise with
  the nearest raise-to amount (log ratio; an all-in to the all-in). theta then answers from that node. theta's own
  raise is scaled to the table: its blueprint raise-to as a multiple of the bet it faced, times the bet it faces, kept
  legal, an all-in staying an all-in. The review marks a mapped decision (`mapped: true`).
- Ranges at the flop: each player's class reach along the mapped line, given to every combo of the class.

### After the flop: re-solving every street

At the first decision of a street (whoever acts first), and whenever the human makes a bet or raise that is not in
the current solve's tree, theta solves the current street again from its start (`session.rs`, `ensure_solve`):

- **Ranges** at the street's start come from the previous street's last solve, along the line actually played
  (Bayesian updates): theta's range from the strategy it actually used (its own earlier decisions on a re-solved
  street are locked to the strategy it played), the human's from the solve's strategy for the human's seat. Board
  cards are removed. The human's range keeps every combo at least 0.1% of its largest weight
  (`HUMAN_FLOOR`) so any hand the human holds has values (theta never looks at the human's cards; the floor makes
  theta slightly more cautious than an exact Bayesian update). Ranges are stored quantized to 16 bits of their
  maximum; the solves use the quantized ranges so a rebuilt solve is the same.
- **The human's exact size** is in the tree: on the flop as an extra action at the node where it was made; on the turn
  and river as an extra bet or raise size (a share of the pot that gives exactly that total) for the human on that
  street.
- **Flop: depth-limited** (`flop.rs`). The flop's betting (bets 33% and 75% of the pot, raises 60% of the pot after
  calling, all-in; three bets or raises) is solved with the matrix solver over the two ranges' combos. A line that
  sees the turn with chips behind ends in a leaf worth the hands' equity over every turn and river card, with the
  out-of-position player's discount `d = 0.06 x min(1, SPR / 6)` (`FLOP_DISCOUNT`); all-ins by equity. The equity
  matrix (about 900 x 800 combos x 1,176 run-outs) takes about 0.1-0.3 s on 11 cores.
- **Turn and river: exact** (`exact.rs`): theta-postflop's DCFR game from the street's start, turn bets 50% and 100%,
  river 33%, 75% and 150%, raises 60%, all-in; three bets or raises per street. The later streets inside a solve (the
  river of a turn solve) get the coarse menu (one size, all-in, no raises): they are solved again with the full menu
  when they come, and the smaller tree converges within the budget (at 100bb with preflop ranges a turn solve went
  from 40 iterations and 25% of the pot exploitable in 2.6 s to 121 iterations and 1.1% in 2.2 s). A tree over 1.5 GB
  falls back to one size per street (`coarse`).
- **Budget**: iterate until each player's mistake is within 0.5% of the pot (`accuracy_of` of `play_new`: `"mean gain"` holds the average of the two to it, as sessions from before 2026-12-28 go on doing; the preflop blueprint stops by the same rule; checked every 10 iterations) or 85% of `time_ms` (default
  3,000 ms, at most 10,000), or exactly `iterations` iterations when that is set (reproducible play: with it, the same
  seed gives the same game, tested).
- theta **samples** its action from its mixed strategy for its hand with the session's random numbers. A move the
  rules do not allow at that moment (a re-raise after an all-in for less) is dropped and the rest renormalized.

**Safe re-solving** (`resolve`, default `"resolve"`). When the human bets or raises a size that theta's current solve
of the flop or river does not have, theta does not re-solve the whole street with that size added (the unsafe
re-solve, still used on the turn and with `resolve: "unsafe"`). It solves the subgame that starts after the human's
action with the **resolve gadget** (Burch, Johanson & Bowling 2014; Brown & Sandholm 2017): before the subgame,
each human hand, dealt by its reach at the decision, chooses between entering and taking its *alternative value*,
the best EV any of its in-tree actions had at that decision in the previous solve (Brown & Sandholm's choice for an
off-tree action). theta's strategy in the subgame then cannot give any human hand more for the new size than it
already had by the old ones. Both players' reaches come from the previous solve; the human's range is kept at least
0.1% of its largest weight; the next street's ranges come from the subgame, the human's weighted by how often each
hand "entered" (its estimate of who bets that size).

- Implemented in the matrix solver (`crates/theta-play/src/matrix.rs`: `Gadget`, `GadgetKind::{Resolve, MaxMargin}`): a gadget root with
  "take the alternative" (a per-hand terminal) and "enter", the subgame below; max-margin instead shifts the human's
  payoffs by the alternative and lets it choose its hand distribution by regret matching (Moravcik et al. 2016).
- On the flop the subgame is depth-limited like the flop solve; on the **river** it is exact (the matrix solver's
  showdowns are the river's), so the river's off-tree sizes also go through the gadget. The turn keeps the unsafe
  re-solve (its subgame needs the river, which only theta-postflop solves exactly, and theta-postflop's trees have no
  gadget node yet).
- **Refinement** (`resolve: "refined"`): Kubicek, Lisy & Sandholm (arXiv 2601.17131, 2026) show that the gadget game
  has many equilibria and that a sequential equilibrium of it (a modified CFR converges to one) can cut full-game
  exploitability by more than half. theta's version is a trembling perturbation of the gadget: every human hand
  enters with probability at least 1% (`REFINE_TREMBLE`), so theta's subgame strategy must also answer hands that
  would rather take their alternative. This approximates their refinement; it is not their exact algorithm.
- Measured (`safe_resolving_exploitability`, `results/play_2026-12-14/safe_resolving.txt`): six river and turn
  subgames (turn with the river checked down, so the full game is solvable exactly), a blueprint with 33% and 75%
  bets, the human betting 50% or 125% (off-tree). theta's exploitability in the full game, % of the pot:
  translation (answer as if it were the nearest size) 2.4-4.5; unsafe re-solve with the nearest size's range
  2.8-7.3; resolve gadget 0.05-0.11; refined 0.05-0.09; max-margin 0.04-0.09; the exact full-game answer
  0.05-0.11 (the measurement's floor: the reference is solved to 0.02% of the pot). All three gadgets reach the
  exact answer's level; resolve is the fastest (0.05-1.6 s here, refined and max-margin up to 9-12 s to the same
  iteration cap), so it is the default. Refinement makes no measurable difference on these subgames.
- Re-solving with the blueprint's own sizes reproduces the blueprint (reply frequencies within 3 points, game value
  within 0.5% of the pot; test `resolving_with_the_blueprints_sizes_reproduces_it`); an off-tree size is solved
  exactly in the street re-solve (test `an_off_tree_size_is_solved_exactly`); Play's off-tree flop and river bets go
  through the gadget (test `off_tree_sizes_get_safe_resolves`).
- Reference for the latency budget only: Li & Huang, "Real-Time Parallel CFR" (arXiv 2605.19928): heads-up postflop
  real-time solving at 47-54 ms per iteration on a 1-billion-history depth-limited tree with GPU leaf evaluation;
  theta's flop is about 19 ms per iteration on a far smaller tree (about 900 x 800 combos, one street).

## Review

For each human decision (`play_review` with `hand`): the line, pot and amount to call; the human's combo and class;
every action with theta's frequency for that combo and its EV from theta's solve at that node (big blinds, from the
blueprint preflop, the depth-limited flop solve, or the exact turn/river solve: `source`); the action taken, the
best action, the EV loss and a verdict; and `grid`, theta's strategy for the human's seat by hand class at that node
(reach-weighted), for the range grid.

Grading (`theta_preflop::grade::grade(evs, freqs, chosen, small) -> Graded`, re-exported as `theta_play::review`, reusable by any hand review):
`ev_loss` = EV(best) - EV(chosen); `counted_loss` = 0 when theta itself plays the chosen action at least 10% of the
time with that hand (part of its mix: the EV gap of mixed actions is solver noise), else `ev_loss`. Verdicts: best, in
mix, small mistake (under 0.5 bb), mistake. A player who always takes theta's most frequent action loses exactly 0
(tested).

**Only against a settled solve** (2026-12-18, `results/settled_root_2026-12-18/README.md`). Every postflop solve of
Play runs the settled-root check (theta-postflop `settle`, the check `postflop_report` uses): at the target (0.5 % of
the pot) it stops only once the street's first decision and the other player's decision after its check have stopped
moving (every action's share of the range within 5 points over the last half of the solve, from frequency
snapshots taken on theta's default check spacing, after at least 100 iterations), and otherwise keeps solving up to its cap: theta's thinking
time (85 % of `time_ms`) or, with `iterations`, that many. Each solve records whether it settled (`SolveRec.settled`,
`movement_pp`). A decision reviewed against a solve that had not settled (or, for a size theta's tree lacked, whose
safe re-solve had not) is **not graded**: `settled: false`, `verdict: "unsettled"`, `ev_loss_bb` and
`counted_loss_bb` 0, `movement_pp` how much the solve's first decisions still moved; the actions, frequencies and EVs
are still shown. The session's `stats.unsettled_decisions` counts them; they add nothing to the EV loss or the biggest
mistakes. Deeper decisions (facing a bet, later on the street) are judged by the same two decisions of their solve.
Preflop decisions read the solved blueprint and are always graded. Sessions from before keep their grades
(`settled` defaults to true).

Session (`play_review` without `hand`, and every result's `stats`): hands, net, bb/100 with a 95% interval
(1.96 standard errors of the per-hand results), all-in-adjusted results (at an all-in with cards to come the human's
equity of the pot, enumerated over every run-out, replaces the cards that came), total EV loss and per 100 hands, the
five biggest mistakes, and theta's thinking time per street (each re-solve; each answer to a human move).

## Tournament mode

`play_new` with `tournament` (CLI `theta play --structure turbo|hyper|live|levels.json|levels.csv`): a heads-up
freezeout (`tournament.rs`). Still chip EV: with two players ICM is linear in chips.

- **Structure**: `starting_stack` (chips, each player; at most 32,767 because theta-postflop names nodes by 16-bit
  chip counts), `levels` `[{sb, bb, ante, ante_type: none|regular|bb|bb_ante_first}]` (`bb` is a BB ante posted after the
  blind, also `bb_blind_first`; `bb_ante_first` before it) or `csv` (`sb,bb,ante,ante_type` per line, a header
  skipped), the level length in `level_minutes` (wall clock) or `level_hands`, and `count_thinking` (whether
  theta's thinking time counts toward the clock; default true). Presets: `turbo` (1,500 chips, blinds 10/20 up to
  1000/2000, 5-minute levels), `hyper` (500 chips, the same blinds, 3-minute levels), `live` (20,000 chips, 100/200
  up to 5000/10000 with a big-blind ante equal to the big blind from level 1, 20-minute levels); any field given
  overrides the preset's.
- **Play**: stacks carry over between hands; the button alternates; each hand is played at the current level's
  blinds and ante (the level changes between hands: by hands dealt, or when the level's minutes of play have passed);
  the match ends when one player has no chips (then `deal` is refused). `pause` / `resume` (`play_act` actions; `P`
  in the GUI, `p` / `u` in the terminal) stop and restart the level clock; nothing can be played while paused. The
  table shows the level, blinds and ante, the hands or time to the next level, and both stacks in chips and bb.
- **theta's preflop** plays the blueprint of the hand's effective stack, bucketed (every big blind under 25bb, every
  5bb to 60bb, every 10bb to 200bb) and the level's ante (amount in big blinds and who posts it), in the blueprint's
  own chips (a 200-chip big blind): one solve of about a second per (depth, ante) the first time, then cached on disk
  under a key that covers both (tested). Raise sizes are mapped between the table's chips and the blueprint's. After
  the flop nothing changes: the solves use the actual (unequal) stacks.
- **The table's view** (2026-12-18, for the redesigned Play screen): `tournament.blinds` and `next_blinds` (null at
  the last level) in the compact form, `level_length_ms` (minutes-based levels; null by hands) beside
  `ms_to_next_level`; every hand's `blinds` and `big_blind` (chips); `stats.tournament.by_level[].level_blinds`.
  Blinds are written `100/200(200)` with a BB ante (either order), `100(25)/200(25)` with an ante from every player,
  `100/200` with none (`session::blinds_text`). `play_structures` lists the presets (turbo, hyper, live) with their
  levels, each with `blinds` and `stack_bb`, so a setup form shows a structure before `play_new`.
- **Hand histories** carry the level ("Level III (20/40)") and its blinds and ante. **Review**: the session's stats
  have `tournament.by_level` and `tournament.by_depth` (under 10bb, 10-20, 20-40, 40+ at the hand's start): hands,
  chips, bb, all-in-adjusted bb and EV loss.

## Sessions and servers

- A session is one JSON object (`Session`): settings, seed, finished hands (results, reviews, hand histories, theta's
  decisions; the ranges and solve recipes are dropped when a hand ends) and the hand in progress (the table, the
  street's ranges and the recipes of its solves). About 5-10 KB per finished hand.
- `session` names a file in `<play dir>/sessions/<id>.json` (`THETA_PLAY_DIR`, else `play/` in the solve cache's
  directory). `stateless: true` (on `play_new`) or `state` (on the others) passes the whole session in and out instead:
  the server keeps nothing between requests.
- Solves are kept in memory (the last 6, all sessions) under (session, hand, street, index); on a miss (another
  process, a restart) a solve is rebuilt from its recipe and solved again for the same number of iterations.
- Per decision: at most one street solve, bounded by `time_ms` (10 s at most) and memory (a turn tree of 30-200 MB;
  above 1.5 GB the coarse menu). Requests on one session are serialized; different sessions run in parallel.

## Measured (results/play_2026-12-14.md)

- Latency on the M3 Pro (shared with other jobs), default 3 s budget, 100bb: flop solve 1.7 s (91 iterations, 0.54% of
  the pot in its own game), turn 2.2 s (121 iterations, 1.1%), river 0.14 s (0.47%); preflop under 1 ms after a
  one-second blueprint solve per structure.
- Depth-limited flop against a full flop tree (SPR 3): theta's flop decisions lose 4-11% of the pot (in position most).
- Self-play over 100 duplicate hands: -6.3 ± 154.7 bb/100 (about 0). Against always-call and always-raise-pot bots
  theta's estimates are +246 and +69 bb/100, not yet significant at 100 hands.

## Limits and what is left

- The preflop leaf model and the flop leaf model (equity with a positional discount) are approximations: they do not
  know that weak hands realize less of their equity, nor the betting of later streets. The turn and river are exact
  for the tree used.
- Unsafe re-solving: theta assumes the human's range follows theta's model of the human's strategy.
- No time bank, no chat, no multi-table. Stacks reset every hand.

## Before a public website

- **Server**: the operations are already stateless (`state`) or file-backed per session; a web front needs accounts or
  anonymous session tokens, the session store in a database or object store instead of local files, and a job queue
  so a re-solve (up to `time_ms`) does not hold a web worker; the in-memory solve cache is per process (a miss
  re-solves from the recipe, so any worker can serve any session).
- **Compute per hand**: about 1-3 postflop solves per hand that sees a flop, each up to the budget on all cores of
  this Mac (2-6 core-seconds at 3 s on 11 cores is about 20-30 core-seconds per hand); turn trees 30-200 MB each while
  solving. A shared server should cap threads per solve (`threads`) and run several sessions side by side.
- **Abuse and fairness**: rate limits per user and IP, a cap on concurrent sessions and on `time_ms`, no `iterations`
  or `seed` from anonymous users (a known seed reveals the deals), and theta's hole cards never in a response before
  showdown (the `state` blob holds both hands and the deck: a public server must keep it server-side or encrypt it).
- **Licences**: theta is AGPL-3.0-or-later; serving it over a network obliges offering the running version's source to
  its users (section 13), including changes. The preflop equity table (`crates/theta-preflop/data`, HRC-derived) ships
  with theta by our decision; a public site distributing it should state that and check the terms again.

