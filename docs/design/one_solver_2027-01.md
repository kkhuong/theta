# One postflop solver for two, three and four players

Design, 1 January 2027; no code yet. The owner: "We shouldn't be having two separate things", and "care must be taken for heads up".
Measurements: [results/one_solver_2027-01-01](../../results/one_solver_2027-01-01/README.md). "Two-player" is two players left in the pot.

**In short.** The two solvers hold the same game twice: settings, file, locks and tree differ mostly because they were two programs once. On the same
two-player spot they need the same memory and nearly the same rounds, and the general one takes 3.2 to 3.8 times as long in f32 on a river or turn, 2.2 to 2.3 times in 16-bit (a flop: 2.6 to 2.9, and 2).
Three quarters of its work is at the ends of hands. With the two-player showdown core under its loop it is at 1.4 to 1.7 and 1.2 to 1.4 times. So: one game, one
file, one tree; a showdown core for each number of players; the loop last, and only if the remaining 20 to 70 % go.

## 1. The map

Lines are without test modules. "History" means: no reason in poker or speed was found.

| Job | Two-player | General | Differs because |
|---|---|---|---|
| Betting rules | `betting_rules.rs` (413), both use it | | done; the menus: theta-one-bet-menu-0101 |
| Tree | `tree.rs` 2,780 (with its storages) | `multiway/tree.rs` 965 | history. Amounts are f64 chips there, whole parts of a chip here. Ends: two kinds with their chips there; here one kind with a number into a payoff table, which takes side pots |
| Settings, in words | `inputs.rs` 344 | `multiway/inputs.rs` 165 | history |
| The spot's list | theta-study `resolved.rs` 710 | theta-api `multiway/inputs.rs` 391 | history; poker only for `invested` (side pots from before the board) |
| File | `save.rs` 1,200 | `multiway/save.rs` 699 | history: one container, one record, other flags and another order of its parts. theta-no-doubles-0101 already takes about 400 lines of both |
| Words of a file | `file_words.rs`: `TwoPlayers` | `Many` | history |
| Storage | f32, 16-bit, compact, compact with sums, last iterate | f32, 16-bit, last iterate | speed (8-bit river rows and shared rivers are tied to the two-player kernel); the 16-bit row itself is there twice: history |
| Nodelocks | `NodeExtra`, whole-node lock, frozen hands | `Lock` | history; frozen hands and the whole-node lock are Pio's. A changed lock starts the averages again there, not here |
| Method | `CfrVariant` (14) | `Algorithm` (13) | history: ten are the same method |
| The run, its checks | `run.rs`, `convergence.rs`, `gains.rs` for both | | done |
| Payoffs | `payoff.rs` 361 | `multiway/payoff.rs` 366 | history: two players are a case of the general table |
| Suit twins | `twins.rs` for both, `symmetry.rs` | `multiway/twins.rs` 94 | the check is one; the trees it walks are two |
| Folded players' cards | `bunching.rs`: marginal, separable, exact | `multiway/bunching.rs` 120: marginal | mathematics: the other two weigh pairs of hands |
| Showdown | `sweep.rs`, `lanes.rs` 990 | `showdown.rs`, `lanes.rs` 2,600 | **poker**: one opponent's range is one sweep; two need the cards they block each other |
| The walk | `fast.rs`, `river.rs`, `variants.rs` 3,200 | `solver.rs`, `river.rs` 2,650 | **speed**, half of it: see the measurement |
| Measuring walks, EVs | `measure.rs`, `node_values.rs`, `br_install.rs` | in `solver.rs` | history |
| Graphics cards | 13,700 | 8,000 | **speed** and the showdown |

**What only one can do.**

| | Has it | The other |
|---|---|---|
| dead-card rivers, runout menus, donk sizes, sizes by raise, `allin_commit` | two | gets them with the one tree (the menus with theta-one-bet-menu-0101) |
| several open spots, `postflop_node`, `postflop_lock` and the other operations on an open spot | two | gets them with one operation (section 2, and question 1) |
| pruning | two | possible after the loop; not before |
| exploit, WHY, values against groups of hands | two | against one named opponent at a time; needs the showdown core to take that. After the release |
| trust the read, compact storage, exact bunching, CPU + GPU on one solve | two | no: section 5 |
| nodelocks in 16-bit | more | two players get them with the one lock |
| own stacks, side pots, a player who is all-in already | more | no use with two: the smaller stack counts |
| MCCFR, the evaluators `general` and `brute` | more | question 2; the evaluators become tests' referees |

