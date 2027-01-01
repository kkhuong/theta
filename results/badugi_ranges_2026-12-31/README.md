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
