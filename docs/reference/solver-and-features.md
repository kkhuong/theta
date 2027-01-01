# The solver, and what sits on top of it

For whoever changes Theta for the first time. One rule (the owner, 2027-01-01): **nothing but the solver is in the solver.**

| | Crates | What is in them |
|---|---|---|
| The solver | `theta-postflop`, `theta-preflop` | Solves a game and answers questions about the solved game: bet trees, rules, payoffs (rake, ICM, bounties), solving, how exact it is, strategies, EVs, nodelocks, saving and reading a game |
| On top | `theta-study`, `theta-play`, `theta-library` | What a player does with the answers: player models, exploit ladders, WHY, reports, Practice, My Hands, Play |
| Above that | `theta-api`, the app | Names, arguments, JSON, pages |

A nodelock ("this player folds these hands here") is the solver's: it changes the game that is solved. *Why* somebody locks a decision (a player who
folds too much, a leak of 10 points) is a feature. To tell them apart, ask: would the solver still be whole without it? Then it goes on top.

## How a feature gets at a solved game

- **One decision, against parts of a range:** `Game::open_decision(path)`. It gives what is known there (`reach`, `strategy`, who acts next) and
  `values`: what every hand is worth after these actions against each group of the other player's hands you name. WHY is made of it
  (`theta-study/src/why/split.rs`).
- **One decision, as a whole:** `Game::strategy_at(path)`, `Game::node_best_response`, `Game::lock_strategy` (theta-postflop's README, "Node locks").
- **Every decision of a player:** `Game::lock_decisions`. It walks the tree and calls your function at each decision with a `SolvedDecision`:
  the line so far, the board, both players' hands that get there (`reach`, `other_reach`), the average strategy, and what each action is worth
  (`action_values`, asked only where you need it). You answer with a strategy to lock, or `None` to leave the decision as it is; the note beside it
  comes back in a list. `Game::unlock_decisions` takes the locks off.
- **What the locks cost in memory, before the tree is built:** `estimate::decision_lock_bytes`.

Here the player in position folds too much: a third of his calls become folds, everywhere. (This example runs as a test.)

```rust
use theta_postflop::{cards::parse_board, range::Range, tree::TreeConfig, Action, Game};

let range = Range::parse("AA-TT,AK,KQ,76s").unwrap();
let mut spot = TreeConfig { board: parse_board("Kh7d2c5s9h").unwrap(), pot: 20.0, eff_stack: 40.0, ..Default::default() };
spot.sizes.iter_mut().flatten().for_each(|street| street.bet = vec![75.0]);
let mut game = Game::new(spot, [&range, &range]).unwrap();
(0..100).for_each(|_| game.iterate());

let in_position = 1;
let locks = game.lock_decisions(in_position, &|_| false, &|decision| {
    let place = |action| decision.actions.iter().position(|&other| other == action);
    let (Some(fold), Some(call)) = (place(Action::Fold), place(Action::Call)) else { return (None, ()) };
    let (hands, mut strategy) = (decision.reach.len(), decision.strategy.to_vec());
    for hand in 0..hands {
        let moved = strategy[call * hands + hand] / 3.0;
        strategy[call * hands + hand] -= moved;
        strategy[fold * hands + hand] += moved;
    }
    (Some(strategy), ())
}).unwrap();
assert!(!locks.locked.is_empty());
(0..100).for_each(|_| game.iterate()); // The other player learns to bluff more.
```

`theta-study/src/models/postflop.rs` (`lock_model`) is the same thing for a whole player model.

## A new feature

1. Put it in `theta-study` (study tools) or `theta-play` (Play), in a file of its own. The operation (name, arguments, JSON) goes in `theta-api`.
2. It needs something the solver does not tell yet? Add that to the solver as a question about the game, named as one: "values against a part of
   the range", not "values for WHY". Look in [ONE_PLACE.md](../ONE_PLACE.md) first: most are there.
3. Add the feature's word to `scripts/check-solver-features.sh`. That check (group 16 of `scripts/check-arch.sh`) fails when a file, function or
   type in the two solver crates is named after a feature. What still waits to be moved out is in `scripts/solver_features_waiting.txt`,
   which may only get shorter.

The check reads the names of files, modules, functions, types and constants. It cannot see a feature without such a word in its name, nor one that
is only a field or an enum variant: the reader of a change looks for those.

Two files look like features and are not. theta-postflop's `eqr.rs` computes a statistic of a solved decision (EV, equity, and how much of it
a hand realises) that any page may ask for. theta-preflop's `spot.rs` is the way out of a preflop solve into a postflop one: the pot, the stacks
and the ranges the flop starts with.