## 2. The target

```rust
struct Game { tree: Tree, players: Vec<Player>, ends: Ends, storage: Storage, method: Method, rounds: u32, /* notes, trust .. */ }

enum Node { Decision(Decision), Deal(Deal), End(End) }
/// Where the hand ends: which row of payoffs, and which river's order of hands (none: all folded but one).
struct End { payoff: u32, river: Option<RiverId>, still_in: PlayerSet }

/// Chosen once, when the game is built.
enum ShowdownCore { TwoPlayers(..), ThreePlayers(..), FourPlayers(..) }
impl ShowdownCore {
    /// What each of the player's hands is worth at every one of `ends`, which share a board.
    fn values(&self, ends: &[EndToValue], player: usize, out: &mut [f32]);
}
```

- **The number of players is known when the program runs.** Measured: fixing it at build time gains nothing outside the kernels. Inside a kernel it is fixed by which kernel it is.
- **The core takes a list of ends, never one.** Both fast ways share work between ends of a board (several at once; a fold and a call in one sweep).
  One end at a time is the interface `multiway/showdown.rs` has today, and would keep two players at 1.3 times or worse.
- **Amounts are whole parts of a chip** in the tree, as the general solver has them and as the two-player betting rules already count inside. A third of a chip stays exact.
- **Where the heads-up fast path sits:** in `ShowdownCore::TwoPlayers`, in `Storage` (compact and shared rivers exist for two players and say so), and, until the last
  chapter, in its own walk over the same tree. Its GPU kernels read the same tree through the plan they have.
- **Features** reach a solved game by `Game::lock_decisions` and `Game::open_decision` (theta-solver-core-0101), with lists by player instead of pairs.
  Asked of that session; its answer is open.

**One file.** Kind "postflop", `players`: a list, 2 to 9. One list of inputs: the two-player one with `invested`, `sits_out` and stacks by player;
one record with one set of flags; one `method`; `results.gains` by player; players by seat. Kind "multiway" goes. It must be in before the freeze. The rows of
the freeze check (`format_freeze_2027-01.md`, branch theta-format-freeze-check-1231) then need doing once.

**One operation.** `postflop_solve` takes `players` (2 to 4, each with seat, stack, range, bets); `postflop_load` opens every file; the two `_multiway` names go.
- A player learns one page of settings; a third player is a row more, and the page says what changes: no proof of near-equilibrium from a small gain.
- An agent has one schema and one set of follow-up calls. What a number of players cannot do is refused with the reason (`support.rs` has that list).
- The app keeps its two pages until the owner goes through them; both call the one operation.
- The hard part: two-player spots talk to the solver through theta-pio's text commands (`spots/engine.rs`), the general ones directly. A spot has to hold a `Game`; Pio's
  commands stay for Pio's own algorithms.

## 3. The order

Each about a day, each useful alone. Before any: theta-no-doubles-0101 and theta-one-bet-menu-0101 on main. Lines are what goes, net, estimated.

