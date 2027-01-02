# One spot, one tree, one solve command after the flop (F2 and F3)

2 January 2027, for the coordinator, before code. It goes on from [one solver](one_solver_2027-01.md) (A1 to A4) and says what is built next, by whom it is called, in which commits, and what
heads-up keeps for its speed. Counted at main 7aa2eca5d.

## What is there twice

| A postflop spot is described by | for two players | for three and four |
|---|---|---|
| 1 the page's form | `postflopform.js`, `spotform.js` | `multiwaymodel.js` |
| 2 the call | `SolveArgs` (theta-study `spots.rs`, 56 fields) | `Call` (theta-api `multiway/typed.rs`, 50 fields: 27 by the same name, seven or so the same under another: `iterations`, `target_exploitability`, `round_to`, `isomorphism`, `compress`, `memory_limit_mb`) |
| 3 the settings of a session | UPI text and setters of `spots/engine.rs` (`set_board`, `set_sizes`, ...) | none |
| 4 everything filled in | `resolved.rs: Inputs` | **the same one** (A1) |
| 5 what the tree is grown from | `tree.rs: TreeConfig`, chips as f64, one stack | `multiway/tree.rs: TreeConfig`, whole parts, a stack each |
| 6 the file | `inputs` (4), `spot` (2), and the same again in words: `game` | the same |

The trees: two `State`, two `Builder`, two sets of nodes, two `Game`. The betting rules under both are one (`betting_rules.rs`), and so are, since A2, a decision's numbers in a file.

## What there is once

```rust
/// What somebody typed: the arguments of `postflop_solve`, and a file's `spot`. Nothing is built from it but a Spot.
struct SpotCall { board, pot, players: Vec<PlayerCall>, bets, .. }
struct PlayerCall { seat: Option<Seat>, stack: f64, range: RangeCall, invested: Option<f64>, sits_out: bool }

/// Everything filled in, by player in the order they act: today's `resolved::Inputs`. The solver is built from it, the file holds it, a solve again reads it.
struct Spot { tree: Tree, hands, rake, payoffs, bunching, blinds, dealt_in, seats }

/// `Spot::tree` counted in whole parts of a chip: what the one builder reads. Made by `Tree::counted`, nowhere else.
struct TreeConfig { board: Board, parts_of_a_chip: i64, pot: Amount, stacks: Vec<Amount>, bets: Vec<[StreetSizes; 3]>, limits: Limits<Amount>, allin_threshold, allin_commit, runout_rules, sits_out }

/// How it is kept in memory; no answer depends on it but by rounding.
struct BuildOptions { storage: KeptIn, isomorphic: bool, dead_rivers: bool, pio_rounding: bool }

enum Node { Decision(NodeBox<Decision>), Deal(NodeBox<Deal>), End(End) }
/// 12 bytes. What it pays is a row of the game's table of ends.
struct End { payoff: u32, river: u32, still_in: Players }

struct Game { spot: TreeConfig, root: Node, hands, ends: Ends, method: Method, rounds: u32, checks: Checks, notes: Notes }
```

- Two players count a chip in millionths already (`Amount`), so one `TreeConfig` in whole parts is no change to them: 1,000,000 parts always.
- `Decision` is today's two-player node: rows in arenas, one shared list of actions, rare things (nodelock, hands held, bonuses) behind one pointer. Three and four players get it and lose
  their own; what only they have (`work`, suit twins by decision, predictions beside the row) goes behind the same pointer or beside the tree.
- `Deal` is today's two-player one, with mirrors and shared rivers; shared rivers and dead-card rivers say that they take two players.
- `theta-pio` names nodes in about 500 places. It gets `Game::chips_at(&End) -> EndChips { folder, pot, invested: [f64; 2] }` and goes on as it is.

**One walk grows the tree**, in the form and by the names of [the preflop trees](one_preflop_tree_2027-01.md) (theta-preflop-stop-0101): `grow(&TreeConfig, &mut impl Grower)` goes through the rules and
tells a `Grower` of each decision, deal and end. Growers: the builder, the count of a tree before it is built (`TreeCount`), and whatever asks what is offered without a tree. The type of
the tree is not shared with the flop's other side: before the flop a tree is a list of nodes with numbers; after it a walk goes down through nodes that lie in memory in the order they are
met, and a flop has millions.

**One limit of raises.** `Spot` has `raises_per_street: Option<u32>` (after the first bet; None: no limit) in place of `bets_and_raises_per_street` beside `caps.max_raises`, and the call one
name in place of `cap` beside `caps.max_raises_per_street`. theta-game-limits-1231 reads the two as one already (`raise_limit`).

**"The same spot" is a question to the spot.** `Spot::fingerprint()`: everything that changes an answer and nothing else, which is what a file's fingerprint has of the list today
(`theta_runtime::answers`). Three ask it: the file; the solve cache, whose key is that, the method and the target; and the operation `spot_fingerprint`, by which the app marks a result its form no
longer fits. The last two compare the call's words today, filled in by the schema and with lists of names to leave out (`cache.rs: canonical`, `NOT_THE_SPOT`, `WRITES`), so a range typed another way is another
spot. A form that is not a spot yet (a field empty or refused) has no fingerprint, and the app says "changed".

