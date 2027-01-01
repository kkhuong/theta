# Four players at showdown in one sweep (2027-01-01)

The method: `docs/reference/multiway.md`, "Four players". Before: one 3-player sweep for each hand of one opponent (chips), every
deal one by one (ICM, bounties).

**Settings.** 4 cores of an Intel Xeon at 2.6 GHz (cloud), release build for x86-64-v3, f32 storage (flops 16-bit, suits reduced),
DCFR, medians of 5 runs unless it says 3 or 1. Pot 20, 100 behind, no rake, no ante (postflop starts from the pot given); bets 50 %, raises 100 %
on the river; flops check or all-in on the flop only. ICM: stacks 20 / 35 / 50 / 80, two more of 40 and 25 at other tables, prizes
50 / 30 / 20 / 10. "Wide": 350-590 combos a player, "narrow": 46-65. The spots: `spots/`; to measure: `measure.sh`.

## Same iterations, before and after

| Spot | Iterations | Threads | Before | After | |
|---|---|---|---|---|---|
| River, wide, chips | 2 | 4 | 8.29 s (3 runs) | 0.074 s | 113x |
| River, wide, chips | 2 | 1 | 33.0 s (1 run) | 0.255 s | 129x |
| River, narrow, chips | 50 | 1 | 1.51 s | 0.567 s | 2.7x |
| River, narrow, chips | 50 | 4 | 0.597 s | 0.175 s | 3.4x |
| River, narrow, ICM | 1 | 4 | 4.82 s | 0.014 s (50 iterations: 0.676 s) | about 350x |
| Turn, narrow, chips | 2 | 4 | 2.93 s | 0.426 s | 6.9x |
| Flop, narrow, chips | 1 | 4 | 8.42 s | 1.35 s | 6.2x |

The largest gain of a player after these iterations is the same before and after to every digit printed: the same answers.

## Only after (before: too slow to wait for)

| Spot | Iterations | Threads | Time | Largest gain |
|---|---|---|---|---|
| River, wide, chips | 50 | 1 | 4.54 s | 0.90 % of the pot |
| River, wide, chips | 50 | 4 | 1.22 s | 0.90 % |
| River, narrow, chips | 50 | 4 | 0.175 s | 0.99 % |
| River, wide, ICM | 10 | 4 | 4.03 s | (prize money, not converged) |
| Turn, wide, chips | 2 | 4 | 3.90 s | not converged |
| Turn, narrow, chips | 20 | 4 | 5.56 s | 6.1 % |
| Turn, narrow, ICM | 5 | 4 | 3.01 s | not converged |

Not measured: flops with wide ranges, flops with ICM, flops with bets on later streets (6.9 GB for narrow
ranges), and **GTOpen on the same spots**: this session was not allowed to build it. The 0.9 s against 39 s that started this work are from
another session and another spot; they cannot be set beside these numbers.

## Cores

A river uses them: 1 to 4 threads is 3.7x with wide ranges, 3.2x with narrow ones, 3.5x under ICM. The walk shares a street's bets since before; what it
thinks a four-player showdown costs was too little for narrow ranges, and was set anew.

## Where the time goes now

Terminals, nearly all of it. One evaluation, wide / narrow, one thread: a fold or a folded traverser 70-115 / 16-25 us, a showdown 290-340 / 50 us, ICM
with four in 3,300 / 205 us. The masses alone, timed on random ranges: about 155 cycles for a hand that enters,
270 to read a hand, and 1,000 (50 hands a player) to 2,800 (1,081) for a card read for the first time at a strength: that last part is the one to shorten.

Narrow ranges gain least: the rows are 52 cards long however few are held. Under ICM the time grows with the square of the ranges, about 10 cycles for a pair of hands.

## Three players

Their kernels are untouched: the same regrets bit for bit after 200 iterations. Wide chips 0.608 -> 0.612 s, wide ICM 1.192 -> 1.201 s, narrow 0.0353 -> 0.0350 s
(medians of 7, 200 iterations, one thread; the ranges of the runs overlap).

Does the same idea make ICM for three players quicker? No. Its kernel (`semi`) is already a sweep over running masses: 202 us a showdown, 1.5x
one for chips. Counting by pairs (`general`) took 4,785 us on the same terminals.
