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
| `verdict` | `good`, `settled_before_the_flop`, `rough`, `not_converged`, `not_measured` |
| `gain` | `pct` (% of the pot), `good_pct` and `rough_pct` (up to where it is that), `of`: `hand`, `decision` or `all_seats`; of a sampled one `bound`: `at_most` or `at_least` |
| `moved` | sampled: `pp`, how far frequencies moved for the last doubling of the deals, points, the largest at a decision reached 1 % of the time; `line`: where |
| `about_equal_ev` | two actions of a hand whose EVs are nearer than this are about equal; in the unit of the EVs |
| `not_good` | what is not good: each `{what, text, line, hands}` with `what` one of `hand`, `decision`, `hands`, `rare_line`, `model`, `stale`, `stopped`, `unknown` |
| `to_do` | `solve_on` (to which accuracy, or how many deals), `solve_spot` (from this decision), `measure`; none when good |
| `text` | the line people read |

Rules that hold everywhere:

- A number nobody measured gives `not_measured`, never `good`. So does one that is no number.
- The verdict is the worst of its parts, and it is about what is shown: for a decision, the decision's.
- It stops nobody.

## The limits

| Where (`Limit`, `theta-runtime/src/quality.rs`) | Good up to | Why (the numbers behind it are in results) |
|---|---|---|
| flop | 0.05 % of the pot | the first decisions of a flop move long after the gain is small: on one flop 40 points off at 0.2 %, 23 at 0.1 %, 5 at 0.05 % (results/sims_settled_2026-12-20, flop_target_2026-12-20) |
| turn, river | 0.2 % | 8 spots, chips and ICM: how often a range takes an action is then 2.2 points off on average and 4.1 at worst. At 0.5 % it is 3.8 and 7.1, for half to nine tenths of the time |
| three players and more | 0.3 % | decisions the betting comes to at least 1 % of the time were then 2.4 points off on average, 6 at worst; 0.2 % made that 1.9 and 5.6 |
| before the flop, counted | 0.2 % | at most 2.8 points off |
| before the flop, sampled | all seats together 0.01bb, with play after the flop 0.1bb; and 1.5 points (`mc/settled.rs`) | the owner's rule for when such a solve stops (2027-01-01): a solve that is done is never called less than good. By the largest gain of one player and 3 points, as it was before, 7 hands with raises were 1.7 points off on average, 6 for 19 decisions of 20, 10 at worst; the rule asks for more |

| Constant | Value | Why |
|---|---|---|
| `ROUGH_GAIN_PCT` | 2 % | after the flop 6.4 points on average, 9.4 at worst: which hands bet, not how often. Above it up to 14 points |
| `ROUGH_TIMES_SETTLED` | 4 | a sampled hand is rough up to 0.04bb, or 0.4bb, but never above 2 % of the pot for each player (in a small pot 0.4bb would be 27 %); from good to rough it was 4 times when both were measured (0.5 and 2 % of the pot for one player) |
| `ROUGH_MOVED_PP` | 10 points | sampled, with a gain up to 2 %: 3.1 points on average, 11 for 19 of 20, 23 at worst. Above it up to 55 |
| `SELDOM` (three players) | 1 % | a decision reached less often was up to 18 points off in a hand that is good, under 0.1 % up to 62. What can be won from one decision on is not measured there, so such a decision is `not_measured` |
| `rare::SOLVED_VISITS` | the one number of the rare spots, with its measurement beside it | fewer visits at a common decision: not converged, whatever it moved |
| `ABOUT_EQUAL_TIMES` | 3 times what one player could gain | a play called a mistake because it loses more is none in 3 % of the cases (0 to 6.4 % by spot; `grades.tsv`), at any accuracy. At 5 times it is 2.7 %, at 10 times 1.7 % |

**Measured and good, or not measured: two things, one type.** A gain is `Known::Gain` or `Known::NotMeasured` with the reason; where anything is not measured, `about_equal_ev` is none, and a loss is then
neither a mistake nor about equal (`Quality::tell`). Against a player model only the seats that learn count, and how far the EVs are off is not measured: two exact solves differed by 0.25bb.

**One hand in a sampled solve.** The gap between the EVs of its two best actions is off by a constant of the decision over the square root of its own deals: the same constant from 100 to 30,000 deals, in all
seven hands. The engine reads the constant off how far the gaps moved, and `about_equal_ev` of a decision holds for the hands with the fewest deals (suited ones). In good solves the better action was the worse
one for 4.5 % of hands; of those whose gap is wider than that, for 0.3 %.

**At a seldom reached decision the hand's gain says little.** A gap of more than 3 times the gain still named the wrong action for up to 14 % of hands where the betting comes 2 to 20 % of the
time. There the verdict takes the decision's own gain (`postflop_accuracy_at`'s measure), against the same limits.

