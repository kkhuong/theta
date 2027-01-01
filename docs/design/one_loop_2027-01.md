# One solve loop: the fast two-player walk for any number of players

A chapter of [one solver](one_solver_2027-01.md), 1 January 2027; no code yet. Measured and tried: [results/one_solver_2027-01-01](../../results/one_solver_2027-01-01/README.md).

**The loop that stays** is `fast.rs` and `river.rs`. It goes down through the decisions, values all ends of a river together, and comes up again. It gets a list of opponents
instead of one. Tried at two players in the update walk: the same bits, the same time within noise. Not tried: three and four players through it.

## What assumes two players, and its general form

| Where | Today | General form |
|---|---|---|
| `walk`, `walk_nodes`, `zero_opponent`, `river::walk` | `reach_o`, one reach | `Opponents`: a list in the order they act (tried) |
| the opponent is `1 - trav` (`deal`, `fold_into`, `showdown_into`, `opponent_swap`) | | a player's place in that list; in the two-player core `1 - player` stays |
| "the opponent never comes here" | his reach is 0 | any opponent's is 0: then the hand is worth 0 to us (tried) |
| a deal takes the card out of both reaches | | out of every reach |
| a card's weight `1 / (52 - board - 4)` in the tree | | `- 2 x players`; the number of players is the tree's |
| ends: `Fold {folder}` and `Showdown`, chips at the node | | `End`: a row of the payoff table, the river, who is still in. Side pots and prizes are in the table |
| an opponent's fold ends the hand | | only when one player is left; else the walk goes on with that opponent folded: the cards still count, so the reach stays in the list |
| `Pay::fold`, `Pay::showdown`: win, lose, tie | | the core makes its weights from the payoff table once, when the game is built (today's `Route`) |
| `fold_call`: our fold and our call in one sweep | | a job with two ends; a core that can't share them values two |
| `Showdown.items`: both players' hands by strength, per river | `[_; 2]` | a list by player; the three- and four-player cores read the order from it |
| jobs of a river, up to four at once | one reach a job | a reach per opponent; each core says how many it takes at once, and a job goes only with jobs of the same kind of end |
| phases on the river only | | also on the turn and flop where a core gains by it (three players today) |
| which decisions are split over threads: by street | | by work, as the general walk does, for three and more. **Two players keep their rule** |
| twins: tied after each round, to the mean | | kept for two. For three and more: tried both ways (the general walk ties at each update, to the first twin), as an untied twin grows there |
| folded players' cards: weights a board, for pairs of hands | | marginal for any number; exact and separable belong to the two-player core |
| the bonus on an action, locks, 16-bit and compact rows | by decision | as they are: they know no number of players. Compact and shared rivers say they take two |
| a round: player 0, then 1 | | every player in turn |

## Phases everywhere, or on the river alone

The session of theta-multiway-walk-0101 proposes the phases (down, all ends of a street together, up) as the only form of the walk. Its branch does so for three players on every street.

- **For it:** no second, node-by-node form beside them. A subtree that is too large hands its children over, each as a walk of its own; `fast.rs` does that on the river already
  (a river over 256 action rows goes node by node and asks again at each child).
- **Open for two players:** before the river their ends are few and their decisions are split over threads; phases there are not built and not timed. So the throwaway does the river
  first with the walk as it is, and tries phases on the turn and flop after that, as a step of its own.
- **What two players bring along:** in compact storage a river's rows are one shape with each card's numbers, lent to the walk a card at a time; dead-card rivers are left-out cards with
  nothing to swap; pruning and the predictive methods do not go through the phases today.
- **Must not get lost:** where an opponent never comes, our own decisions below still learn (`zero_opponent`, and the head of `cfr_node`).
- **The node-by-node walk stays in the tests** as the reference the phases are compared with, bit for bit, in both solvers' tests. It leaves the program, not the tests.

## What comes in from theta-multiway-walk-0101

- **A walk stops at our own fold** where that settles what we lose. Two players have it by themselves: there a fold ends the hand. One question in the walk, `settled_for(player)`.
- **All-ins before the river priced once a board, and kept between rounds.** They are ends that wait for cards, so they are a third kind of job beside showdowns and folds, and
  live behind the showdown core. Two players could gain by them too; that would change their last digits, so it is **not** part of this. A later trial, with the owner's word.

## One walk that learns or measures

Today: `walk`, `br_walk` and `river.rs`'s two of each; the general solver has `cfr`, `values`, `values_both` and its river. One walk with a purpose chosen outside the hot rows:

```rust
enum Purpose<'a> {
    /// Everybody plays the current strategy; the player updates regrets and averages.
    Learn(&'a UpdateRule),
    /// Everybody plays the average; the player's values by it, by the best response, or both in one walk.
    Measure { average: bool, best: bool },
}
```

Going down, it says which strategy is played; coming up, what a decision of ours does with its rows. In between nothing differs. `both` halves an accuracy check of two players if their
bits allow it (not tried; else they keep two walks of it). An enum checked once a decision, not once a hand.

**A walk of its own stays for:** MCCFR (samples hands), trust the read, the values against groups of hands, and the scale-invariant method that nothing offers.

**MCCFR** goes through the same tree, ends, payoff table and locks with its own walk (`es` in `multiway/solver.rs`, about 80 lines). What it can't do stands in `support.rs` and nowhere
else: no 16-bit rows, no last iterate, no folded players' cards, no left-out suits. Its random state is `method.random_state` in the file. Two players: it runs today (river: gains of 0.35 %
after 150 rounds of 20,000 deals; turn: 7.5 % and falling), so it is offered as it is.

## The throwaway

A copy, never landed. Each step is a stop if it fails; the number and the reason go to the coordinator at once.

| Step | Players | Must hold |
|---|---|---|
| 1 river | 2 | to the bit; within 2 % |
| 2 river | 3, then 4 | gains and EVs as theta-multiway-walk-0101's; no slower |
| 3 turn, 4 flop | 2, 3, 4 | the same |

- Two players: f32 and 16-bit, 1 and 4 threads; compact and low memory to the bit. Three and four: chips and one tournament, a side pot, a limit on suits, a nodelock.
- **How to see 2 %:** the cloud machine swings by 10 % and more, and by 1.6 times on rivers. Runs of old and new in turn, 14 or more each, the fastest compared: that came to within 1 % on
  the turn, twice. On one thread, valgrind's count of instructions decides where the clock can't.
- Start: `two_player_walk_over_a_list_of_opponents.patch` (the update walk, two players, done). Next the ends in lists with the three-player core behind them. For a throwaway the
  general tree can be read into the two-player one's nodes; the real tree waits for the landings.

**What is most likely to fail:** the three-player river with jobs of several kinds (`two_way`, `sweep`, prizes), which the general walk sorts by kernel today; and 16-bit rows of three
players, which are rounded by another seed here.
