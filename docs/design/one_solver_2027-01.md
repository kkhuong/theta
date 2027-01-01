# One postflop solver for two, three and four players

Design, 1 January 2027, second version; no code yet. The owner: "We shouldn't be having two separate things", then: "please prioritize this. 1 solver loop. Not
two." Measurements: [results/one_solver_2027-01-01](../../results/one_solver_2027-01-01/README.md).

**Words.** A *two-way pot* has two players left, however many were dealt in. A *heads-up game* has two dealt in. Both use the two-player showdown core; section 2 says what differs.

**In short.** The loop that stays is the two-player one, grown from one opponent to a list of opponents. Tried in a throwaway copy, at two players: the same bits in f32, 16-bit and
compact on a river, turn and flop, and the same time within noise. The other way, heads-up on the general loop, costs 3.2 to 3.8 times the time in f32 today, and 1.4 to 1.7 times even
with the two-player showdown core under it. Six landings to one loop on the processor, before the release. Each graphics card kernel keeps its own walk: that is not one loop yet.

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
| several open spots, `postflop_node`, `postflop_lock` and the other operations on an open spot | two | gets them with one operation (question 1) |
| pruning | two | comes with the loop, to be tested first |
| exploit, WHY, values against groups of hands | two | possible against one named opponent at a time; after the release |
| trust the read, compact storage, exact bunching, CPU + GPU on one solve | two | no: section 5 |
| nodelocks in 16-bit | more | two players get them with the one lock |
| own stacks, side pots, a player who is all-in already | more | no use with two: the smaller stack counts |
| MCCFR (question 2), the evaluators `general` and `brute` | more | the evaluators become tests' referees |

## 2. The target

### A spot

- **Two numbers, never one guessed from the other:** `players` (in the pot, a list in the order they act after the flop) and `dealt_in` (at the table).
- `players: [{seat, stack, range, bets, invested}]` for two to nine, in calls, answers and files; answers name the seat. Two players without seats are OOP and IP.
- Seats: a heads-up table is BTN and BB. So SB against BB is always a fuller table.

| | first of the two before the flop | first after it | folded cards, dead money |
|---|---|---|---|
| heads-up game: BTN, BB | BTN | BB | none but antes |
| two-way pot, BTN against BB | BTN | BB | yes |
| two-way pot, SB against BB | SB | SB | yes |

- **Who acts first is reckoned for a street, in one function:** `acting_order(street, seats, dealt_in, dead_small_blind)` in theta-cards. "In position" is never stored with a player.
  After the flop the order stays the same to the river, so the solver's list of players is that order and the solver itself asks nobody.

**Who decides it on main today** (read in the code; the two marked * also tried):

| Place | By | Right? |
|---|---|---|
| `betting.rs` `first_after_flop`, `postflop_place`, `button` | places and number dealt in | yes, all three cases: this one moves to theta-cards |
| `tree.rs` `in_position`, `tree/custom.rs` `is_in_position` | the button's place | yes; two more copies |
| `realize.rs`, My Hands `two_way_flop`, `nash`'s `order_after_flop`, the app's `preflop.js` and `simspre.js` | `postflop_place`, or its answer | yes; nobody was found who carries an order over from before the flop |
| Play `rules.rs`, `exact.rs`; histories `sites/mod.rs`, `writer.rs` | the button | yes |
| `icm.rs` `in_order` * | places and number | yes; a wrong order is refused |
| `positions.rs` `after_flop`, `positions.js` `afterFlop` | the name alone | wrong for a heads-up SB, as their comments say; right once that seat is BTN |
| `postflopform.js` `potFields`, `potSeats` * | `afterFlop` | a heads-up SB against BB becomes SB first: **wrong** today |
| `multiway/put_in.rs` `Table::named` * | `after_flop` | players listed in another order than their seats act: **taken and solved as listed**, without a word (BB before SB of 8, SB before BB of 2) |
| `postflop_solve`'s `seats: {oop, ip}` * | as typed | **BTN as OOP against BB of 8 is solved** without a word; so are both orders heads-up |
| `gains.rs` | | decides nothing; its comment names the heads-up seats the old way |
| `spots/bunching.rs` | 8 dealt in where nobody says | SB against BB is then a fuller table: right by the new names |