*Taken back:* until 2027-01-01 this page said that before the flop a tiny gain can hide decisions 40 points off. The example that measured it divided chips by a pot in hundredths: that gain was 6.5 %, not 0.07 %.

## The measure of a sampled solve

`McSolver::gains` (`theta-preflop/src/mc/accuracy.rs`) deals new hands. For each player in turn the others follow their strategies, and he tries every action with every hand he can hold. His
best reply is chosen on seven eighths of the deals, with the solve's own regrets, and judged on the other eighth, each eighth in its turn. That is *at least* what he can win. Judged on the
deals it was chosen on it is *at most* that, which with few deals is mostly their noise: 17 % of the pot on a hand with 0.9 %. One deal a player for every 1,000 of the
solve, 5,000 to 20,000: they found two thirds to three quarters of what 500,000 deals do (`how_many_deals.tsv`), and single runs as little as 30 %.

**Only what a bound proves counts.** The upper bound, with two standard errors more, where it is within the limits; the lower one, less two errors, where that is beyond them; else the gain is `not_measured`. The lower bound never makes a hand
good: it comes from a reply that was learnt, and can be far too low however small its error is. The upper one is above the truth on average, and a single value has the noise of its deals: of 160 hands (40 seeds each of `hu10`, `hu25r` twice, `ft3`) the truth was above
it in 19, by up to 0.18 % of the pot, and in none with two errors more (`bounds.tsv`). Who looks many times and stops at the first good look needs more errors than two.

**With play after the flop it says what could be won before the flop.** The reply plays otherwise on the first street only; the play after it stays as it is. Heads-up with 5bb a hand that had 0.28 % left by this measure
lost 0.7 and 0.9 % to a player who learnt everything anew. So such a hand is never good: `settled_before_the_flop` when all that is measured is good, else `not_measured`. And it takes far more deals: A board then shows one deal's hands only, so the same deals say far less. Eight players with 20bb, one bet size after the flop, 30 million deals;
the seat that could win most, % of the pot:

| New deals for each player | At least | At most | Time, 4 cores |
|---|---|---|---|
| 20,000 (what an answer takes) | 0.6 ± 0.2 | 17.4 | 0.7 s |
| 500,000 | 1.4 ± 0.05 | 3.9 | 11 s |
| 2 million | 1.7 ± 0.02 | 2.7 | 37 s |
| 10 million | 2.0 ± 0.01 | 2.3 | 184 s |

Over all seats together 20,000 deals say 0.9 % where 10 million say 9.2 to 9.9 %. It takes **about 10 million new deals for each player** until the two bounds are a tenth apart. A solve that stops by itself
deals as many as tell (theta-preflop, `mc/settled.rs`); one with a number of hands takes 20,000, and mostly knows no gain; the verdict goes by how far the frequencies moved.

| Candidate | Why, or why not |
|---|---|
| **A sampled best reply, judged on other deals** (chosen) | the number the other engines have, with its error; 0.1 to 0.35 s on 4 cores, 3 to 6 % of a solve of 3 to 10 million deals |
| **How far frequencies moved for the last doubling of the deals** (chosen, beside it) | a copy of the strategies at every power of two; sees single decisions, which the gain of the hand does not, and how uncertain one hand's EVs are |
| The noise of EVs by batches | says how well the EVs are known, not whether the strategy is good |
| Two seeds compared | doubles the time; says the same as the movement |
| HRC's CI | kept as `ci`; has no unit |

**Against the truth**, largest gain of a seat, % of the pot (`measure_against_the_truth.txt`; the strategies put into the enumerated engine): 18.8 measured as 18.5 ± 0.4; 2.48 as 2.38 ± 0.07.
Two things were learnt by it:
- The enumerated engine has to count the cards of those who folded (`set_bunching`), as the deals do. Without them it says 0.19 and 0.22 % for the button and the small blind of a final table of six, with them 0.03 and
  0.05; the upper bounds were 0.04 and 0.05.
- With two players nothing is approximated, and 10 million new deals agree with it within 0.009 % of the pot in 16 comparisons. With folders and three players the enumerated engine itself is an approximation: it said 0.072 %
  where the bound was 0.052. A third program (`examples/three_players_counted.rs`), which deals, settles pots and values stacks by itself, counted 0.054 over 500 million deals, and 0.24 where the bound was 0.23, in chips.
  The bounds hold but for the noise of their own deals.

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
| files | an old file looks bad or good | a file keeps its measure (`settings.accuracy`); one without is measured when it is opened whole, and how far it moved stays not measured until more is dealt. An older Theta refuses the new field in words |
