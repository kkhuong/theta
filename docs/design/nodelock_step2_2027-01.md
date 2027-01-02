# One nodelock, step 2: one door for the four solvers (2 January 2027)

Step 1 (nodelock_2027-01.md) is done for two players after the flop, all but its last commit (`lock` and `lock_rows` in steps). No code of step 2 yet.

## How it is today

| | Two players, after the flop | 3+ players, after the flop | Exact, before the flop | Monte Carlo |
|---|---|---|---|---|
| Fixes | every action of a hand | every action of a hand | one action, every hand class | one action, every bucket |
| A share ("fold 50 %") | by EV, `give_out` | no | by EV, `give_out` (`preflop_lock.rs`, new) | `set_targets`: steers the sampling, no hand is fixed (HRC's way) |
| The rest of a hand | the solve's, or what loses least | the solve's | learns on beside it | learns on beside it |
| Over 100 % with an earlier one | replaced | replaced | taken from the free actions, then from the earlier one, by EV | the earlier ones are scaled down |
| Undo, "asked for", named hands | yes | no | no | no |
| In the file | paths, hands | the call's `locks` | line and actions | the frequencies |
| Comes in by | `postflop_lock` | `locks` of the solve | `locks`, `frequency_locks`, four `steps`, models | the same |

## The type and the trait (theta-study: the solvers stay without it)
```rust
/// What a nodelock fixes at one decision: for each action and hand a frequency, or none: that one is free. "Hand": a combo, a class or a bucket.
struct Fixed { rows: Vec<Vec<Option<f64>>> }

trait Nodelocked {
    type At;                                                          // a line, a node
    fn hands(&self, at: &Self::At) -> Result<Vec<Hand>, Error>;       // weight, worth by action: what give_out reads
    fn fix(&mut self, at: &Self::At, fixed: &Fixed) -> Result<(), Error>;   // all of it, or an error and nothing changed
    fn fixed(&self, at: &Self::At) -> Result<Option<Fixed>, Error>;   // read from the tree
    fn all_fixed(&self) -> Result<Vec<Self::At>, Error>;
}
```
Over it, once: shares to hands (`give_out`), the list with what was asked, undo, the warnings. A solver that cannot do a part (two players after the flop: one action alone) refuses it.
Postflop's suits and cards, UPI and the player model stay with that solver's own door.

## Commits
1. Exact: `nash.rs` `lock`, `rnr.rs` `lock_strategy`, `view.rs` `set_locked` behind the door; callers nash.rs, session.rs (`lock`, `unlock`, `set_strategy`, `best_response`, `frequency_lock`), models/preflop.rs.
2. Monte Carlo: `lock`, `lock_current`, `unlock`, `set_targets` behind it; callers montecarlo.rs, session.rs, branch.rs.
3. Shared tests (below), each solver through the same functions; faults found are mended one by one, with the answers that move.
4. `set_targets` or a fit: the table, then the decision.
5. 3+ players, once A5 is on main.

1 and 2 move no answer and no golden. They touch no tree and no stop rule, so F4 and F5 can go on beside them.

## Shared tests, the same for every solver
A fixed hand plays what was fixed, to the bit, after more iterations. The others answer it: nobody free gains more than the solve's accuracy. Taken off and solved on, the first solution comes
back. A share asked for is the share there is. Refused: nothing changed. Saved and opened: the same. Random calls: the list and the tree agree, undo gives back what was there.

**Written twice:** the exact solver puts a strategy on a decision in three functions (`lock`, `set_strategy`, `set_class_strategies`). The big blind's closing check after a limp, on a tree not
solved yet, is minded for all of them in `nash/reach.rs: settle_delta` (test: fuzz_findings.rs); `set_strategy` has its own older way for it beside that, which goes in commit 1.

## To measure, and who decides
- **A share in Monte Carlo.** On five spots (an open, a call against an open, a 3-bet, the blinds after a limp, one on the flop): `set_targets`, and a fit like ours chosen by EV. Compared: the other
  players' EV, which hands fold, how near the share comes, the time. A fit needs each hand's EV by action, which sampling knows with noise: so the same with twice the deals. The exact solver is the judge where the
  spot ends before the flop. If the fit is as near, it is one rule in four solvers, and `set_targets` stays only under the name of HRC's command. The coordinator decides by the table.
- **Learn on or stand still (B34).** What differs is only where a hand goes on from once it is free. Measured: iterations to the same accuracy after a nodelock is taken off, both ways, two and three players.
  Expected, not known: standing still is right, as regrets learned against play that was forced say little of the free game.

## When
Basis: commits 2 and 3 of step 1 took me about two hours, with a good half hour for each full run of the tests. Commits 1 to 3 here: about a day of my time, on 3 January, if the shared tests find
few faults; each fault adds to it. The Monte Carlo table: half a day after that, most of it solving. 3+ players: half a day after A5 is on main. So **three solvers behind one door by 4 January; all four half a day after A5**,
which is not in my hands. The readers' time and the landings come on top.