The one function ends this kind of fault: a call names seats, Theta puts them in order, and an order that contradicts them is refused. The three cases are its tests, and go through
every way in: a call, an opened file, the app's form, a flop from a preflop solve, a hand history.

### The solver

```rust
struct Game { tree: Tree, players: Vec<Player>, dealt_in: usize, ends: Ends, storage: Storage, method: Method, rounds: u32 }

enum Node { Decision(Decision), Deal(Deal), End(End) }
/// Where the hand ends: which row of payoffs, and which river's order of hands (none: all folded but one).
struct End { payoff: u32, river: Option<RiverId>, still_in: PlayerSet }

/// The reaches of everybody but the player whose values are worked out, in the order they act.
struct Opponents<'a> { reach: [&'a [f32]; MOST_OPPONENTS], count: usize }

/// Chosen once, when the game is built.
enum ShowdownCore { TwoPlayers(..), ThreePlayers(..), FourPlayers(..) }
impl ShowdownCore {
    /// What each of the player's hands is worth at every one of `ends`, which share a board.
    fn values(&self, ends: &[EndToValue], player: usize, out: &mut [f32]);
}
```

- **The loop** is `fast.rs` and `river.rs`: down through the decisions, all ends of a river together, up again. It knows no number of players; `Opponents` is a list.
- **The number of players is known when the program runs.** Measured: fixing it at build time gains nothing outside the kernels.
- **The core takes a list of ends, never one.** Both fast ways share work between ends of a board.
- **Heads-up's fast path** is the two-player core and the two-player storages (compact, shared rivers), which say that they take two.
- **The ways to update** (DCFR and its kin) are numbers given to the loop. A method that needs a walk of its own goes: question 2.
- **Features** reach a solved game by `Game::lock_decisions` and `Game::open_decision`, which will take lists by player (agreed with theta-solver-core-0101).
- **One payoff** settles what is counted twice today: chips in whole parts, an uncalled bet given back, the odd chip, the rake's rounding, a pot won by a fold raked or not.

**One file.** Kind "postflop", `players`: a list, 2 to 9. One list of inputs: the two-player one with `invested`, `sits_out` and stacks by player;
one record with one set of flags; one `method`; `results.gains` by player; players by seat. Kind "multiway" goes. It must be in before the freeze. The rows of
the freeze check (`format_freeze_2027-01.md`, branch theta-format-freeze-check-1231) then need doing once.

**One operation.** `postflop_solve` takes `players`; `postflop_load` opens every file; the two `_multiway` names go.
- A player learns one page of settings; a third player is a row more, and the page says what changes: no proof of near-equilibrium from a small gain.
- An agent has one schema and one set of follow-up calls. What a number of players cannot do is refused with the reason (`support.rs` has that list).
- The hard part: two-player spots talk to the solver through theta-pio's text commands (`spots/engine.rs`), the general ones directly. A spot has to hold a `Game`; Pio's
  commands stay for Pio's own algorithms.

## 3. The order

First theta-one-bet-menu-0101, theta-multiway-walk-0101 and theta-four-way-0101 land: they change the same files. Each line is one landing.

| # | To one loop | Two-player answers | 3 and 4 players |
|---|---|---|---|
| 1 | **The walk takes a list of opponents** (the experiment, made clean) | to the bit | untouched |
| 2 | **The showdown core** as one interface over lists of ends, all three cores behind it, both loops calling it | to the bit | to the bit |
| 3 | **One decision, one deal, one row, one nodelock:** the general tree is built of `tree.rs`'s parts; 16-bit rows and locks once | to the bit | to the bit but for 16-bit rows |
| 4 | **Ends by a payoff table** for two players too; amounts in whole parts | to the bit for whole chips; else the last digits | to the bit |
| 5 | **The loop:** three and four players go through the two-player walk; `cfr_node`, `multiway/river.rs`'s walk and the general update go | to the bit | last digits differ: sums are f64 there and f32 here. Recorded again, gains and EVs compared |
| 6 | **The measuring walks** (accuracy, EVs, best responses) the same way; the rest of `multiway/solver.rs` goes | to the bit | as 5 |
| | *One loop on the processor. About 3,500 lines gone by 6 (estimated)* | | |
| 7 | **The one form:** `players` with seats, `dealt_in`, `acting_order`, one list of inputs, one file kind, answers by seat, names of settings once | the same | the same |
| | *The file format can be frozen here* | | |
| 8 | **One operation**, in two landings: a spot holds a `Game` without Pio's text commands between; then the names | the same | the same |
| 9 | One builder of trees; one enum of methods, if not done by 5 | to the bit | to the bit |

