# Training every hand at once: not better yet (2026-12-31)

`crates/theta-draw/src/vector.rs` against the dealt-pair sampler, heads-up, 200 chips, blinds 5/10, no ante, four bets a round, three draws. Cloud machine, 4 threads, release build for x86-64-v3, other work running at times. Single runs.

## Matches on real cards

After 181 s of training each, ranges won 0.07 ± 0.06 chips a hand from pairs, after losing 1.75 at 46 s and 0.72 at 91 s (test build). Runs that differ only in the random numbers drawn can differ by about 0.4 chips, so one match proves little: batches of 4, 8 and 32 walks gave +0.05, −0.38 and −0.39 against one fixed opponent.

## Last round against the exact solver

`grade`: exploitability of the trained last round as a percent of the pot, mean of the same 12 spots as `badugi_sampler_2026-12-30`.

| Training | Mean | Worst |
|---|---|---|
| Ranges, 150 s (5,956 walks) | 6.6% | 22.7% (limped pot, pat against one card) |
| Ranges, 420 s (16,980 walks) | 5.1% | 9.2% (two cards against one) |
| Pairs, 150 s | 5.0% | 14.0% (limped pot, pat against one card) |

At equal time the new trainer is not more exact. More training helps on average but not on every spot: two cards against one card in a raised, checked pot went from 4.1% to 8.3%. So Play keeps the dealt-pair blueprint.

## Suspects, in order

1. The clash table with 32 factors: pat against pat is off by up to 0.34, and the nuts against the nuts reads 0.26 instead of 0.375. 96 factors (typical error 0.003 instead of 0.021) are in the code now and not graded yet.
2. Noise from sampling one answer for the opponent's whole range.
3. Training every draw count of its own range with one sampled count.

## Speed

Three quarters of a walk went into showdowns. One showdown is about 31 µs from 76 µs (the first figure in the test build, so part of the gain is the build). Weights below 1e-15 are dropped: near 1e-38 a showdown took 2.8 ms.

# Correction (2027-01-01): the grading above was wrong, and the range trainer is better

The comparison with the exact solver had two faults, both making every strategy look worse than it is:

1. It played one hand per suit class. The representatives favour the same suits, so they block each other more often than real hands do: another game was graded.
2. It built the ranges with 3% of every hand kept whatever the strategy says, a margin meant for live Play.

The same holds for the last-round tables of `badugi_sampler_2026-12-30`. With all 270,725 hands and no margin (`grade_one_draw`: one draw left, 100 chips, pot 20, no ante, four bets a round, 12 most played last rounds weighted by how often play gets there, 4 threads):

| Training | Mean error, % of the pot |
|---|---|
| Ranges, 15 s, lines kept apart | 0.62 |
| Ranges, 60 s, lines kept apart | 0.33 |
| Ranges, 60 s, lines merged | 0.83 |
| Pairs, 60 s, lines kept apart | 0.81 |

Playing all hands of a kind alike costs about 0.29 on the most played of them, so kept apart the trainer is near what 1,145 kinds allow. Merging lines costs about 0.5. Card-clash factors: 32, 128 and 256 graded alike (by the old grading), so 32 stay. One run each; the random numbers move a result by roughly 0.1.

Timings need a build with one codegen unit (releases have it): with more, small functions are not inlined and a showdown takes 59 µs instead of about 10. Faults of this kind slowed every timing above.

Card-clash factors by the right grading (45 s, two seeds): 32 give 0.35 and 0.37 % of the pot, 96 give 0.41 and 0.45. 32 stay.

# The whole hand, head to head (2027-01-01)

`ranges_against_pairs`: heads-up, 200 chips, blinds 5/10, no ante, four bets a round, three draws; 4 threads, release build with one codegen unit, the same training time each, 200,000 deals from both seats. One run.

| Ranges trained for | Won from pairs trained for 151 s (1.08 M iterations), chips a hand |
|---|---|
| 38 s | −0.15 ± 0.06 |
| 76 s | +0.91 ± 0.06 |
| 151 s | **+1.54 ± 0.05** |

Play's blueprint is trained by ranges from now on (`blueprint-v4`). A finished strategy keeps one byte a chance.

# Merged lines that remember who bet last (2027-01-01)

`grade_one_draw`, 30 s of ranges, the 10 most played last rounds, one run each. LINES 0: merged, nothing remembered: 0.83 % of the pot. LINES 1: merged, who bet last in the round before is remembered: **0.39 %**, at nearly the same speed (26,432 walks against 28,020). Lines kept apart gave 0.33 % after 60 s.

Play's blueprint (20,000 walks, 2 of 4 threads, as the app would): 5 min 5 s, 13.4 MB.
