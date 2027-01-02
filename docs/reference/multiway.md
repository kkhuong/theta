# Multiway postflop (theta-postflop's 3-player mode)

Exact-cards multiway postflop solving: 3 players (2 and 4 work too), any street
(flop, turn or river), unequal stacks with side pots, rake, live bet caps (Washington), and every
tournament payoff theta-preflop has: chip EV, ICM, MTT ICM, satellites, FGS, knockout and progressive bounties.

No card abstraction: every combo of every player is its own hand, card removal between all players is
exact (including the folded players' cards). Suit-isomorphic turn and river cards are solved once.

This was the crate `theta-multiway` until refactor phase 2 (2026-12-16, docs/REFACTOR_2026-12.md); it is now the
3-player mode of the one postflop engine, `theta_postflop::multiway`, on the engine's arena storage (node bodies,
action and child lists in the tree's node arena, regrets and strategy sums as arena rows). The operation's
arguments and results did not change.

## Use

    theta --json call postflop_solve_multiway @spot.json      # CLI (also HTTP and MCP: the operation postflop_solve_multiway)

`docs/USAGE.md` section 10 has the task guide. From Rust: `theta_api::postflop::multiway::solve(args:
serde_json::Value) -> Result<Value, String>` (the operation's JSON) and `schema()` for the JSON Schema of the
arguments; `theta_api::postflop::multiway::parse` (arguments -> tree config, ranges, payoff model). The engine
itself, without JSON: `theta_postflop::multiway::Game::new` / `iterate` / `mccfr` / `exploitability` / `lock` /
`unlock` / `node_ev`, `solver::estimate`, `run::run` (the solve loop), `save`; the hand-end valuation is an
`payoff::EndValue` (theta-api passes theta-preflop's `Valuation`). Tests: `crates/theta-api/tests/multiway_*.rs`;
the showdown evaluators' timing: `cargo run --release -p theta-api --example multiway_bench_eval -- spot.json`
(one terminal) and `--example multiway_kernel_bench -- spot.json [iterations] [repeats] [max terminals]` (every
terminal of one walk per traverser after some iterations, by kind, against the reference kernels; one thread).

## Input (JSON)

```json
{
  "board": "Ks 8d 4c 7h",                 // 3, 4 or 5 cards
  "pot": 9,                               // chips in the pot at the start (side pots made before the board too)
  "players": [                            // by seat in any order, else as they act
    {"name": "BB",  "stack": 97.5, "range": "99-22,A9s-A2s,..."},
    {"name": "CO",  "stack": 97.5, "range": "..."},
    {"name": "BTN", "stack": 60,   "range": "...",
     "invested": 2.5,                     // optional: chips put in before the board: who can win which pot (below), and tournament payoffs; for all players or none: equal shares
     "seat": 4,                           // optional: seat at the table (with "table_stacks")
     "sit_out": false}                    // optional: only action at the first decision is fold
  ],
  "bets": {"bet": "33,75,a", "raise": "100 | a",              // as two players': every street,
           "river": {"bet": "75", "donk": "25"},              // one street,
           "BTN": {"river": "75,a"}},                         // one player, by name
  "cap": 3,                               // bets + raises per street (default 4, or one more than caps.max_raises_per_street)
  "allin_threshold": 0.0,                 // a size leaving < this x pot behind becomes all-in
  "allin_commit": {"turn": 0.65},         // a size putting in this share of what can be called becomes all-in
  "round_to": 1,                          // bet totals are rounded to this many chips (default: whole chips, or 0.01 where whole chips would move a bet)
  "caps": {"max_bet": 300, "max_bet_total": null, "max_raises_per_street": 3,
           "bet_increment": 1, "min_bet": null},          // live caps (theta-preflop tree/caps.rs)
  "rake": {"fraction": 0.10, "cap": 5},   // or equity.rake with chip_ev
  "equity": {"model": "chip_ev"},         // identical to the `nash` operation's `equity`:
  //  {"model": "icm", "payouts": [50, 30, 20], "bounty": {"type": "knockout", "amount": 10}}
  //  {"model": "icm", "payouts": [...], "bounty": {"type": "progressive", "bounties": [...], "factor": 0.5}}
  //  {"model": "mtt_icm", "payouts": [...], "other_stacks": [...], "method": "auto"}
  //  {"model": "satellite", "seats": 3, "seat_value": 100, "extra": [...], "other_stacks": [...]}
  //  {"model": "fgs", "payouts": [...]}   (depth automatic by the seats at the table; "depth": 1 fixes it)
  "others": [40, 25],                     // stacks of the other seats (ICM): table = players, then others
  "table_stacks": null,                   // or: every seat's stack, with "seat" on each player
  "small_blind": 0.5, "big_blind": 1,     // in chips (default 0.5 / 1): what a chip is worth; the next hands of FGS
  "ante": 0, "ante_type": "regular",      // in chips; in every file, played by FGS (next hands); or "bb_ante_first", "bb_blind_first", as nash
  "moving_button": false,                 // FGS only: the button rule after a bust-out, as nash
  "iterations": 1000, "target_exploitability": 0.3, "check_every": 25,
  "algorithm": "dcfr",                    // dcfr (default), dcfr-g3, dcfr-g4, cfr+, dcfr+, vanilla, mccfr (research-methods.md has more)
  "low_memory": false,                    // true: no strategy sums, the last iterate is the answer (E3)
  "spike_guard": null,                    // default on with low_memory: a spike at the iteration limit is waited out
  "spike_grace": 0.25,                    // the spike guard's extra iterations, a share of "iterations" (0: flag only)
  "mccfr_samples": 10000,                 // mccfr: deals per player per "iteration"
  "evaluator": "fast",                    // fast (default), general, brute
  "memory_limit_mb": null,                // refuse above this (default: 1/4 of RAM on macOS, 1/2 of available on Linux)
  "estimate_only": false,                 // true: only report size and time (below), allocate nothing
  "compress": true,                       // 16-bit regrets / strategy sums: true (default), false, "auto" (when f32 won't fit; default with mccfr)
  "threads": null,
  "locks": [{"line": "x-b3", "player": "CO",            // node locks (below)
             "strategy": {"x": "AA,KK", "b9": "QQ:0.5"}, "combos": null, "until_iteration": null}],
  "detail_depth": 1,                      // per-combo strategies for nodes this shallow
  "lines": ["x-x-x-/Ah"],                 // full reports of these decisions (any street)
  "isomorphism": true,                    // solve suit-isomorphic cards once (off with locks or mccfr)
  "hand_evs": false                       // per-combo EV at the root, per player
}
```

A name that is not here is refused by name, at every depth (in `bunching` too), and so is a list where an object belongs, and a value of another kind: a seat or a cap that is no whole number, a rake without its `fraction`,
`equity.rake` without its `cap`, `others` beside `table_stacks`, a `seat` without `table_stacks`, a `stack` that is not the seat's in `table_stacks`, seats of players who act in another order after the flop, two rakes that differ. `invested` is for every
player or for none: under a tournament model without it each is taken to have put in an equal share of the pot, as with two players, and `warnings` says so (`invested_not_given`). The same under chip EV where a player's `stack` is 0.

**A player all-in before the board** (`stack` 0) and `invested`: it says who can win which pot. This player wins of each other player what they put in themselves at most; the chips
above it are a side pot of the others, and bets after the board go into that. With A 12, B 6 (all-in), C 12 and a pot of 30, B plays for 18 and A and C alone for the other 12; when C folds, A
has the 12 at once and still plays B for the 18. Several short players make several pots, and all-ins after the board go on from them:
a pot is made of what each put in over the whole hand.

- The ante the big blind pays for the table is in the big blind's `invested`, and is dead money in the main pot: a big blind who starts with 1.5 and posts an ante of 1 first plays 0.5 against
  each other player, and for the whole ante. For that the call says `ante`, `ante_type`, `small_blind`, `big_blind` and who sits where: `table_stacks` with each `seat`, or `seats.in_pot`. Not
  said, chips that one player alone put in above everybody else are taken for it (`warnings`: `invested_taken_as_ante`), and an ante whose payer is not named is told (`ante_not_placed`). An
  ante everybody posts is as any other chips.
- Folded players: with the same words their blinds and antes count against each player's own (a folded big blind of 1 gives 0.2 to one all-in for 0.2, the rest is side pot). What else they put
  in, `folded_invested` says: a number for each, the whole of it (an ante everybody posts too), beside the blinds that are known; without seats, everybody's. A folded blind that put in more than
  the blind cannot be said there. Chips of the pot that nobody is named for are main pot, and `warnings` says how many (`pot_not_explained`). A pot up to 1 % too small for what everybody put in
  is a rounded one; below that the folded players' chips are cut to it, with a warning (`pot_too_small`).

 With nobody all-in, or equal amounts, there is one pot. Each pot is raked, the main pot first, up to the hand's cap (a choice, docs/USAGE.md section 7); a bounty goes to who wins
the pot with the busted player's last chips.

Amounts are chips; internally hundredths of a chip, or finer where the call's amounts or the big blind it names need it
(USAGE.md, Conventions; a pot of 7.375 is 7.375). `parts_of_a_chip` (100, 10000, 1000000) says it
instead; the settings of a file name it where its spot was counted otherwise than a new one is. An amount that no count holds is played as the nearest, with a warning in `warnings`. The smallest
bet and raise is one big blind where `big_blind` or `cash` is given (`caps.min_bet`: a larger one, or `"none"`; docs/reference/solver.md), rounded up to a
multiple of `round_to`, else `round_to`. A raise goes up by at least the last bet or raise of the street, blinds named or not. Bounty lists and `others` are in
table order: the players in the hand (action order), then `others`, unless `table_stacks` + `seat`.
`table_stacks` is in preflop order, the big blind last (the button third from last). The `fgs` model plays the next
hands from that seating, so it needs `table_stacks` + `seat`. After a dead small blind the button is the last but one; the
next hands do not depend on it otherwise.

**The order of the players.** After the flop the blinds act first and the button last. Players given by seat can be listed in any order: Theta puts them, their bounties (without
`table_stacks`) and a nodelock's `player` by number into the order they act in, and the answer and the file list them so; a call that lists them otherwise is told (`warnings`, `players_put_in_order`), and an error gives a player the call's own number. By seat is: every `name` is one (U9 to BB; BU is BTN; GTO
Wizard's UTG, UTG+1.. where `seats.players` says the table's size), or `table_stacks` gives each player a `seat`. Else `players` is the order they act in, and those who are named after a seat
have to stand in it. Heads-up the big blind acts first, as the button posts the small blind and is BTN or SB; with more dealt in SB acts before BB. Two were dealt in where `seats.players` is 2,
the table has two, `bunching` is "nobody folded" with two in the pot, or FGS or continuation plays on with nobody else at the table. Nobody said, and BB is listed before SB: refused, as it
may be either game.

**A dead small blind is said, never guessed from the order.** In `table_stacks` the place before the big blind is the small blind's, who acts first, unless `seats.dead_sb` is true or the player
there is called BTN: then it is the button's, who acts last. A list of players without names that only a dead small blind would put in that order is solved with the small blind there, and
`warnings` says so (`small_blind_taken_as_seated`).

Refused too: a known seat where it cannot be (BTN listed before anybody, as it acts last; Ann, Bob, BB, as one seat acts before BB), `seats.in_pot` or `bunching.in_pot` with others than the
players, how many were dealt in said as two numbers (`seats.players` 8 with 6 `table_stacks`), more players in the pot than were dealt in, one seat twice, a seat the table does not have (CO with `seats.players` 3, SB with `dead_sb`), and a name that is another seat than
the place in `table_stacks`. `postflop_solve` is told who is out of position (`oop_range`, `seats.oop`), and refuses `seats` that say otherwise. The files of both are held to the same.

## Alike suits

With `isomorphism` (the default) cards that differ only in a suit the ranges and the board treat alike are solved once. The accuracy walks check that matching hands play alike, for 2 to 4 players, and value the left-out
cards on their own where they do not. The answer's `warnings` (`{code, message}`), also of `estimate_only` for all but `suits_apart`:

- `suits_written_out`: this kind of solve was never tested with alike suits solved once (today: an `evaluator` other than `fast`), so every suit is solved: a larger tree, a slower solve.
- `suits_untested`: the same, but the larger tree does not fit in memory and the smaller one does, so alike suits are solved once all the same.
- `suits_apart`: matching hands were played differently. The numbers are right; solve again with `isomorphism: false`.
- `all_ins_not_kept`: the memory limit left no room for what speeds up the all-ins before the river. The answer is as exact, the solve took longer.

The app's 3-way page shows every warning, and what an opened file has to say (`storage_note`, `file_info.notes`), under the accuracy and in "Solved with"; one that asks to solve again stands out.

A file solved in full opens in full: where that does not fit, the refusal says how much memory it needs.

## Node locking

`locks[]`: `line` is the action path from the root, tokens joined by `-`: `x` check, `c` call, `f` fold,
`b<total>` bet or raise to that street total (as printed in `nodes[].actions`), `/Kh` a dealt card (turn and flop
trees). `player` (name or index) must be the one acting there. `strategy` maps action tokens to a range (text or 1326
weights): each combo's weights are normalised over the actions. Only the combos with some weight (or those in
`combos`) are locked; the others keep learning (a partial lock). `until_iteration: k` lifts the lock after k
iterations and the solve continues from the regrets it has. From Rust: `Game::lock(line, player, strategy, mask)`,
`Game::unlock(line)`, then `iterate()` again.

A locked hand's best response is its locked row (since 2026-12-25, as in 2-way solves), so the locked player's
`best_response_gain` counts only what its free hands and decisions could gain and falls to the target like the others'.
It no longer says what the lock costs: for that, compare the player's `ev` with a solve without the lock. The target
does not stop a run while an `until_iteration` below `iterations` is still to come.

## Estimate before solving

`"estimate_only": true` builds the tree skeleton (no solver state) and returns `action_nodes`, `terminals`, `nodes`,
`rivers` (distinct river boards), `bytes` / `memory_mb` (regrets + strategy sums 8 bytes per action and hand, the
skeleton, payoff tables, river tables, and at most 64 MB of kept all-ins), `memory_mb_compressed` (16-bit), `compressed` (what a solve would use),
`memory_limit_mb`, `fits_in_memory`, `est_cpu_seconds_per_iteration` and
`est_seconds` (for the requested `iterations`, plus about two iterations per exploitability check).

Time model (`multiway/solver.rs`, `work`): work units per iteration, for the quick evaluator (`brute` and `general` take far longer). Each end of the hand
counts once for every player still to be paid, as an iteration values it:
- chips, 2 or 3 players: 0.38 x (52 x the player's hands + 3 x the others'), 0.4 of that where the payoff is one number (a fold);
- ICM and bounties with all 3 in: 0.3 x (150 x the player's hands + 6 x the others');
- 4 players: 40 x everybody's hands at a showdown the player is in, 10 x elsewhere, both x (0.16 + 0.0095 x the fewest hands of an opponent) where that is at
  most 50. With prizes, where the order of the others' hands matters, 1.8 x the player's hands x the others' and at most 1,200 more, or each deal counted by
  itself where there are few;
- where a player has folded for chips, his walk stops: one fold there, nothing below;
- an all-in before the river counts each board once, not in every order; one that is kept counts 0.1 for each set of hands.

Decisions add 0.2 x actions x hands, plus 0.05 x actions x everybody's hands, for each walk; cards 0.05 x everybody's hands. A unit is 2.9e-9 CPU seconds on an M3
Pro, times this machine's `speed_scale` (`theta tune`), divided by 0.75 x cores above 1e6 units. On 15 spots with 3 and 4 players the estimate was 0.8 to 1.6 times
what an iteration took (`results/multiway_walk_2027-01-01`), and on 24 spots with 4 players, chips and prizes, 0.6 to 1.6 times (`results/four_way_2027-01-01`). The first iterations take longer, and so does a loaded machine.

Short of memory a solve first goes without the kept all-ins, then takes 16-bit numbers. One that still needs more is refused before allocating: over
`memory_limit_mb`, with the estimate in the message.

## Reading the results

- **Exploitability, per player.** 2-way, one exploitability number says how far a solution is from a Nash
  equilibrium. Three-handed there is no such guarantee (below), so theta reports for each player
  `best_response_gain`: how much that player alone would win by switching to its best response while the other two
  keep their strategies (exact, in chips or $). All three small (a few tenths of a percent of the pot) means no
  player can profit much by deviating alone: a usable equilibrium. A gain that stays high while iterating means the
  strategies are not a Nash equilibrium for that player. It does not measure what two players could gain together.
- **EVs** are per dealt combination of the three ranges with exact card removal. Chip EV: chips won minus chips put
  in after the flop (the players' values add up to the pot minus rake). Tournament models: the model's $ value of
  each player's final stack (and bounties), absolute.
- **Frequencies** at a node are weighted by the acting player's range at that node; `classes` gives the 169-grid
  view a study tool shows.

## Output

- `players[]`: `ev` (chip EV: net chips won, final stack minus the stack at the flop, so the sum over
  players is pot - rake; other models: the model's $ value), `best_response_gain` (what that player
  would gain by best-responding to the others' average strategies; % of pot too for chip EV), `combos`,
  optional `hand_evs`.
- `nodes[]`: every decision on the first street: `path` (`x` check, `c` call, `f` fold, `b<total>` bet or
  raise to that street total, `/Kh` a dealt card), `player`, `pot`, `actions`, `frequencies` (weighted by the
  acting player's range at that node, i.e. its starting range times its own strategy along the path, with
  dealt cards removed), `range_combos` (each player's range size there), `table` (the chips there, lists in the order of `players`: `pot`, `pot_start` when the
  street began, `behind`, `put` on this street, `folded`; at a decision also `to_call`, `spr` of the street and per action `to`, `all_in`,
  `pct_pot`; a card or an end of the hand has a `table` too), and for nodes at depth <
  `detail_depth`: `strategy` per combo (combos still in the range), `hand_ev` per combo of the acting player (null: the others' hands leave it no deal, or weigh so little beside it, under 1e-32, that no EV can be worked out),
  `classes` per hand class (`{"AKs": {"combos": 3.2, "strategy": [...], "ev": 4.1}}`, weighted the same way) and
  `ev`: each player's expected value from this node on, over its range there, in the units of `players[].ev`
  (chip EV: final stack minus stack at the flop). Each EV costs a traversal of the subtree, so only full
  reports (depth < `detail_depth`, and `lines`) carry them.
- `lines[]`: the same full report for every path in the input's `"lines": ["x-x-x-/Ah-b4", ...]`, any street
  (a chance node reports its `cards`, an end of hand `terminal`).
- `convergence[]`: max gain per check; `iterations`, `seconds`, `cpu_seconds`, `memory_mb`,
  `action_nodes`, `terminals`, `evaluator`, `algorithm`.

## Saving (`.theta`)

`"save": "spot.theta"` writes theta's native save after the solve (`src/save.rs`; the same container as the
preflop and 2-way `.theta` files, and the same kind as the latter: meta `"kind": "postflop"`, `"players": 3`): the arguments the game was solved
from (`settings`: board, players and ranges, bets, caps, rake, payoff model, locks; theta-api adds its own keys such as
`cash` and `bunching`, passed as `save_settings`), then every decision in `tree::walk` order with its path, player,
actions and hands, its regrets and strategy sums (f32, or the 16-bit storage as it is: both exact), predictive-CFR+
regrets if any (and, since 2026-12-23, `apcfr+` / `apdcfr+`'s adaptive step), and its lock; zstd-compressed in 1 MB chunks of byte planes, with an index. `"save_precision":
"strategy16"` keeps only each decision's average strategy in 16 bits (for viewing; installing it sets the strategy
sums to it and the regrets to zero).

`postflop_load_multiway {file, iterations: more, lines, hand_evs, save}` builds the game its file says (a call of its own cannot take a file's numbers: other
folded players or payouts would go unseen), checks that every decision has the same path
and shape (a suit-isomorphic tree is stored as built: the same list rebuilds the same reduced tree), installs the
numbers and the iteration count, then iterates `iterations` more: the same strategies, values and gains
as the solve that wrote it, bit for bit, and solving on gives what solving on in memory gives. From Rust:
`save::save(game, settings, writer, options)`, `save::install(game, reader)`, `save::Index::read` (meta, paths,
`settings()`, `iteration()`), `theta_postflop::save::players_of_file(path)`. theta-api:
`postflop_solve_multiway` with `save` / `save_precision`, and `postflop_load_multiway {file, iterations: more,
lines, hand_evs, save}` (docs/USAGE.md section 10). Tests: `tests/save.rs` (f32, 16-bit storage, a lock, an
isomorphic turn that also solves on, strategy16 within 1e-3, a file of other settings refused).

## Algorithm and why

**Full-traversal vector CFR (Discounted CFR, alternating updates)**, the same family as the HU engine
(and Pio / postflop-solver), by default; external-sampling MCCFR is available (`"algorithm": "mccfr"`) and was
benchmarked against it:

- The ranges are exact (no buckets), so the game has ~1000 hands per player per node. Vector CFR updates
  every hand of a node in one pass and lets the terminal evaluation share work across hands (below).
  External sampling walks one sampled deal at a time: cheap per sample, but its strategies carry sampling
  noise and it does not share work across hands.
- The exploitability (best-response gain per player) must be computed exactly anyway, which needs the
  full-traversal vector machinery; CFR reuses it.
- Pluribus (Brown & Sandholm 2019) used Linear MCCFR because its game (6-max NLHE, whole hand) is
  astronomically larger and abstracted; a single postflop multiway spot with exact cards fits in memory,
  which is the regime where full traversal wins (as in every commercial HU postflop solver).
- Measured on the 3-way river benchmark (`results/multiway_2026-12-14.md`), same exact gain measure, equal CPU
  time: MCCFR is ahead early (1.3% vs 2.1% of the pot at ~10 CPU s), DCFR ahead later (0.41% vs 0.59% at ~23 CPU s,
  0.29% at 29 s) and DCFR runs on every core while MCCFR here is single-threaded. MCCFR's strategies also carry
  sampling noise. So DCFR is the default; MCCFR (one "iteration" = `mccfr_samples` deals per player, default 10000)
  may pay off on trees too big to traverse often.
- `algorithm` also offers CFR+, DCFR+ and vanilla CFR. On the tiny 3-way test spot (3 hand classes each) after 4000 iterations the largest gain was DCFR 1.17%,
  CFR+ 1.24%, vanilla CFR 4.8% of the pot; on the river benchmark `dcfr+` takes 225 iterations to 0.3 % against DCFR's 200. DCFR stays the default. Six more
  methods are taken by name: [research methods](research-methods.md). `low_memory` (E3) keeps no strategy sums (never allocated): DCFR's last
  iterate reaches 0.3 % in 250 iterations there. With it the spike guard is on (theta-postflop `convergence`, USAGE.md
  §9 "Spike guard"): when `iterations` arrives while the largest gain spikes (at least twice the recent best and a
  robust outlier of the recent trend), the run goes on for `spike_grace` x `iterations` more with checks twice as
  often and stops at the first check back near the recent best or at the target; if the grace runs out, the result
  has `accuracy_warning` (and `spike_guard` says what it did).

**Multiplayer CFR has no Nash guarantee.** Average strategies of CFR in a 3-player game converge to a
coarse correlated equilibrium, not necessarily to a Nash equilibrium. theta therefore measures
and reports, for each player, the exact best-response gain against the other players' average
strategies (a test checks that installing that best response really earns the gain). In practice the
gains fall to a fraction of a percent of the pot on realistic spots, but small spots can plateau
(the 3-combo-class test spot stays at ~1.2% of the pot for one player under DCFR, ~4.8% under vanilla
CFR). Read the gains before trusting a strategy.

**Showdown with three-way card removal (the core difficulty).** For the traverser's hand `h`, the value
of a terminal is a sum over the opponents' disjoint hand pairs `(b, c)` of reach x payoff, which is
O(n^3) if done directly. Exact faster paths (`src/showdown.rs`, all tested against brute force):

- *Chip EV (with side pots and rake)*: a player's payoff only depends on whether `h` is weaker / equal /
  stronger than each opponent's hand (the pots it wins): `U[a][c]` by the classes `a`, `c` of the two
  opponents' hands relative to `h`. The value is `sum_{a,c} U[a][c] x (mass of disjoint pairs (b in a, c in c)
  avoiding h)`, and by inclusion-exclusion over shared cards everything but the opponents' hands that touch `h`
  is per-card bookkeeping (`sweep_u`, since 2026-12-16): one sweep in strength order keeps, per card `y`,
  each opponent's mass by class and the payoff-weighted masses `psi[a][y] = sum_c U[a][c] k_c[y]`,
  `phi[c][y] = sum_a U[a][c] j_a[y]` (a hand changes class at most twice in the sweep), so

      v(h) = sum U[a][c] M_a K_c - SW + sum_{b touching h} reach_j(b) (psi[cl b][b1] + psi[cl b][b2] - reach_k(b) U[cl b][cl b])
             + sum_{c = {h_i, y}} reach_k(c) (phi[cl c][y] - sum_{q = {y, h1}, {y, h2}} U[cl q][cl c] reach_j(q))

  with `M`, `K` the opponents' masses by class avoiding `h` and `SW = sum_y sum_a j_a[y] psi[a][y] - sum_b
  reach_j(b) reach_k(b) U[cl b][cl b]` once per strength group. A hand costs O(1) plus its ~4 (n_j + n_k) / 47
  touching hands (the opponents' hands holding `h1` or `h2`), with no per-group dot products. When only one
  opponent's comparison matters (the other folded; or the traverser folded: a constant payoff) `two_way` drops
  the third player to card removal: `v(h) = K(h) M - T + sum_{c = {h_i, y}} reach_d(c) (L[y] - ...)` with `L`
  the live opponent's payoff-weighted mass by card, O(1) plus ~4 n_d / 47 per hand, no sweep for folds. All
  sums in f64; values under 1e-12 of the terminal's scale (largest payoff x both opponents' total masses), the
  sums' cancellation noise, are set to exactly 0 so that a hand whose every opponent pair is blocked gets 0 and
  regret matching sees exact ties there (without it, tiny spots such as the isomorphism test drifted apart in a
  few iterations). Two players (`heads_up`): one sweep, the same arithmetic as before. The kernels before
  2026-12-16 (dense per-card corrections, O(52) per hand) are kept as `showdown/reference.rs`
  (`Terminal::eval_reference`) for the agreement tests and `examples/multiway_kernel_bench.rs`.
- *ICM / bounties / FGS*: everybody's value depends on the whole order (who wins the side pot changes
  the others' stacks, who busts whom moves bounties), so `u` depends on `b` vs `c` too, but only when `b`
  and `c` are on the same side of `h` (both weaker or both stronger). The *semi-separable* path
  (`semi`) takes the chip-EV value above (`sweep_u`) with the payoff for `b < c`, then corrects the "both
  weaker" and "both stronger" cells for `b > c` and `b = c`. The "both stronger" masses are the totals minus
  "both weaker" minus the cells between, and the cells between go into the separable payoff, so four masses of
  ordered pairs remain per hand (b > c and b = c; all, and both weaker than `h`). One merged sweep of the two
  opponents in strength order (`PairSweep`) gives `K(b)` (k's mass weaker than / tied with / stronger than `b`,
  disjoint from it) for j's hands and, per strength group of k, j's masses by card below and at it; then the
  totals of `reach_j(b) K(b)` by card (all, and running over the traverser's sweep for "both weaker"), minus the
  pairs where `c` touches `h`: k's hands `{h_i, y}` only, each priced from its group's per-card masses of j
  (3-card inclusion-exclusion with the add-backs `h` and `{y, h_o}`). O(1) plus ~4 n_k / 47 per hand. When the
  traverser has folded and the other two show down (`folded_showdown`), the same sweep prices the pairs by who
  wins. On the turn benchmark's terminals (`turn_srp3_icm`, 10 iterations in): semi 271 -> 50 us per terminal
  (5.4x), folded traverser 99 -> 22 us (4.6x), one thread.
- *General* (`"evaluator": "general"`, reference): loops over the pairs `(h, b)` and gets the third
  player's mass per strength interval relative to `h` and `b` from the prefix tables (inclusion-exclusion
  over the 4 cards and their 6 pairs): O(n^2) per terminal.
- *4 players*: a payoff by class (chip EV) in one sweep per pot, any other (ICM, bounties) with a sum over pairs of
  hands on top: "Four players" below.

### Three players, many hands

`sweep_u` and `two_way` go, for each of the traverser's hands, through every opponent's hand that shares a card with it. With twice the
hands that is four times the work. While learning, `showdown/three_way.rs` reads a hand in a fixed number of steps instead, from the table of `showdown/pairs.rs`. The traverser holds $a$ and $b$; of the two
opponents $x$ and $y$, $A_x[c,d]$ is the weight of the hand $\{c,d\}$, $s_x[c]$ that of the hands with $c$, $T_x$ that of all. With primes for what is
left without $a$ and $b$, the weight of the pairs that share no card is

$$ T'_x T'_y - \sum_{c \ne a,b} s'_x[c]\, s'_y[c] + \sum_{\{c,d\}} A'_x[c,d]\, A'_y[c,d], \qquad s'_x[c] = s_x[c] - A_x[a,c] - A_x[b,c]. $$

Multiplied out, each sum over $c$ hangs on none, one or both of the traverser's cards:

| In `pairs.rs` | | What it holds |
|---|---|---|
| `touching` | $\sum_{\{c,d\}} A_x A_y - \sum_c s_x[c] s_y[c]$ | what pairs that share a card take from $T_x T_y$ |
| `through`, `through_own` | $\sum_c s_x[c] A_y[a,c] + s_y[c] A_x[a,c] - 2 A_x[a,c] A_y[a,c]$ | what of that goes through $a$ |
| `crossed[a][b] + crossed[b][a]` | $\sum_c A_x[a,c] A_y[b,c] + A_x[b,c] A_y[a,c]$ | counted for $a$ and for $b$ |

A hand that enters changes three rows of 52 numbers. The walk through the strengths, side pots and ties are the four-player count's (`four.rs`): two opponents are three of whom
the last has no hands.

- **Which way.** `lanes.rs` counts four ends of a hand in one sweep, and takes as long if only two are there to count. `Terminal::ends_by_pairs` says up to how many ends are
  quicker by pairs, from the opponents' hands: with all three in nearly always from 40 hands each, with one folded where one or two ends are alone.
- **Never with bunching.** The cards of the players who folded are weighed by `bunching.rs` around the other kernels; a round of the solve uses those too.
- **Numbers.** It counts in f32: right to about 1e-7 of the pot times what the opponents hold, far finer than the 16 bits the regrets are kept in, and 0 where
  a hand is blocked. EVs and gains are measured as before, in f64 by the other kernels. So a solve with wide ranges differs in its last digits from one without this
  kernel, and from one without phases.
- **Prizes and bounties** (`showdown/by_order.rs`). There the payoff also depends on which of the two opponents' hands is the better one, where both are weaker than the
  traverser's, where both are stronger, or where he folded. That part is one walk through the strengths: $x$'s hands wait, each with its weight times what its order against the next
  arriving hand pays; $y$'s arrive one by one. With $A$, $s$ and $T$ of the waiting hands as they stand, an arriving hand $\{c,d\}$ of weight $w$ meets beside $\{a,b\}$

  $$ w\,\big(m + n[a] + n[b] + A[a,b]\big), \qquad m = T - s[c] - s[d] + A[c,d], \qquad n[j] = A[c,j] + A[d,j] - s[j]. $$

  Summed over the hands that arrived, $m$ is a number (`met`), $n$ a row (`less`), $A[a,b]$ the waiting hand's own account (`missed`). The arrived hands that hold $a$ or $b$ themselves are taken
  out with the same sums kept by card (`met_with_card`, `with_card`). Two walks with all three in, one where the traverser folded; the payoff by class is counted as for chips.
- **One table for three and four players.** `few_hands.rs` asks the same table, in f64. There a hand enters by the few hands that share a card with it, and both directions of `crossed` are
  added up at once, as it is read much oftener than hands enter. What it costs to do both alike: `results/four_way_2027-01-01`, "One table of pairs".
- **Time:** `results/three_way_pairs_2027-01-01`. *Source:* `three_way.rs` and the entering by rows in `pairs.rs` are made from GTOpen's `crates/solver/src/multiway/pairs.rs`, `by_order.rs` from that
  and `eval.rs` beside it, by MatthewPDingle
  (github.com/MatthewPDingle/GTOpen, Apache-2.0; `NOTICE`).

### Four players

The traverser holds $h = \{a, b\}$, the opponents $i = 0, 1, 2$ hold hands with weights $x_i$ (their reaches). Every value is
a sum over *deals*: one hand of each opponent, no card twice, none of them $a$ or $b$.

**Why not the 3-player sweep with one more player.** `sweep_u` keeps, per card, the mass of one opponent as the other
one sees it. That is enough for two: of the pairs of hands that touch $h$, each is found from one of its hands. With three
opponents, one can hold $\{a, c\}$, another $\{b, d\}$, and the third may hold $\{c, d\}$, which forbids the deal: this term is
a product of the three players' card matrices, $\sum_{c,d} A_i[a,c]\,A_k[c,d]\,A_j[d,b]$, and no mass by card holds it. Going
through the third opponent's hands one by one costs a whole 3-player sweep for each. So the
state is the three matrices and their products.

**Five hands.** The traverser has As Ks; the first opponent Qh Qd or As Qs, the second Jh Jd, the third Jh Th or 9c 9d, weight 1 each. Of
the four ways to deal them two use the Jh twice: 2 deals. One of them has the As, none the Ks. Beside As Ks: 2 - 1 - 0 + 0 = 1. That
is all the method does, without ever listing the deals.

| Here | In `showdown/deals.rs` (the first three: `holdings.rs`) | What it holds |
|---|---|---|
| $A_i[c,d]$ | `weight` | the weight of opponent i's hand {c, d} |
| $s_i[c]$ | `by_card` | the weight of his hands with card c |
| $T_i$ | `all` | the weight of all his hands |
| $A_i s_j$ | `beside_cards_of` | for his hands with c: their weight times j's `by_card` of the other card |
| $A_j \circ A_k$ | `same_hand` | two opponents' weights on the same hand, multiplied |
| $A_i A_j$ | `products` | two tables multiplied, kept up to date as hands enter |
| $V$, $V[a]$, $V[ab]$ | `total`, `deals_with_card`, `deals_with_both` | the weight of all deals, of those with the card a, with both |

**Masses** (`showdown/deals.rs`). $A_i$ is symmetric, $A_i[c,d]$ the weight of $\{c,d\}$; $s_i[c] = \sum_d A_i[c,d]$;
$T_i$ the sum over hands. By inclusion and exclusion over $a$ and $b$ the mass of the deals beside $h$ is

$$ V - V[a] - V[b] + V[ab], $$

all deals, those in which an opponent holds $a$, holds $b$, and in which both are held.

- For two opponents $j, k$ and two cards $p, q$ the mass of their disjoint pairs without $p$ and $q$ is
  $$ P_{jk}(p,q) = T'_j T'_k - \sum_{c \ne p,q} s'_j[c]\, s'_k[c] + \sum_{c<d;\ c,d \ne p,q} A_j[c,d] A_k[c,d], $$
  with $T'$, $s'$ after taking out $p$ and $q$ (two hands that are the same share two cards: the last sum gives one back).
  Multiplied out, everything is a number by card, or $(A_j A_k)[p,q] + (A_j A_k)[q,p]$.
- When opponent $i$'s hand $\{p,q\}$ enters with weight $w$, $V$ grows by $w\,P_{jk}(p,q)$.
- $V[a] = \sum_i \sum_d A_i[a,d]\,P_{jk}(a,d)$. Multiplied out, most of it is numbers by card that are kept anyway; four sums over $d$ are left.
- $V[ab]$: one opponent holds both, $\sum_i A_i[a,b]\,P_{jk}(a,b)$; or $i$ holds $\{a,c\}$, $j$ holds $\{b,d\}$ and $k$ avoids
  all four, for each of the six orders
  $$ \sum_{c \ne d} A_i[a,c]\,A_j[b,d]\,\bigl(T_k - s_k[a] - s_k[b] + A_k[a,b] - m[c] - m[d] + A_k[c,d]\bigr),
     \qquad m[c] = s_k[c] - A_k[a,c] - A_k[b,c]. $$
  The last term is the product of three matrices above, $(A_i A_k)[a] \cdot A_j[b]$; the others are sums by card and
  $\sum_c A_i[a,c]\,A_j[b,c]\,m[c]$ for $c = d$.

**$V[ab]$ term by term** (`deals_with_both` and `one_card_each`, with their names). Opponent $i$ holds the card $x$ and a side card $c$,
$j$ holds $y$ and a side card $d$, $k$ holds none of the four. With `left` $= T_k - s_k[x] - s_k[y] + A_k[x,y]$, and $m$ as above,

$$ \sum_{c \ne y,\ d \ne x,\ c \ne d} A_i[x,c]\,A_j[y,d]\,\bigl(\text{left} - m[c] - m[d] + A_k[c,d]\bigr). $$

Take all $c, d$ first, then take out $c = d$ (where $A_k[c,d] = 0$):

| Term | In the code |
|---|---|
| $\text{left} \cdot \bigl(\sum_{c \ne y} A_i[x,c]\bigr)\bigl(\sum_{d \ne x} A_j[y,d]\bigr)$ | `left * i * j`: `i` is i's weight on x without the hand {x, y}, `j` is j's on y |
| $-\sum_{c \ne y} A_i[x,c]\,m[c]$ times j's weight | `- ik * j`; `ik` is `to_prev` ($A_i s_k$) less `same_x` (i and k on the same hand with x), less $(A_i A_k)[x,y]$, less the part of $c = y$ |
| $-\sum_{d \ne x} A_j[y,d]\,m[d]$ times i's weight | `- i * jk`, the same for j |
| $+\sum_{c \ne y,\ d \ne x} A_i[x,c]\,A_k[c,d]\,A_j[d,y]$ | the whole chain is `products` times a row; out of it $c = y$: `both * same_y`, and $d = x$: `same_x * jb`; both at once were taken out twice: `+ both * kb * jb` |
| $-\text{left} \sum_c A_i[x,c]\,A_j[y,c]$ ($c = d$) | `- left * xy` |
| $+2 \sum_c A_i[x,c]\,A_j[y,c]\,m[c]$ ($c = d$) | $m$ has three parts: $s_k$ and $A_k[x,\cdot]$ are in `through`; $-A_k[y,\cdot]$ gives $-2\sum_c A_i[x,c]\,A_j[y,c]\,A_k[y,c]$ |

Where does the 4 in `deals_with_both` come from? In the last line j and k stand alike: the same number comes up once with j holding y and k neither, once
the other way round. Two times 2. Likewise in `deals_with_card`: there `shared` (two opponents on the same hand {c, d}, times the third's weight on d) comes up for
both of the two, each time with a 2: 4. `all_three` (all three on {c, d}) comes up for each of the three with a 4: 12. And `around` (three hands {c, d}, {d, e}, {e, c})
once for each direction: 2.

What hangs on one card ($V[a]$ and the rows `through`) is worked out once for all hands read before the next one enters, and the part of it that is the same for every card once for all
cards (`work_out_any_card`). When i's hand $\{p,q\}$ enters, the product $A_i A_j$ changes in the rows $p$ and $q$ only, and $A_k A_i$ only at $(c,q)$ and $(c,p)$ for the cards $c$ that k holds with $p$ or $q$:
$O(C)$ for both. With $C = 52$ cards, $H$ hands a player, $G$ strengths and $c$ the cards read at one strength (a few): $O(C)$ per hand entered and per hand or card read, in all $O(C(H + G\,c))$.

**Few hands** (`showdown/few_hands.rs`). Where the opponent with the fewest hands has at most 50, the deals are counted another way: go through his hands
$\{c,d\}$ one by one, and for each ask what the pairs of the two others weigh beside $\{a,b\}$ and $\{c,d\}$. That is $P_{jk}$ above with four cards out in place of two. With $D$ the four
cards, and for each of the two ranges `left` the weight of its hands without them and $\text{own}[x]$ the weight of its hands with $x$ and no other card of $D$:

$$ P_{jk}(D) = \text{left}_j\,\text{left}_k + \text{touching} + \sum_{x \in D} \text{card\_out}[x] + \sum_{x<y \in D} \text{both\_out}[x,y] + \sum_{x \in D} \text{own}_j[x]\,\text{own}_k[x]. $$

| In the code | What it holds |
|---|---|
| `touching` | $\sum_{c<d} A_j[c,d] A_k[c,d] - \sum_c s_j[c]\,s_k[c]$: what pairs that share a card take from all pairs |
| `card_out[x]` | $(A_j s_k)[x] + (A_k s_j)[x] - 2 \sum_d A_j[x,d] A_k[x,d]$ |
| `both_out[x][y]` | $A_j[x,y] A_k[x,y] - (A_j A_k)[x,y] - (A_j A_k)[y,x]$ |

All three change by a few numbers when a hand enters. The sweep, the pots and the ties are the same code for both ways (the trait `DealCounter`).

**Pots and ties** (`showdown/four.rs`). A payoff by class is a number $u[x_0][x_1][x_2]$, $x_i$ whether opponent $i$'s hand is
weaker, tied or stronger. By inclusion and exclusion it is a base (all stronger) plus, for each set $E$ of opponents, a prize
that is paid when nobody in $E$ is stronger; under chip EV these are the pots, and only they are not 0. The prize depends on who
of $E$ ties: $g(S)$ for the set $S$. A sweep counts $E$'s weaker hands in full and the others' hands from the start. If
tied hands of $i$ count $t_i$, the mass is $\sum_S M(S) \prod_{i \in S} t_i$, $M(S)$ the mass of the deals in which just
$S$ ties. So passes with weights $w_q$ and $t_i^q$ give the value when

$$ \sum_q w_q \prod_{i \in S} t_i^q = g(S) \quad \text{for every } S. $$

An example: a pot of 1, split evenly, and two opponents who may tie: $g(\varnothing) = 1$, $g(\{i\}) = 1/2$, both $1/3$. Tied hands at $t = 1/3$ with
the weight $3/4$, and in full with $1/4$: nobody ties $3/4 + 1/4 = 1$; one $\frac34 \cdot \frac13 + \frac14 = \frac12$; both
$\frac34 \cdot \frac19 + \frac14 = \frac13$. (For an even split Simpson's rule does it too, with three readings: none of the ties, half, all, weighed 1 : 4 : 1.)

- Nobody ties: one pass. One ties: one pass, $w = g(\varnothing)$, $t = g(\{i\})/g(\varnothing)$.
- Two: $g$ is a $2 \times 2$ table. Less the constant $w_2 = \dfrac{g_0 g_{12} - g_1 g_2}{g_0 + g_{12} - g_1 - g_2}$ it has rank
  one: a pass with that rest and a pass where ties count in full.
- Three: a $2 \times 2 \times 2$ table with halves $G_0$, $G_1$ is a sum of two tables of rank one; the $t_3^q$ are the roots
  of $\det(G_1 - t\,G_0) = 0$, the rest follows by division. For an even split, $g(S) = 1/(|S|+1) = \int_0^1 t^{|S|} dt$, these
  are the two points of Gauss's rule.
- If a table has no such passes (a pot of a unit or two), one pass for each $S$, by inclusion and exclusion.

Two passes at most, exact for any way to split a pot, odd chips and the rounding of the table included. (Simpson's rule takes
three and needs an even split.)

**Any payoff** (`showdown/ordered.rs`). First a payoff by class is taken off: in each cell what most of its orders pay. For one
pot this leaves only deals in which two opponents or more beat the traverser. The rest: sort a deal's four hands by (strength,
player) and cut in the middle. The traverser is in one of the two pairs, with a partner $q$; the other two opponents $r, s$ are
the other pair, and all of it lies on one side. A sweep gathers the pairs $(r, s)$ by set of at most three cards they hold, split
by $r < s$, $r = s$, $r > s$; where it comes to the nearer hand of $(h, q)$, the gathered pairs beside their four cards come from
inclusion and exclusion (sets of four cards are two whole hands: looked up). The two comparisons inside the pairs, and whether
the pairs touch, are the whole order. Where they touch, the order of the players says whose cut it is, so each deal counts once.
Two ways, three partners: $O(H^2)$ per terminal.

With side pots and rake, or odd chips, rounding can make even a chip payoff hang on the whole order. Such ends go this way too.

**Hands that can hardly be dealt** (`showdown/hardly_dealt.rs`). All these counts start from $T_0 T_1 T_2$, every triple of hands, and take out what is blocked. f64 does
that to about $10^{-14}$ of the triples. Where the others nearly always hold a card of $h$, what is left may be that small itself: with As Qs against three ranges that are
aces with the As but for one hand in ten thousand, it is $10^{-12}$ of them, and an EV of -11 would come out as 0. So each count also gives the
weight of the deals left beside each hand. Under $10^{-6}$ of the triples the hand is counted again: the blocked hands are left out first and only positive numbers are added,
$O(n^2)$ for a hand. The same count serves ICM where there are at most 1,000 ways to give everybody a hand.

**Likely hands that block each other** (`showdown/exact.rs`). If every opponent nearly always has two kings, no two of them can, and then *every* hand can hardly be dealt: one by one with care
would take $O(n^3)$. So there is a way between, `Counting::HandByHand`. With $L_i$ the likely hands of opponent $i$ (all but the lightest that weigh a thousandth together) and $R_i$ the rest, all triples fall into parts:

$$ \sum_{x \in L_0} \{x\} \times (L_1 \cup R_1) \times (L_2 \cup R_2) \;+\; \sum_{y \in L_1} R_0 \times \{y\} \times (L_2 \cup R_2) \;+\; \sum_{z \in L_2} R_0 \times R_1 \times \{z\} \;+\; R_0 \times R_1 \times R_2. $$

In a part with one fixed hand the others' hands that it blocks are dropped before counting, so they need not cancel. Are the likely hands more than the shortest range has hands, then all hands of that range are
fixed one after the other and nothing else. So it is never more than $n$ short sweeps, $O(n^2)$ in all, whatever the ranges.

Is a hand hardly dealt even then, because its own cards block nearly everything, then the same again for the hands with the one card, or with both, without the opponents' hands that hold them. After at most six rounds every hand that is still hardly dealt is counted
with care: no value that is shown or learnt from stays wrong. (Under ICM each round counts its part by pairs again too.) With nearly all weight on a few hands and one in a hundred thousand millions on all others that can take up to 30 times
as long as the count by every third hand did; in ordinary spots it takes nothing.

Where the others' hands weigh less than $10^{-32}$ beside a hand it has no EV (null): f32 holds no such values. At a node each opponent's reach is doubled until his likeliest hand counts about 1 before the values are worked out, so how rare the line is does not matter.

A value under $10^{-8}$ of what is left times the largest payoff is exactly 0. Checked deal by deal (`showdown/four_tests.rs`), random ends within $10^{-7}$ of what is left beside the hand asked ($3 \cdot 10^{-8}$ found), and likely hands that block
all others, the rest at weights down to $10^{-11}$: EVs within $10^{-6}$ of the largest payoff ($1.6 \cdot 10^{-7}$ found). Measurements: `results/four_way_2027-01-01`.

*Source.* GTOpen (github.com/MatthewPDingle/GTOpen, by MatthewPDingle, Apache License 2.0, `crates/solver/src/multiway4`, at 9d951cc), whose code was read before this was written. From it are: a pot in one sweep over running
masses, with ties as a weight between 0 and 1; the three sums for two opponents' pairs, how an entering hand changes them, and four hands asked side by side (`pairs.rs`); going through a short range hand by hand
(`few_hands.rs`); a running weight of all deals, to which each hand adds the pairs beside it (`deals.rs`); adding up directly what survives where nearly all cancels (`hardly_dealt.rs`); deals cut in the
middle for any payoff in $O(H^2)$ (`ordered.rs`). Theta's own: the passes from the payoff table, the blocked deals read by card with products of tables, the part by class taken off first, the
parts and the bound for likely hands that block each other (`exact.rs`). All of it was written anew. Only the entering by whole rows, which three players use, is made from GTOpen's code ("Three players, many hands").

**Payoffs** (`src/payoff.rs`): for each terminal (investments, folds) and each weak order of the hands
still in, the pots are distributed exactly as theta-preflop's `betting::end_state` (uncalled bet returned
first, side pots by investment, what a pot does not divide into one unit each to the tied winners, the worst position first and the button last, `busted_by` for
bounties), then valued by theta-preflop's `Valuation::end` (ICM, MTT ICM, FGS, KO, PKO), each distinct
end state once.

### What a solve spends its time on (2026-12-21)

Measured on the three-player leaf net's label tree (flop b33, turn and river check or all-in; `results/3way_speed_2026-12-21`),
one thread: 70-90 % of an iteration is the terminal kernels (most of it showdowns with one opponent folded, `two_way`,
then 3-way all-ins, `sweep_u`), the rest the walk (regret matching, 16-bit decode and encode, dealing). Since then, with
the same bits as before:

- The kernel of a terminal (`Terminal::route`: 2-way, two-way with the payoff by class, sweep, ICM paths) depends
  only on its payoff table, the folds and the traverser, so the game works it out once per (payoff table, traverser)
  (`Ctx::routes`, `[pay * n + traverser]`) instead of testing separability and reading the payoff cells at every
  evaluation. Other engines on the same game (a GPU plan) can read their payoff cells from it.
- `sweep_u`'s card rows carry, with each opponent hand, the other opponent's reach of the same combo and the combo's
  strength, and a strength group's 52-term sum is reused when no opponent hand changed class since the last group.
  `two_way` runs its constant payoffs (folds) through a copy without class lookups.
- A best-response check (`Game::exploitability`) computes the average-strategy values and the best responses in one
  walk per player: the opponents play their average strategies in both, so every terminal's value is the same and is
  evaluated once. `Game::gains` also returns the root values, from which `hand_evs_from` gives the hand
  EVs without another walk (`run::Outcome::root_values`; the operation's `hand_evs` uses them).
- An all-in before the river is priced once per board (`multiway/runouts.rs`): a turn and a river card make the same board in either order, so a flop all-in
  has 1,176 boards and not 2,352, and boards that are suit twins are priced once over both cards together (344 on a flop of one suit with ranges that do not
  tell the other suits apart). Three and four players, any payoffs, with bunching too. Where an opponent plays suit twins apart, a check prices each
  twin board by itself. The tree keeps every card in its order, for the readers.
- With few hands, what those all-ins come to is kept between rounds (`multiway/kept.rs`): how often each hand wins does not depend on how anybody plays, so
  it is counted once, when the game is built, for every set of hands (one of each player), and a round only adds it up. Two players in: three tables of
  how many boards the one wins, they tie, the other wins, for every pot they play; more in: one table a payoff. Kept while there are at most 1,000 sets
  of hands for each board a table stands for (a turn with about 36 hands each, three players; a flop with about 105) and the tables take at most 64 MB, the
  starting board's first. They are part of the memory the estimate and the answer name; a solve that is short of memory goes without, and `warnings` says so
  (`all_ins_not_kept`). Bunching and the evaluators `general` and `brute` go without too.
- A walk for a player stops where that player has folded, if what the fold costs is settled there (`Ctx::end_for`). The payoff tables say so when a game is
  built (`payoff::folds_are_settled`): with chips it is, raked or not; with prizes and bounties it is not, and the walk goes on. Nor does it stop with
  bunching, where each board has its own weight.
- The subtrees of a street are walked in phases (`multiway/river.rs`, 2026-12-23): every decision's strategy and reaches
  on the way down, then the terminals, then values and updates on the way up. The terminals of one river with the same
  kernel and opponents are valued four at a time in one sweep, one per SIMD lane (`multiway/lanes.rs`: `two_way`,
  `sweep_u`, `semi`, `folded_showdown`); before the river, the all-ins of all lines share the sweeps of each board. Each
  lane does the single kernel's operations in its order, so the bits are the same. On x86-64-v3 a 3-way turn iteration
  takes about 0.6x the time and a check under half (`results/cpu_speed_2026-12-23`). With bunching weights or 4 players the walk is node
  by node, as before; so is a subtree of more than 256 action rows, until its children are smaller. On arm64 the chip-EV
  kernels take eight terminals at a time when at least six wait. On an M3 Pro (11 cores) a 3-way turn iteration takes
  0.54-0.60x the time and a check 0.40-0.45x (`results/cpu_speed_arm64_2026-12-24`); `THETA_RIVER_PHASES=1` / `0` turns them on or off, with the same answers.
- The payoff weights of the ICM kernels (`semi`, `folded_showdown`) are in `Route` too, worked out once per game.

## Bunching

`Game::set_bunching(folded, &rho)` weights every terminal by the folded players' chance of holding none of its
cards (`src/bunching.rs`): `rho(dead mask)` comes from theta-cards' `bunching::Bunching::rho_mask` (exact
counting up to three folded players, sampled beyond; the dev-dependency keeps this crate free of the HU engine at
build time), and the model is theta-postflop's `Marginal`: per board `B` the weight `rho(B)`, per player and hand
`q(h) = rho(B + h) / rho(B)`; a terminal scales the opponents' reaches by `q` and the traverser's values by
`rho(B) q(h)` (time about 1.2x). The interactions between the cards of different live hands are left out:
2-way that moves per-hand EVs by about 5 % of the bunching effect, 3-way (test `tests/bunching.rs`: river
check-down, one folded player) A's EV change is 0.0109 chips vs 0.0123 by the definition (pot 30). The JSON
interface takes it through `solve_with(args, Some(&tables))` (theta-api). MCCFR refuses bunching. The 3-player GPU kernels (Metal, CubeCL) take it since 2026-12-24: the same
weights in a table, one block per board and player (`gpu_multiway_plan`'s `mq`), read by the terminal kernels and, with ICM, bounties or FGS, by
`pairs` (`results/3way_icm_bunching_2026-12-24`). On through theta-api when the ranges name one closed preflop line or `seats` say who sat where; else off, with the reason in the answer.

## Spots in which nothing can be dealt

A spot whose players cannot all hold a hand of their range at once is refused before it is built (`theta_postflop::deals`,
2-way and 3-way alike, since 2026-12-24; it ended in "the solve broke down: ... is NaN" before, or in numbers for a pot
that cannot come). The error says "no three hands can be dealt together on this board" (2-way: "no pair of live hands
can be dealt on this board") and why: a player's range with no hand left on the board, two players whose hands
all share a card with each other's, or folded players (`bunching`) who always hold a card a player needs. It is decided by the cards: a search
for one hand per player, folded players included, not a sum of weights. `estimate_only` refuses the same spots. A flop
report leaves such flops out and lists them (`skipped_flops`).

## Assumptions and simplifications

- The starting pot is one pot contested by everyone in the hand (no preflop side pots).
- Rake: each pot (main, side) is raked at `fraction`, with the per-hand cap shared, i.e. about
  `fraction x` the whole contested pot up to the cap (as theta-preflop). A postflop pot is always raked,
  uncontested too (no-flop-no-drop is moot after a flop). Uncalled chips are returned before raking.
- All-ins for less than a full raise follow TDA rule 49A: a player who has already acted on the street may raise again only
  when facing at least the last full raise, whether one all-in or several short ones together put it there; else they call or fold.
  So a checker facing a bet all-in for less than the big blind may only call or fold; where the call names no big blind (and no `min_bet`) it is not known, and he may raise.
  (Until 2026-12-24 any raise reopened the betting.)
- A bet or raise is capped at what the deepest opponent still in can put in (larger is the same game).
- The bet sizes (`bets`) and every rule that makes bets of them are two players' ([solver.md](solver.md), "Postflop trees"): one reader, one set of rules. `runout_bets`
  (sizes by the card) is for two players only.
- A donk bet with three and more players is a bet into whoever bet or raised last on the street before, as long as that player still has to act.
- Bet totals are rounded to `round_to` chips (default: whole chips, or hundredths where whole chips would move a first bet by more than 3 %, as with two players). A largest bet (`caps`) is rounded down to a multiple; one below it is refused.
- `allin_threshold` compares what is left of the most an opponent still in can call, for the size really played (after the smallest raise and the caps). Until
  2026-12-30 it counted chips nobody could call.
- Values are per dealt combination of hands (all players' starting ranges, exact card removal).
- Suit isomorphism (`"isomorphism"`, on by default): at a chance node, a card that is the mirror of an earlier
  card under a swap of two suits that fixes the board and every range (e.g. clubs and hearts on Ks8s4s7d with
  suit-symmetric ranges) is not solved: its value is its representative's with the hands' suits swapped (as
  postflop-solver). This is the real game only while hands that are each other's mirror (suit twins: AhKh and AcKc on
  that board) play alike, so every update copies one twin's regrets and sums to the others (`tree::Twins`), in f32 and
  16-bit storage and on the GPU: the gain a reduced tree reports is the gain on the full tree. With and without
  isomorphism the values agree to 7 decimals for the first iterations, and to 1e-3 later (a full tree does not hold its
  twins together, and f32 rounding moves them). Flop trees (the flop benchmark's tree): monotone Ks8s4s 3.5x fewer decisions and
  memory (850k -> 245k decisions), two-tone Ks8s4d 1.7x, rainbow Ks8d4c ~1x. Off with node
  locks (the engine refuses one that treats suit twins differently on a reduced tree) and MCCFR; `lines` through a mirrored card name its representative.
- Regrets and strategy sums are 16-bit by default (`compress`: i16 regrets and u16 strategy sums with one scale per
  decision, as postflop-solver; half the memory of the solver state, same speed; on the river benchmark it converged
  as well as f32: max gain 0.26% vs 0.29% of the pot after 250 iterations, EVs within 0.006 bb), or f32
  (`"compress": false`). MCCFR needs f32 (its default is `"auto"`).

- Payoffs are net: under a tournament model each player's equity when they win nothing of the pot is taken off in f64
  before the f32 payoff table is made (`PayoffModel::new`), as chip EV takes off the stack behind, and added back to
  every EV `Game` returns. Reported EVs are whole equities, to about 1e-5 of the equity.

### Solves from before 2026-12-24: solve these again

Until 2026-12-24 (from the start of the 3-player mode, 2026-12-14) neither of the last two points held. A 3-way solve
**under ICM, tournament ICM, satellite, bounty or FGS payoffs** that started **on the flop or turn** with **suits
reduced** (`isomorphism`, the default) let suit twins drift apart and converged on a wrong answer: measured on 13 boards, 1 to 5 %
of the pot's worth from equilibrium with stacks of about one pot, 2 to 9 % with two to six pots, 26 to 40 % with ten,
while a small part of it was reported; more iterations made it worse. It affects boards where two suits can be swapped (two-tone, monotone, paired and trips flops; turns with two suits
holding the same ranks) with ranges that treat those suits alike. Solve them again.

Right as they were: rivers, boards with no two suits alike (Ks 8d 4c 7h), `"isomorphism": false`, solves with node locks
or MCCFR, and 2-way postflop (`postflop_solve`) under any payoffs. 3-way **chip EV** drifted too, later and less: nothing seen on
flops at 100 iterations, up to 0.06 % of the pot unreported at 300 iterations and 1.2 % at 1,000. A solve that stopped at
the default target (0.3 %) early is right; long, precise ones on such boards are worth solving again.
One more fault went with whole equities: with **bunching** under a tournament model, a solve from the flop or turn on any board was
off by up to 0.16 % of the pot's worth (0.02 % reported; one turn, 1 to 5 folded players), because the bunching model does not keep a
deal's weight from street to street, so the size of what is paid mattered. Net payoffs remove it.
`postflop_load_multiway` and `load` refuse a file saved before the change. Measurements:
`results/3way_icm_baseline_2026-12-24`.

## GPU

`"device": "gpu"` (docs/USAGE.md section 10) runs the 3-player solve on the Apple GPU, or on an NVIDIA one through CubeCL. In theta-postflop:
`gpu_multiway_plan` (the host plan: the tree as flat tables, the pass order behind the `Dispatch` trait, the solve loop
behind `Solver3`; no GPU code), `gpu_multiway` + `gpu_multiway.metal` (the Metal backend), `gpu_df.metal` (the
double-float header), `gpu_multiway_route` (device choice and the CPU fallback: `auto` follows `theta tune`'s measurement of the class `solve/3/<street>/<size by
decisions>/<chipev|icm>/<none|marginal>/<storage>`; not measured, on NVIDIA the GPU from 3,000 decisions, and from 600 after a process's first 3-way solve, else the CPU, said in `run.device_note`) and `gpu_multiway_check` (the tests'
comparisons, generic over the backend). Terminals with at most two hands live use a cheaper formula than those with
three. Payoffs that depend on who beats whom among the opponents (ICM, bounties, FGS) go through the same two kernels with
their part by class (`split_payoff`, the `semi` split above) and then a third, `pairs`, which adds the four masses of
ordered pairs times their weights; one opponent folded, or chip EV: nothing to add, and the kernel does not run
(`results/3way_icm_gpu_2026-12-24`: the sums, their cost, the agreement with the CPU). `cargo run --release -p theta-postflop --features gpu --example gpu3_bench -- label` times it.
Nodelocks and timed unlocks (since 2026-12-25) are tested in double-float on the Mac only; on NVIDIA that run is still owed. Software Vulkan (CI) runs them in
compensated f32 (`THETA_GPU3_DF=0`), because it fails the double-float probe (`results/nodelock_gpu_2026-12-25`).

## Limits

- Memory: 8 bytes per (action, hand) at every decision (4 with `compress`) plus small per-river tables. The solver estimates
  this before allocating and refuses above `memory_limit_mb` (`estimate_only` shows it first).
- Turn trees multiply by ~45 river cards, flop trees by ~2000 runouts. Full preflop ranges (363 / 188 / 145
  combos), one bet size (50%, no raises, cap 1), 16-bit, M3 Pro (`results/engine2_2026-12-14.md`): monotone
  Ks8s4s 0.55 GB and 33 CPU s per iteration, rainbow Ks8d4c 1.9 GB (2.3 GB peak) and 118 CPU s per iteration. The
  monotone flop reached a max gain of 0.68 % of the pot after 50 iterations and 0.195 % after 100 (3,420 CPU s:
  ~5-6 and ~10-12 minutes on an idle M3 Pro); a rainbow flop costs ~3.5x that. Two bet sizes on a rainbow flop: ~11 GB, not practical.
- ICM solves take about 1.4x the CPU of a chip-EV solve of a similar tree (turn benchmarks: 6.1 vs 4.5 CPU s per iteration),
  plus valuing each distinct end state once (ICM, bounties: fast; FGS: slower).
- 4-way: a turn tree costs ~45x a river. Under ICM and bounties the time grows with the square of the ranges: a river with
  350-560 combos a player takes about 16x as long as for chips, one with 50 about 4x (`results/four_way_2027-01-01`). On the CPU only.

## Tests (`tests/correctness.rs`, `tests/save.rs`)

- the fast (chip EV), semi-separable and folded-traverser (ICM, PKO) and general evaluators equal brute force at
  every terminal of a river tree with side pots and random reaches, and the kernels equal the reference kernels
  (before 2026-12-16) there within 1e-6 of the largest value;
- on a river tree with wide ranges (river_srp3's, too wide for brute force) and random reaches, chip EV, ICM and
  PKO: the kernels within 1e-6 of the reference kernels at every terminal; two players: the same bits
  (`kernels_match_reference_wide_ranges`);
- a tiny 3-way river solve gives the same values with the brute-force evaluator; chip EV values sum to
  the pot; best-response gains are real (installing the BR earns them);
- a 3-way turn solve (chance node, card removal across streets) gives the same values and gains with the
  brute-force evaluator, for chip EV and for ICM;
- a third player who folds at once leaves the 2-way game: equal to theta-postflop to ~1e-6 chips; a 2-player
  solve equals theta-postflop's;
- a player all-in preflop (0 behind) never acts and contests only the main pot;
- side pots, uncalled bets, ties (exact stacks, `busted_by`); rake 10% capped, uncontested pots raked,
  rake 0 = no rake;
- ICM / KO / PKO / FGS values sum to the prize pool (+ bounties) at every end (MTT ICM: a share of it);
- a covering player calls an all-in wider under PKO than under ICM;
- Washington caps: no wager over $300 above the street's largest bet, at most bet + 3 raises, whole dollars;
- a 4-way river solves and its chip EV values add up to the pot; the 4-way showdowns equal brute force at
  every terminal (side pots, random reaches, rake, ICM), and deal by deal on random ends (`showdown/four_tests.rs`);
- `estimate_only` reports the size; a solve over `memory_limit_mb` is refused with the estimate;
- node locks: BB locked to always check = BB without bet options (same values); a partial lock keeps the other combos
  learning; `until_iteration` unlocks and continues;
- `lines` reports a turn decision after a dealt card; node EVs add up to the pot; the root's EVs equal the players';
- 16-bit storage gives the same values as f32 to within 1% of the pot;
- suit isomorphism (Ks8s4s7d) gives the same values and gains as the full tree, with fewer decisions;
- a reduced tree's answer written out on the full tree has the gain it reported, and suit twins play the same to the bit
  (`tests/multiway_iso_true_gain.rs`): two-tone, monotone, paired and trips flops and turns, stacks of 1 to 11 pots, every
  payoff model, f32 and 16-bit; the EVs reported are whole equities and add up to the prizes;
- `schema()` lists every top-level key.
- the 2026-12-21 speed changes give the same bits as the code they replaced (`tests/multiway_speed.rs`, and
  `showdown::tests::sweep_u_embedded_rows_same_bits` on random rivers, ranges, reaches and payoffs): routed kernels vs
  routing at every evaluation, one-walk vs two-walk exploitability, hand EVs from the check vs their own walk.
- each lane of the lane kernels against its own single call, and the phases against the node-by-node walk, bit for bit
  (`multiway::river::tests`: random rivers, ranges, reaches and payoffs; a river and a turn, a locked line).

## Credits

Cards, ranges and the evaluator are theta-cards' (they were copies of theta-postflop's until refactor phase 1). Algorithms: Discounted CFR
(Brown & Sandholm 2019), CFR+ (Tammelin 2014), Pluribus (Brown & Sandholm 2019) for the multiplayer
discussion. AGPL-3.0-or-later.
