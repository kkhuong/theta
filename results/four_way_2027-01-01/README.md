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
| River, narrow, chips | 50 | 4 | 0.597 s | 0.078 s | 7.7x |
| River, narrow, ICM | 1 | 4 | 4.82 s | 0.0079 s (50 iterations: 0.394 s) | about 610x |
| Turn, narrow, chips | 2 | 4 | 2.93 s | 0.272 s | 11x |
| Flop, narrow, chips | 1 | 4 | 8.42 s | 0.737 s | 11x |

The largest gain of a player after these iterations is the same before and after to every digit printed: the same answers.

After 50 iterations of the wide river two builds need not agree so well. Adding in another order changes the last bit of a number; EVs then agree to 1e-16 after 2
iterations, 1e-8 after 10, 1e-3 after 50, and the largest gain swings between 0.6 and 1.1 % of the pot from one check to the next. Both are equally good solves. It means, too, that
a solve with a target stops at the first check that happens to lie below it, some checks before the gain stays there.

## Only after (before: too slow to wait for)

| Spot | Iterations | Threads | Time | Largest gain |
|---|---|---|---|---|
| River, wide, chips | 50 | 4 | 1.05 s | 0.8 % of the pot |
| River, narrow, chips | 50 | 4 | 0.078 s | 0.99 % |
| River, wide, ICM | 10 | 4 | 3.9 s | (prize money, not converged) |
| Turn, wide, chips | 2 | 4 | 3.7 s | not converged |
| Turn, narrow, ICM | 5 | 4 | 2.11 s | not converged |

Not measured: flops with wide ranges, flops with ICM, flops with bets on later streets (6.9 GB for narrow ranges).

## Ranges as they are in real pots, beside GTOpen

Most four-way pots are played with 10 to 150 combos a player, not 500. The spots, and GTOpen's times, are those of `docs/design/gtopen_solver_2027-01.md` (branch
theta-gtopen-solver-0101): pot 30, 60 / 15 / 35 / 20 behind, bet 50 % or all-in, raise all-in, 4 threads. **GTOpen ran on another machine** of the same kind, so read the
last column as about so much.

| Spot | Hands | Iterations | Theta before that day (there) | Theta, one sweep for all | Theta now, few hands apart | GTOpen (there) | Theta takes |
|---|---|---|---|---|---|---|---|
| River, wide | 124-175 | 50 | 7.8 s | 0.50 s | 0.40 s | 0.21 s | 1.9x |
| River, middle | 27-44 | 100 | 0.57 s | 0.25 s | 0.12 s | 0.066 s | 1.8x |
| River, thin | 6-10 | 200 | 0.15 s | 0.10 s | 0.063 s | 0.054 s | 1.2x |
| Turn, middle | 30-44 | 20 | 10.7 s | 4.30 s | 1.61 s | 0.79 s | 2.0x |
| Turn, thin | 6-10 | 50 | 1.4 s | 1.15 s | 0.52 s | 0.25 s | 2.1x |
| River, middle, ICM | 27-44 | 20 | 6.8 s | 0.139 s | 0.092 s | 0.060 s | 1.5x |

So the one sweep alone, fastest by far on ranges of 500, was two to five times behind here. Going through the hands of the opponent who has fewest (up to 50) mended half of that.

The limit of 50, seconds by the most hands that are gone through (0: never):

| | 0 | 24 | 36 | 50 | 70 | 100 | 140 | 200 |
|---|---|---|---|---|---|---|---|---|
| River 124-175, 50 iterations | 0.498 | 0.437 | 0.408 | 0.391 | 0.385 | 0.383 | 0.375 | 0.376 |
| River 46-65, 50 | 0.150 | 0.090 | 0.089 | 0.075 | 0.076 | 0.076 | 0.076 | 0.078 |
| Turn 30-44, 5 | 0.964 | 0.557 | 0.460 | 0.462 | 0.460 | 0.462 | 0.462 | 0.462 |
| River 350-590, 20 | 0.454 | 0.436 | 0.437 | 0.443 | 0.458 | 0.492 | 0.509 | 0.523 |

Tried and dropped: a table of the folded players' pairs beside each pairing of the last two hands, kept from end to end (it was made anew too often: 20 to 12 us an end, where going
through few hands takes 7); everything that hangs on one opponent in one reading at the end (2 %).

ICM with three hands a player (200 iterations of a river, one thread): 0.145 -> 0.082 s since few deals are gone through one by one.

## Cores

A river uses them: 1 to 4 threads is 3.7x with wide ranges, 3.2x with narrow ones, 3.5x under ICM. The walk shares a street's bets since before; what it
thinks a four-player showdown costs was too little for narrow ranges, and was set anew.

## Where the time goes now

Terminals, nearly all of it. One evaluation, one thread, by hands a player (30-44 / 124-175 / 350-590): a fold 4 / 24 / 72 us, a showdown 6-7 / 83-88 / 160-175 us. Under ICM with 27-44
hands, everybody in: 82 us, before few hands were gone through apart. (Earlier versions of this page had numbers about 30 us too high: the program that timed them worked out the payoffs by class anew for every end.)

Under ICM the time grows with the square of the ranges, about 10 cycles for a pair of hands.

## Three players

Their kernels are untouched: the same regrets bit for bit after 200 iterations. Wide chips 0.608 -> 0.600 s, wide ICM 1.192 -> 1.156 s, narrow 0.0353 -> 0.0342 s
(medians of 7, 200 iterations, one thread; before and after were not run in turn this time: no slower, is all it says).

Does the same idea make ICM for three players quicker? No. Its kernel (`semi`) is already a sweep over running masses: about 200 us a showdown, 1.5x
one for chips. Counting by pairs (`general`) took 4,785 us on the same terminals.

## Five and more players (a reckoning, nothing measured; the plan: `docs/design/five_way_2027-01.md`)

A fourth opponent takes the method one level up. A hand that enters then asks for the deals of three others beside it, what a hand that is *read* costs
today; and a hand that is read needs two linked opponents between the traverser's two cards, a product of whole tables (52 times a row). By that count one
terminal costs 10 to 50 times as much, and a tree of five has more of them. Drawing the fifth player's hand at random each iteration and counting the other three
opponents exactly costs about what four players cost, with noise that averages out. That is the one to try first; the accuracy check would have to draw too, or take its time.
