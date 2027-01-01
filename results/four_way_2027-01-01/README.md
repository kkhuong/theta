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
| River, wide, chips | 2 | 4 | 8.29 s (3 runs) | 0.069 s | 120x |
| River, wide, chips | 2 | 1 | 33.0 s (1 run) | 0.255 s (before the last step) | 129x |
| River, narrow, chips | 50 | 1 | 1.51 s | 0.567 s | 2.7x |
| River, narrow, chips | 50 | 4 | 0.597 s | 0.151 s | 4.0x |
| River, narrow, ICM | 1 | 4 | 4.82 s | 0.0115 s (50 iterations: 0.575 s) | about 420x |
| Turn, narrow, chips | 2 | 4 | 2.93 s | 0.368 s | 8.0x |
| Flop, narrow, chips | 1 | 4 | 8.42 s | 1.25 s | 6.8x |

The largest gain of a player after these iterations is the same before and after to every digit printed: the same answers.

After 50 iterations of the wide river two builds need not agree so well. Adding in another order changes the last bit of a number; EVs then agree to 1e-16 after 2
iterations, 1e-8 after 10, 1e-3 after 50, and the largest gain swings between 0.6 and 1.1 % of the pot from one check to the next. Both are equally good solves.

## Only after (before: too slow to wait for)

| Spot | Iterations | Threads | Time | Largest gain |
|---|---|---|---|---|
| River, wide, chips | 50 | 1 | 4.54 s | 0.90 % of the pot |
| River, wide, chips | 50 | 4 | 1.06 s | 0.73 % |
| River, narrow, chips | 50 | 4 | 0.151 s | 0.99 % |
| River, wide, ICM | 10 | 4 | 3.91 s | (prize money, not converged) |
| Turn, wide, chips | 2 | 4 | 3.67 s | not converged |
| Turn, narrow, chips | 20 | 4 | 5.56 s | 6.1 % |
| Turn, narrow, ICM | 5 | 4 | 2.63 s | not converged |

Not measured: flops with wide ranges, flops with ICM, flops with bets on later streets (6.9 GB for narrow
ranges), and GTOpen on these spots: `docs/design/gtopen_solver_2027-01.md` (another
branch) times it on its own spots, and is to time this branch there.

## Cores

A river uses them: 1 to 4 threads is 3.7x with wide ranges, 3.2x with narrow ones, 3.5x under ICM. The walk shares a street's bets since before; what it
thinks a four-player showdown costs was too little for narrow ranges, and was set anew.

## Where the time goes now

Terminals, nearly all of it. One evaluation, wide / narrow, one thread: a fold or a folded traverser 70-115 / 16-25 us, a showdown 290-340 / 50 us, ICM
with four in 3,300 / 205 us. The masses alone, timed on random ranges: about 155 cycles for a hand that enters,
270 to read a hand, and 800 (50 hands a player) to 2,600 (1,081) for a card read for the first time at a strength: that last part is the one to shorten.
Tried and dropped: to skip the groups of four cards that an opponent does not hold. 10 % less for narrow ranges, nearly twice the time for wide ones.

Narrow ranges gain least: the rows are 52 cards long however few are held. Under ICM the time grows with the square of the ranges, about 10 cycles for a pair of hands.

## Three players

Their kernels are untouched: the same regrets bit for bit after 200 iterations. Wide chips 0.608 -> 0.600 s, wide ICM 1.192 -> 1.156 s, narrow 0.0353 -> 0.0342 s
(medians of 7, 200 iterations, one thread; before and after were not run in turn this time: no slower, is all it says).

Does the same idea make ICM for three players quicker? No. Its kernel (`semi`) is already a sweep over running masses: 202 us a showdown, 1.5x
one for chips. Counting by pairs (`general`) took 4,785 us on the same terminals.

## Five and more players (a reckoning, nothing measured; the plan: `docs/design/five_way_2027-01.md`)

A fourth opponent takes the method one level up. A hand that enters then asks for the deals of three others beside it, what a hand that is *read* costs
today; and a hand that is read needs two linked opponents between the traverser's two cards, a product of whole tables (52 times a row). By that count one
terminal costs 10 to 50 times as much, and a tree of five has more of them. Drawing the fifth player's hand at random each iteration and counting the other three
opponents exactly costs about what four players cost, with noise that averages out. That is the one to try first; the accuracy check would have to draw too, or take its time.
