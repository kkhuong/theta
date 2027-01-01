# How good is this answer? (2027-01-01)

**Status: table, form, limits and the sampled measure decided and measured; the building follows in this branch.** Asked for by the owner on 2027-01-01: no
answer with a strategy or an EV leaves Theta without saying how good it is, and what in it is not.
Measurements: [results/answer_quality_2027-01-01](../../results/answer_quality_2027-01-01/README.md).

## What each answer measured before

"Gain": what a player could still win by playing otherwise while the others stay as they are, % of the pot the hand began with.

| Answer | Measures | Where it stands | What it does not know |
|---|---|---|---|
| Preflop, enumerated (`nash`) | each player's gain | `exploitability`, in the EVs' unit, no %; text "exploitable by" | that a number in dollars is large or small |
| Preflop, sampled | **nothing**; `ci` only with `target_ci` | HRC's indicator: no unit, no meaning in chips | everything: gain, and how far frequencies still move |
| Preflop with FGS | as its engine | the same | whether the later hands' values are right |
| Preflop with flop values | nothing; each flop solve its own gain | a note of the realization | whether the values stand for the ranges of the end |
| A preflop decision | visits, how often it is reached | `visits`, `reached`, `mark`, `unsolved` | its gain |
| 2-way after the flop | both gains | `exploitability_pct`, `worst_gain`, `weaker_side`, `run.converged` | where in the tree the gain is |
| 3-way and more | each player's gain | `gain`, `run`; no % with payouts | the same; that a best strategy is not promised |
| A single node (`postflop_node`) | the whole hand's gain | `results` | how exact it is *there*: `postflop_accuracy_at` knows, nobody is told |
| Study, WHY, exploit, quiz | **nothing** | | that the handle is rough, stopped or stale |
| Locks, models, trust, ladder | gain with the locks kept | the solve's fields, a row each | which of many equally good strategies a model was fitted to: an EV against it moves by about 3 % of the pot |
| Best size, auto sizing | gain of each menu | per flop, a tie band | |
| Reports, packs | gain of each flop | each row, the least exact flop | |
| Library | the source's own number | `exploitability_pct`, null for a pack without one | null is shown as nothing, not as "not measured" |
| Practice, My Hands | **nothing** in a grade | | that a loss of 1 % of the pot is less than a solve to 1.5 % can tell |
| A saved file opened | measured again (after the flop) or as saved (enumerated) | as the solve | sampled: nothing |
| The cache | as the solve it kept | | |
| A stopped solve | the same fields | `cancelled`; **the text did not say it** | |
| Exports | nothing | | |
| Line statistics | count, mean, spread of what was sampled | `n`, `sd` | the quality of the strategy it samples |

## The form

One struct, `theta_runtime::quality::Quality`, built in one place from what was measured. In every answer as `quality`, and in the text as one line, first
when it is not good:

| Field | |
|---|---|
| `verdict` | `good`, `rough`, `not_converged`, `not_measured` |
| `gain` | `pct` (% of the pot), `at_most_pct` and `error_pct` of a sampled one, `target_pct` (what was aimed at), `of`: `hand` or `decision` |
| `moved_pp` | sampled: how far frequencies moved over the second half of the deals, points, the largest at a decision reached 1 % of the time |
| `about_equal_pct` | two actions of a hand nearer than this are about equal |
| `not_good` | what is not good: each `{what, where, hands, seat, share}` with `what` one of `hand`, `decision`, `hands`, `side`, `model`, `stopped`, `stale` |
| `to_do` | `solve_on` (to which accuracy, or how many deals), `solve_spot` (from this decision), `solve_again`; none when good |
| `text` | the line people read |

Rules that hold everywhere:

- A number nobody measured gives `not_measured`, never `good`. So does one that is no number.
- The verdict is the worst of its parts, and it is about what is shown: for a decision, the decision's.
- It stops nobody.

## The limits

