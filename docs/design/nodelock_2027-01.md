# One nodelock: the types and the door (step 0 of B49, 2 January 2027)

The plan is coord/NODELOCK_PLAN.md. This page is what step 1 builds in theta-study, and where the code says otherwise than the plan. No code yet.

## The types
```rust
/// One decision nodelocked on purpose, or held as solved.
struct Nodelock {
    asked: Asked,
    /// The hands it names; the others of a whole decision play as the solve had them.
    hands: Hands,                     // All | Named(1326 flags)
    /// How the solve itself played here before the first nodelock. Cannot be worked out later.
    before: Option<Vec<Taken>>,
}
enum Asked {
    Hands,                            // a strategy or ranges, by hand
    /// frequency, frequencies. Per share its action's token, asked, nodelocked; "now" is read from the tree.
    Shares { fit: Fit, shares: Vec<SetShare> },
    AsItIs,                           // "Nodelock as is"
    EarlierPlay,                      // today's `held`
    PiosCommand,                      // lock_node, combo_lock_node: these hands do not learn
    Unknown,                          // from a file of before step 3
}
struct Book {
    nodelocks: BTreeMap<Path, Nodelock>,
    model: Option<ModelOn>,           // one entry for a player, not one a decision
    bonuses: BTreeMap<Path, Vec<f32>>,
    undo: Vec<Edit>,                  // per decision: the entry, the tree's rows and the bonus before
}
```
`kept.locked` and `kept.held` become `book.paths()` and `book.held()`; `named`, `played`, `shares`, `incentives`, `put` and `guessed` go into the above.

## The door
`Nodelocks { book, engine }`, the only code that may call the engine's `fast_lock`, `fast_unlock`, `unlock_raw`, `set_incentives`, `attach_from` and Pio's lock commands (they become
private to its module, so the compiler says it).

| Door | Who comes through it today |
|---|---|
| `add(path, asked, hands, rows)` | lock.rs `lock`, `hold_earlier`; ladder.rs `run_steps`; exploit.rs `aside_copy`; resolve.rs and cfr_locks.rs `put_back` |
| `take_off(path)`, `take_off_all()` | lock.rs `lock`, `book_edit` |
| `undo(last, all, at path)` | lock.rs `book_edit`; `lock` itself, when a runout fails part way |
| `bonus(path, per action)` | lock.rs `incentives` |
| `prices(path)`: a value of its own, `FitPrices`, that puts back the bonus that was there when it is dropped, also on an error or Stop | the fit "exploit", and nobody else; nothing for the book |
| `put_model(..)`, `take_model_off()` (who wins: below) | as_model.rs |
| `copy_to(spot)` | exploit.rs `aside_copy`, ladder.rs, resolve.rs |
| `after_upi()` | upi.rs: the text goes to the engine as it is, then the book is made to agree with the tree |

## Where the code says otherwise than the plan
1. **Each hand's play stays in the tree, not in the type.** It is there already; a second copy is one more thing to keep level, and a player model or `all_runouts` nodelocks
   hundreds of decisions at 32 KB each. The book keeps what was asked; the play is a question to the tree.
2. **A player model is one entry.** It nodelocks every decision of a player that has no nodelock of the user's, goes off as one, and is not in undo. As hundreds of entries it would be all three.
3. **Before the flop a nodelock holds one action, not the decision.** `mc.rs: lock` and `nash.rs: lock` fix one action's frequency and the others learn on. The trait of step 2 needs
   "per hand, per action: a frequency or free"; after the flop every action is given.
4. **Monte Carlo has a second kind of frequency lock** (`set_targets`): the solver itself keeps to the share while it learns, and no hand's play is fixed. It is a `Shares` that stays a
   target. Step 2 has to decide whether that stays (it is HRC's) or becomes a fit like ours.
5. **UPI cannot come through `add`**: its text may do anything to the tree. Hence `after_upi`.
6. **Bonuses share undo with nodelocks**, so they are in the book though they are no nodelock.

## Who wins on a modelled player's decision
The user's nodelock, whichever came first: the model leaves those decisions out, and a later nodelock of the user's takes the model's place there. Taken off again, **today the
decision is free and learns on**; the model plays there again only after undo, or when it is put on anew. A user would expect the model. That moves answers, so step 1 keeps today's way
and the random test states it; the change is the commit after step 1, with its own test and the answers that move.

## Step 1 in commits (same answers to the bit, no golden moves)
1. Moves only: lock.rs (1,500 lines with its tests) into `lock/`: request, play, worth, earlier, book, list, bonus. (The module keeps its name: fifty callers.)
2. The book's map in place of the lists; the file's words written from it, unchanged.
3. The door, caller by caller; the engine's functions private.
4. `lock` and `lock_rows` in steps.

**The test that would have caught this week's faults:** random calls through the door (add, held, partial, runouts, undo, unlock, UPI, model on and off), and after each one the book and
the tree name the same decisions and hands, and undoing all of it gives the first tree back to the bit. Heads-up in step 1, each solver in step 2.

## Decided (the coordinator, 2 January)
- Nodelocked hands that learn on (3+) or stand still (two): step 2, with numbers. By the code both play the nodelock alike; what differs is where a hand learns on from once it is free.
- Undo is not kept in a file.
- "Fold 50 %" means the same in all four solvers. Step 2 measures Monte Carlo's `set_targets` against a fit like ours on a few spots (the others' EV, which hands fold, time).