| # | Landing | Touches | Lines |
|---|---|---|---|
| 1 | **One method:** one enum of update rules, one `support.rs` question. Both walks translate it | kernel.rs, method.rs, support.rs, multiway/solver.rs, file_words.rs, resolved.rs | -200 |
| 2 | **One list of inputs** and its settings of a tree, by player | inputs.rs, multiway/inputs.rs, resolved.rs, api multiway/inputs.rs | -350 |
| 3 | **One record, one file kind**, one `Index`, one reader of words | save.rs, multiway/save.rs, file_words.rs, theta-runtime's list of kinds | -450 |
| 4 | **One contents:** target, results, locks, what was typed | contents.rs, api multiway/saving.rs, typed.rs | -200 |
| | *the format can be frozen here* | | |
| 5 | **One operation** (if the owner says yes), in two landings: a spot holds either game; then the names | spots.rs, engine.rs, api postflop, the app's two calls, skill, docs | -400 |
| 6 | **One nodelock**, 16-bit too, averages start again in both | tree.rs, multiway/tree.rs, locks.rs, lock_error.rs | -150 |
| 7 | **One 16-bit row** (`packed_rows.rs`). Hot: timed | tree.rs, multiway/tree.rs | -120 |
| 8 | **One payoff table:** two players as a case of the general one | payoff.rs, multiway/payoff.rs, fast.rs `Pay` | -250 |
| 9 | **One tree**, in three landings: whole amounts in the two-player builder; one builder; one `Node` | tree.rs, multiway/tree.rs, every reader: about 1,500 lines name a kind of node, 518 of them in theta-pio | -900 |
| 10 | **The showdown core** as one interface, with the two-player core in it: the general loop on two players goes from 3.6 to about 1.6 times | showdown.rs, sweep.rs, lanes.rs | 0 |
| 11 | *After the release:* **the loop.** Ends in batches for two players; rows kept per thread. Lands only at 1.00 within noise; else the two-player walk stays, over the same tree, and the general one is its referee in the tests | fast.rs, river.rs, multiway/solver.rs, multiway/river.rs | up to -2,500 |

1 to 4 before the freeze in mid January. 5 before the release, because people and agents learn the names. 6 to 10 can come before or after it.
Landings 7 to 10 touch what the 3-way and 4-way sessions change now: after they have landed.

**The proof, the same for each:** the two-player strategies and gains to the bit (`pinned_answers.rs`, `pinned_trees.rs`, and `cpu_speed`'s fingerprint over river, turn
and flop in every storage); 3-way and 4-way the same; `one_solver_bench` and `cpu_speed` before and after, 1 and 4 threads, medians within noise. 2 to 4: every stored
file is recorded again and must give the same answers; the fingerprint of a game may change once, in landing 3. 9: both builders on the 300 random menus of
`tests/betting_rules.rs` before one of them goes. GPU landings need the Mac's run.

## 4. Risks

- **A wrong answer without an error.** Where: an amount rounded in another place (9), a lock that no longer starts the averages again (6), a payoff table with winner and
  tie swapped for one player (8). What notices: the comparisons to the bit, and `reference/`, which shares no code.
- **Memory.** One `Node` must not be larger than the two-player one: a flop holds millions. Today both take the same memory to 1 %; `pf_mem` before and after 9.
- **theta-pio reads the two-player tree in 518 places.** Landing 9 keeps a two-player view of a node (`folder`, `pot`, `invested`) so that it does not change with it.
- **Crowding.** Seven sessions are in these files. No landing here starts before its files are free; each is one branch of one day.
- **The freeze slips or this does.** 1 to 4 are four days of work with nothing to spare for surprises. If only one fits, it is 3 with 2.

## 5. What stays apart

- **The showdown kernels** for two, three and four players: different mathematics, and where the time goes.
- **The GPU kernels:** about 21,700 lines, each fast for its showdown. They share the plan's rules, not their code.
- **Compact storage and shared rivers:** built on one river deal seen by two ranges.
- **Exact and separable bunching:** weights of pairs of hands; with three players, of triples.
- **Trust the read:** its promise (a better worst case) is a two-player result. With more players it would be a knob without that meaning.
- **The meaning of the accuracy.** One measure and one rule (the largest gain), two sentences: with two players a small gain shows a strategy near equilibrium; with
  more it shows only that nobody gains much alone.
- **Pio's algorithms** (theta-pio) and **the reference solver** (tests): apart on purpose.

## 6. For the owner

1. One operation `postflop_solve` for two to four players, and the two `_multiway` names gone before the release? Recommended: yes.
2. May MCCFR go from the general solver? It samples hands, was behind the normal way beyond a rough answer when measured (December 2026), and has exceptions in
   the file, the suits, the storage and bunching. Recommended: yes, before the freeze, or its random state is in the format for good.