| Constant | Value | Why (the numbers behind it are in results) |
|---|---|---|
| `GOOD_GAIN_PCT` | 0.5 % of the pot | 8 spots after the flop, chips and ICM: how often a range takes an action is then 3.8 points off on average and 7 at worst; the main action is wrong for up to 4.5 % of hands. Going on to 0.1 % brings 2.5 points and takes 2.4 to 4.7 times as long |
| `ROUGH_GAIN_PCT` | 2 % | 6.4 points on average, 9.4 at worst, up to 10 % of hands with a wrong main action: which hands bet, not how often. Above it up to 14 points |
| `GOOD_MOVED_PP` | 3 points | sampled, 6 hands before the flop: the truth was then 5.8 points off at most |
| `ROUGH_MOVED_PP` | 10 points | 10.2 points off at most, above it up to 69 |
| `rare::SOLVED_VISITS` | 10,000 (was there) | fewer visits at a common decision: not converged, whatever it moved. 3-way after 30,000 deals had moved 9 points and was 54 off |
| `ABOUT_EQUAL_TIMES` | 3 times the gain | where the gap is larger, the better action was the worse one in truth for at most 2.5 % of hands at common decisions. Without a band: up to 20 % |

**Before the flop a small gain is not enough.** Heads-up, 25bb, with raises: after 100,000 deals nobody could win more than 0.07 % of the pot, and one decision was still 34 points off, because raising
small, all-in and limping are worth nearly the same there. So a sampled answer needs both limits. The enumerated engine needs only the gain: near 0.5 % it was 3.8 (heads-up with raises) and 7.2 points off (3-way with raises), as after the flop.

**At a seldom reached decision the hand's gain says little.** A gap of more than 3 times the gain still named the wrong action for up to 14 % of hands where the betting comes 2 to 20 % of the
time. There the verdict takes the decision's own gain (`postflop_accuracy_at`'s measure), against the same limits.

## The measure of a sampled solve

`McSolver::gains` (`theta-preflop/src/mc/accuracy.rs`) deals new hands. For each player in turn the others follow their strategies, and he tries every action with every hand he can hold. His
best reply is chosen on seven eighths of the deals, with the solve's own regrets, and judged on the other eighth, each eighth in its turn. That is *at least* what he can win; judged on the
deals it was chosen on it is *at most* that.

| Candidate | Why, or why not |
|---|---|
| **A sampled best reply, judged on other deals** (chosen) | the number the other engines have, with its error and a bound from both sides; 0.2 to 0.6 s on 4 cores with 20,000 deals a player |
| **How far frequencies moved over the second half** (chosen, beside it) | free; sees what a gain can't: plays that are worth the same |
| The noise of EVs by batches | says how well the EVs are known, not whether the strategy is good |
| Two seeds compared | doubles the time; says the same as the movement |
| HRC's CI | kept as `ci`; has no unit |

Against the truth (the strategies put into the enumerated engine, which counts every deal), largest gain: 0.184 % measured as 0.181 ± 0.003; 0.068 as 0.067 ± 0.002; 0.471 as 0.477 ± 0.023.

**What it can't see:** play after the flop (only decisions of the street the hand begins on are played otherwise); whether the values at the ends are right (checked down, flop values, leaf net, ICM);
with three and more players, whether another equilibrium exists.

## What the change touches

| | What could go wrong silently | What would notice |
|---|---|---|
| the sampled solve | other deals than before | `gains` takes `&self`, its own generator; goldens with a seed |
| a new answer without a verdict | an agent reads it as good | a test over all operations: an answer with a frequency or an EV has `quality` |
| NaN | "good" | every limit is asked as "at most", so NaN fails it; a test |
| locks | a locked player "could win" by leaving his lock | the reply keeps locks; test against the enumerated engine with one |
| the app's copy of the limits | two truths | the app shows `quality`, it decides nothing |
| files | an old file looks bad or good | no measure in the file: `not_measured`, and measuring is offered |
