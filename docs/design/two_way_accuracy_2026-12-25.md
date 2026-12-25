# When a 2-way solve stops: the average, with the worst player shown beside it

Decided 2026-12-25. Status: decided; the display is to be built. This may be looked at again: see "When to look at it again".

## The decision

- A 2-way solve goes on stopping when the **average** of the two players' gains is at or under the target.
- Wherever that number is shown, the **worst player's** gain stands beside it, with the player's name: `0.30% (worst: in position 0.55%)`.
- Nothing about solving changes: same iterations, same default target, same answers.
- A solve with three or more players goes on stopping on the worst player's gain.

A player's *gain* is what they could still win by switching to the best counter-strategy while the others stay as they are. At equilibrium every gain is 0.

## Why it was a question

The two kinds of solve use one word, accuracy, for two rules:

| Players | Stops when this is at the target | Code |
|---|---|---|
| 2 | average of the two gains | `Game::exploitability` (`theta-postflop/src/solver.rs`) |
| 3+ | the largest gain | `worst_gain` (`theta-runtime/src/gains.rs`) |

The average can hide a difference. Pot 100, target 0.3 %:

| | OOP could gain | IP could gain | Average | Worst |
|---|---|---|---|---|
| Solve A | 0.30 | 0.30 | 0.30 | 0.30 |
| Solve B | 0.05 | 0.55 | 0.30 | 0.55 |

**Whose strategy is weak?** The other player's. In solve B in position can gain 0.55 because the **out-of-position** strategy leaves it open. Who studies the
out-of-position side has the less accurate half. A label must not suggest the opposite.

**How bad can it be?** Gains are never below 0, so with two players the worst is at most twice the average: at a target of 0.3 % nobody can gain more than 0.6 %.

## The choices

| | Keep the average, show the worst (chosen) | Stop on the worst | Leave it as it was |
|---|---|---|---|
| Solve time | same | longer at the same target; how much was **not measured** | same |
| Older solves and saved files | mean the same | the same target means something stricter | same |
| Compared with PioSolver | directly | the target must be converted | directly |
| Same rule as 3+ way | no, but both numbers are visible | yes | no, and not visible |
| An uneven solve is noticed | yes | cannot happen beyond the target | no |
| Cost | display and a field; both gains are already computed | a changed default, tuning and benchmarks measured again | none |

## What was given up

- "0.3 %" still means something else for 2 players than for 3+. A 2-way and a 3-way solve at one target are not equally accurate.
- A script that reads only the one number still sees only the average.
- A user who wants both sides under the target has to look at the second number and set a lower target.

## What other solvers mean

- **PioSolver:** its `calc_results` prints `Exploitable for` as half of (both best responses minus both EVs), which is the average of the gains. This comes from its output, which
  Theta's Pio commands reproduce; no official definition was found.
- **Others differ:** some say the average, some the sum (0.05 % average = 0.1 % sum), GTO Wizard speaks of the maximum loss. Name the rule beside every comparison
  (`docs/research/deep_research_2026-12-21/notes/commercial_solvers.md`).

## For whoever builds the display

- `fast_results` (`theta-study/src/spots/engine.rs`) already returns both gains; no extra walk is needed.
- Show it in the app (while solving and at the end), in operations' answers as fields of their own, in reports and in the command line. The old field keeps its name and meaning.
- ICM and other payoffs: each gain in the unit the average has there. Rake: the same. "Trust the read": the two gains are of the trust game; say which is which.
- Nodelocks: gains honour the locks.
- PioSolver-style text commands stay as they are, to the byte: other programs read them.
- A saved file: if the worst gain is written, it is named, with the player, and older files open without it.

## When to look at it again

Any of these is a reason:

1. The worst is often far above the average in real solves (say over 1.5 times). Nobody has counted; the display makes it easy to.
2. Users read the average as "both players are this accurate", also with the second number there.
3. The one stop loop for all solves gets built (clean-up plan, part 5): the rule then becomes one named setting, and offering "stop on: average / worst" costs little.
4. A 2-way and a 3-way solve are compared often, for example in preflop trees that go on after the flop.

**Measure before changing the rule:** for some 20 spots (river, turn, flop; chip EV and ICM; uneven ranges; each storage) the ratio worst / average at the target, and the
time to reach the target by the average and by the worst, on the CPU and on a GPU. Changing the rule changes a default: it needs the owner's yes, a note in the
release, and a look at every stored target.