**How long.** Writing and testing one of these is a matter of hours for me: the experiment behind 1 took under an hour. What sets the pace is two readers, the train and the Mac's run
for each. At one landing a day, **one loop stands six days after the three neighbours have landed**, and 7 two days later. 7 touches other files than 4 to 6 (`inputs.rs`, `save.rs`,
theta-study, the app), so a second session could do it beside them, after 3; otherwise the freeze in mid January waits for it.

**The proof for each:** `pinned_answers.rs` and `pinned_trees.rs`; `cpu_speed`'s fingerprint on river, turn and flop in f32, 16-bit, compact and low memory; times before and after, 1 and 4
threads, in turn; 3 and 4 players no slower; CPU against GPU on both kernel families, and the Mac. The old walk stays in the tests of its landing and goes with the next.

## 4. What could break it

- **Three players get slower.** Not measured: the two-player walk with the three-player kernel. Their cost is mostly the kernel, which stays. To be tried before 2 lands.
  If it is slower, the loop lands for two and the reason comes to the owner.
- **Three players settle elsewhere.** With more than two, a last digit can lead to another strategy of the same quality (no single equilibrium). So 5 compares gains and EVs, not
  strategies. Suit twins must be kept equal there, or a reduced tree's gain is wrong: the general walk ties them at each update, the two-player one after each round.
- **16-bit rows** round at random, seeded by the row: 3 has to keep the two-player way; the general one's bits change.
- **The graphics cards.** Both host plans (two-player and three-player) read the trees that 3 and 4 change. Their kernels are two walks of their own and stay so;
  one of them for all would be another project. No card here: every one of 2 to 6 needs the Mac.
- **theta-pio names tree nodes in 518 lines** and has its own walks. 3 and 4 keep a two-player view of an end (`folder`, `pot`, `invested`) for it.
- **A wrong answer without an error:** a payoff with winner and tie swapped for one seat (4), a lock that no longer starts the averages again (3). The bits and `reference/`, which
  shares no code, are what notices.
- **Crowding.** Seven sessions are in these files. If a neighbour is late, 1 can go ahead; 2 and 3 cannot.

## 5. What stays apart

- **The showdown kernels** for two, three and four players: different mathematics, and where the time goes.
- **The GPU kernels:** about 21,700 lines, each a walk of its own, fast for its showdown. They share the plan's rules, not their code.
- **Compact storage and shared rivers:** built on one river deal seen by two ranges.
- **Exact and separable bunching:** weights of pairs of hands; with three players, of triples.
- **Trust the read:** its promise (a better worst case) is a two-player result. With more players it would be a knob without that meaning.
- **The meaning of the accuracy.** One measure and one rule (the largest gain), two sentences: with two players a small gain shows a strategy near equilibrium; with
  more it shows only that nobody gains much alone.
- **Pio's algorithms** (theta-pio) and **the reference solver** (tests): apart on purpose.

## 6. For the owner

1. One operation `postflop_solve` for two to four players, and the two `_multiway` names gone before the release? Recommended: yes.
2. May the methods go that need a walk of their own: MCCFR (3 and more players) and the scale-invariant one (`iro-prm+`, `ireg-prm+`, which nothing offers)? Neither was better than DCFR when
   measured in December, beyond MCCFR's first rough answer. Recommended: yes; with them there would be one loop and two more beside it.
3. Trust the read has two walks of its own, for two players (`rnr_walk.rs`, 530 lines). Recommended: it stays, as a feature's walk, and is not counted as a solver loop.
