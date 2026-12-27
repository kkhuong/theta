# What would still force us to solve again

For the owner. Written 2026-12-26, before any data was made; every kind has since gone through the whole program on the final form.

A stored spot keeps every hand's value, the best response, the check-down, and every decision before the next card, for every
player, together with everything the solve read. Whatever can be worked out from that never needs a new solve.

## No new solve

- Another net: other inputs, other shape, per hand instead of per hand class, one that also learns how to play the flop.
- Other averages over the same spots: more weight on short stacks, only bubbles, only paired boards.
- A better measure of which solves are good enough: each spot has its own accuracy and the whole curve of checks.
- Another file format, or a newer program reading old data.
- A new kind of spot beside the old ones. It is a new recipe; the old data stay as they are.

## A new solve, because the answer itself is another one

| What changes | What it costs |
|---|---|
| **The bet sizes.** A value holds for the bets the players were allowed. More sizes, other sizes or another raise limit are another game | every spot that should have them |
| **The accuracy.** A solve stopped at 0.3 % of the pot cannot be made into one at 0.1 %. We keep the answer, not the solver's working state, which was 500 to 2,000 times larger in the first small trials | every spot, and more time for each |
| **Ranges, stacks, prizes, antes in the pot, rake, the board.** Prizes and other players' stacks change how a hand is played, so new ladders need new solves even on the same flop | the spots with the new numbers |
| **The cards of the players who folded.** The recipes of today treat them as random. Counting them changes every value a little | every spot that should count them |
| **A fault in the solver that moves answers.** Each record says which solver made it, so we know exactly which spots are touched | those spots only |

## A new solve, because we chose not to store it

| What | Why not, and the way out |
|---|---|
| How turns and rivers are played after a flop | It would make a record many times larger, up to hundreds of times. The flop's values already include it. One spot can be solved again from its record when we want to look |
| Values at every later card | The same. A net for turns gets turn spots of its own: a recipe, already tried small |
| The solver's working state, to continue a solve | The same |

## Decisions that are cheap now and dear later

1. **The bet sizes of the main data.** The most expensive thing to change.
2. **The accuracy target**, on its own pilot: 200 spots at several targets.
3. **Folded players' cards**: random, or counted. Counting costs time per spot on a CPU: about a third more on flops, more on
   later streets.
4. **How strongly late iterations count** in the averages (t^2 as now, or t^4 as the app does on most flops). Both lead to the same
   answer, so data need not be made again for it; mixing both in one set is what to avoid, and the records refuse it.
5. **Real prize ladders and stack distributions.** Two of the recipes still use placeholders. Spots made with placeholders stay
   true, but they teach the net about tournaments that are not quite ours.

## What we cannot promise

A kind of payoff or a rule nobody has thought of yet would need new code in the solver first, and then new spots. The old data
would stay readable: a reader passes over what it does not know and counts it.