**What a page of the app holds** (F6): one `SpotCall`, typed by the operation's schema (`types/operations.d.ts`), and what is only about showing it: bb or chips, which player's range is open. It is
what is kept, what is sent and what a file gives back as `spot`, the same JSON each time. A page for two players and one for more then differ by what they draw. What the program filled in comes back in
the answer (`inputs`) and is shown, never kept as typed.

## What heads-up keeps for its speed

Its showdown core, the ends of a river in one sweep, 16-bit, compact and shared rows, dead-card rivers, its rule which decisions go to threads, and its walk. **The two walks are not
joined here.** They read one tree afterwards, which is what joining them needs; whether three and four go through the fast walk is decided after that, by a throwaway and its times
([one loop](one_loop_2027-01.md)).

One thing could cost it time: an end's payoff read from a table instead of from the node. It is tried first, alone, before anything is moved (commit T0). Limit for every commit: release build,
old and new in turn, 14 runs, the fastest within 1 %; where the clock swings more, the count of instructions.

## Commits

Each lands alone, full suites, the same answers to the bit unless it says otherwise.

**The tree (F2)**

| | What | Callers that change | What moves |
|---|---|---|---|
| T0 | a throwaway: two players' ends by a table; river, turn, flop in f32, 16-bit, compact | none | a stop if slower |
| T1 | one `TreeConfig` and one `Caps`, in whole parts; `pio_rounding`, suits and storage are `BuildOptions` | 179 files name the type, most of them tests: a helper `TreeConfig::for_two(board, pot, stack)` and a script, as a commit of its own | nothing |
| T2 | one `State` and one walk, `grow`, with its growers; `raises_per_street` | both builders, the counts of `estimate.rs` | the name in a file's list |
| T3 | ends by the table for two; one `Node`, `Decision`, `Deal` | the two walks, `save.rs`, 149 places of the GPU plans, theta-pio by its view | bytes of a tree, so the memory an estimate says |
| T4 | one builder; one reader and writer of files (`save.rs` and `multiway/save.rs`, `of_two` and `of_many`) | | nothing |
| T5 | one `Game`; nodelocks by F1's type | theta-study, theta-api, theta-play, realize | nothing |

T3 and T5 need the Mac: the host plans of both kernel families read these nodes. No kernel changes.

**The command (A5)**

| | What | What moves |
|---|---|---|
| C1 | an open spot holds `Engine::Theta(Game)` or `Engine::Pio(session)`. Theta's game is built from the `Spot`, no UPI text between; the 40 or so places that send text stay for Pio's algorithms and the `upi` operation | nothing |
| C2 | `SpotCall` is the one call; the cache and `spot_fingerprint` ask the `Spot`; a pot of three or four opens under a handle as one of two does. `postflop_node`, `_lock`, `_locks`, `_save`, `_close`, `_resolve`, `_study` take it; what a number of players cannot do is refused by `support.rs` with the reason | the answers of three and more are a two-player spot's, by player; every key of the cache |
| C3 | the two `_multiway` names go: a call with one is refused in one sentence that names the new one. Command line, app, docs, agents' skill, MCP | names |
| C4 | a file's `spot` is a `SpotCall`; `game` goes, as `inputs` says it in words already | the file; old samples refused as before the first release |

**One description before the flop too (F3)**

| | What |
|---|---|
| H1 | the parts a hand and a spot share are one type each, read and written by one function: rake, payouts and bounties, FGS's next level, blinds and ante, a street's sizes, caps. Today `theta-save/inputs.rs` and `resolved.rs` have their own `Rake`, `BountyForm`, `NextLevel`, `Caps`, `Tree` |
| H2 | the flops a preflop solve plays (`realize.rs`, `realize3.rs`, which fill their `TreeConfig` themselves) are `Spot`s, made by the one function that makes a flop from a hand |

The hand itself is there once already: a new solve makes the list, both engines are built from it (`theta-save/src/setup.rs`) and its file holds it. H1 waits for nothing; F4 (the rules of betting)
meets it at the sizes and caps.

## What could go wrong without a word

- **A spot built otherwise than its file says.** One path only: a new solve is built from the list its file will hold. The test: every recorded case solved from the call and from its file, bit for bit.
- **A player's row under another player's name** in three and four. `players_in_any_order.rs` and `acting_order.rs` hold it; C2's answers go through them.
- **An estimate that counts another tree than is built.** The counts go through T2's one way too; `meta_bytes` is checked exactly in every debug build.
- **A refusal lost** where two functions become one. `support_tests.rs` has the whole table of questions; its answers are compared before and after.

## To decide

1. **Does `postflop_solve` still take `oop_range`, `ip_range` and `stack`?** I would drop them: one form, `players`, for every number. It touches every recorded call, test and example; a script
   does it in a commit of its own. The other way is a second form for ever.
2. **Answers by player as a list** (`players: [{seat, ev, ..}]`) in place of `oop` and `ip`. I would do it in C2 for three and more and for two in C3, with the app in the same landing; so with F6.
3. **Order.** T0 and T1, then C1 and C2, then the rest. The names that the file freezes (C2, C4) are then early, and the nodes, which no user sees, late.
4. `nodelocks` (A4's file part, written) lands before all of this, as agreed.
