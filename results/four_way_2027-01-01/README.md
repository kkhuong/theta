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
| River, middle | 27-44 | 100 | 0.57 s | 0.25 s | 0.113 s | 0.066 s | 1.7x |
| River, thin | 6-10 | 200 | 0.15 s | 0.10 s | 0.063 s | 0.054 s | 1.2x |
| Turn, middle | 30-44 | 20 | 10.7 s | 4.30 s | 1.49 s | 0.79 s | 1.9x |
| Turn, thin | 6-10 | 50 | 1.4 s | 1.15 s | 0.46 s | 0.25 s | 1.8x |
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

### Wide ranges: what an end costs

Cycles of each step where every opponent has many hands (`deals.rs`), by hands a player, one thread:

| | 60 | 160 | 450 | 800 |
|---|---|---|---|---|
| A card read, before | 736 | 924 | 1,552 | 2,371 |
| A card read, now | 350 | 352 | 350 | 350 |
| A hand enters, before | 129 | 127 | 131 | 134 |
| A hand enters, now | 178 | 217 | 296 | 389 |

Three changes: products of two opponents' tables are kept up to date, not made anew for each card; what is the same for every card is worked out once; and a hand that enters while another opponent has none in yet changes nothing for him.
Seconds, 4 threads, medians of 7, before and after in turn:

| Spot | Iterations | Before | Now | |
|---|---|---|---|---|
| River, 124-175 hands | 30 | 0.263 | 0.240 | -9 % |
| River, 350-590 | 10 | 0.237 | 0.199 | -16 % |
| Turn, 350-590 | 1 | 1.938 | 1.568 | -19 % |
| River, 350-590, ICM | 2 | 1.025 | 0.981 | -4 % |

Ranges under 50 hands go the other way and take the same time. Half to two thirds of a wide end is now spent on hands that enter.

Again with main of 1 January merged in, on a busier computer (4 threads, 7 to 9 runs in turn, the quickest and the median): river of 124-175 hands -16 and -7 %,
river of 350-590 -23 and -25 %, turn of 350-590 -15 and -22 %. Under ICM the quickest run was 12 % slower and the median 7 % quicker: no difference that can be told.

Tried and dropped: hands of equal strength enter all at once, as they share cards (12 hands A K have 7 cards). The values were the same. The time was not better on the river of 350-590
hands, and 5 and 20 % worse on the river of 124-175 and the turn: on average 2 to 4 tied hands enter together, too few to pay for sorting them by card.

### One table of pairs

Three players (`three_way.rs`) and four with few hands (`few_hands.rs`) kept the same sums over two opponents' pairs in a table each. Now it is one (`pairs.rs`). Seconds on one thread, old and
new in turn, the quickest of 15 runs (a second look at the same program moves by 1 to 2 %):

| Spot | Old | New | |
|---|---|---|---|
| 3 players, river, middle | 0.105 | 0.105 | +0.4 % |
| 3 players, river, wide | 0.152 | 0.152 | +0.0 % |
| 3 players, river, widest | 0.255 | 0.255 | -0.1 % |
| 3 players, turn, middle | 0.331 | 0.326 | -1.6 % |
| 3 players, turn, wide | 0.383 | 0.385 | +0.5 % |
| 3 players, flop, thin | 0.429 | 0.435 | +1.4 % |
| 3 players, flop, middle | 0.587 | 0.579 | -1.3 % |
| 3 players, prizes, turn, middle | 0.240 | 0.240 | +0.0 % |
| 3 players, prizes, turn, wide | 0.263 | 0.265 | +0.6 % |
| 3 players, prizes, flop, middle | 0.825 | 0.807 | -2.2 % |
| 3 players, prizes, river, widest | 0.224 | 0.226 | +1.0 % |
| River, thin | 0.180 | 0.180 | -0.4 % |
| River, middle | 0.255 | 0.256 | +0.6 % |
| River, narrow | 0.271 | 0.270 | -0.3 % |
| Turn, thin | 0.333 | 0.335 | +0.7 % |
| Turn, middle | 0.596 | 0.600 | +0.6 % |
| Flop, thin | 2.429 | 2.463 | +1.4 % |
| River, wide | 0.389 | 0.383 | -1.4 % |
| River, widest | 0.312 | 0.307 | -1.6 % |
| River, one player middle, three widest (`one_few_river`) | 0.593 | 0.594 | +0.1 % |

What does not serve both is how a hand enters. By whole rows, as three players with many hands want it, four players with few hands were 4 to 12 % slower: a question had to look in both
directions, and with few hands a row is longer than the list. By whichever is shorter: up to 6 % slower. So the table has both, chosen when it is compiled. Four players stay in f64: no digit is lost.

Tried for three players and dropped: four of the traverser's hands read side by side, as four players do (11 spots, 11 runs each: -1.6 to +3.0 %, no gain). Only the rows that were written are
cleared already.

### Few deals

Under ICM and bounties, ends with few ways to give everybody a hand are gone through deal by deal. The limit, seconds for 100 iterations of an ICM river on one thread, by hands a player
(stacks, board and bets of `river_narrow_icm`, single combos; 0: never):

| Hands | 0 | 300 | 1,000 | 2,000 | 3,000 | 10,000 | 30,000 |
|---|---|---|---|---|---|---|---|
| 3 | 0.068 | 0.041 | 0.042 | 0.042 | 0.042 | 0.042 | 0.041 |
| 5 | 0.141 | 0.107 | 0.100 | 0.099 | 0.100 | 0.100 | 0.099 |
| 7 | 0.159 | 0.138 | 0.142 | 0.143 | 0.144 | 0.144 | 0.144 |
| 10 | 0.328 | 0.262 | 0.257 | 0.279 | 0.292 | 0.324 | 0.324 |
| 14 | 0.649 | 0.553 | 0.503 | 0.513 | 0.532 | 0.646 | 0.705 |

### Likely hands that block each other

Rivers for chips where nearly all of everybody's weight lies on a few hands that block each other, all other hands at 1e-7 (the second: 1e-5). Seconds for the iterations and, after the slash, for the check; 4 threads, medians of 3.
Kings: two combos of KK each on Ks 9d 4c 2h 8d (`spots/kings_*`). Four likely: three combos of KK and one of AK or KQ (`four_likely_*`). Aces: every Ad and Ac with a card from K to 8 on As Ah 7c 4d 2s, 46 likely hands (`aces_*`).

| Likely hands | Hands | Iterations | Main | Every such hand with care | Now |
|---|---|---|---|---|---|
| Kings | 86-104 | 2 | 0.124 / 0.249 | 3.80 / 8.7 | 0.039 / 0.058 |
| Kings | 46-64 | 5 | 0.064 / 0.014 | 0.64 / 0.077 | 0.033 / 0.008 |
| Kings | 352-558 | 1 | 3.56 / 11.4 | over 60 | 0.61 / 0.28 |
| Four | 87-105 | 2 | 0.173 / 0.258 | | 0.105 / 0.129 |
| Four | 46-65 | 5 | 0.123 / 0.083 | | 0.107 / 0.058 |
| Four | 352-558 | 1 | 4.19 / 11.9 | | 0.38 / 0.82 |
| Aces | 104-128 | 2 | 0.424 / 0.427 | 17.8 | 0.377 / 0.486 |
| Aces | 77-95 | 5 | 0.601 / 0.220 | 10.7 / 7.1 | 0.528 / 0.244 |
| Aces | 352-558 | 1 | 4.89 / 11.1 | | 1.81 / 3.30 |

Measured before the last change (below), which on these spots costs at most 1.7 times what main takes (Aces, 77-95) and little elsewhere.

**No hand left over.** With a bound on the time, some hands kept values that were wrong. River As Ks 9d 4c 2h, chips, pot 30, stacks 60 / 15 / 35 / 20, 50 hands a player: the nine AK at uneven weights 0.3 to 1, all
others at the weight below. What the worst hand of a player that the AK hands block could still gain, in chips, after learning with the bound and without:

| Weight of the others | Iterations | With the bound | Without |
|---|---|---|---|
| 1e-8 | 1,000 | 0.006 | 0.000 |
| 1e-9 | 200 | 0.745 | 0.057 |
| 1e-9 | 1,000 | 1.355 | 0.006 |
| 1e-10 | 1,000 | 8.396 | 0.149 |

It took between 16 % less and 38 % more time there. On seven ordinary spots (rivers and turns, chips and ICM) both give the same bits in the same time. Seconds for the iterations with the other hands at still smaller weights, main and now (one run each, a loaded
machine: only the comparison counts):

| | 1e-7 | 1e-9 | 1e-11 |
|---|---|---|---|
| Kings, 86-104 | 0.25 / 0.08 | 0.26 / 0.07 | 0.25 / 0.50 |
| Four, 87-105 | 0.37 / 0.18 | 0.34 / 0.15 | 0.34 / 1.5 |
| Aces, 77-95 | 1.2 / 2.1 | 1.3 / 2.3 | 1.2 / 19 |
| Aces, 104-128 | 0.84 / 0.85 | 0.79 / 1.5 | 0.81 / 24 |
| Aces, 352-558 | 10.5 / 4.0 | 10.0 / 4.6 | |

Ranges like the last column are made up; main's values are wrong there. Another reader's spots of this kind, on a quiet machine: up to 2.2 times as long as main at 1e-7, 2.9 times at 1e-9 (the check 3.7 times), 25 times at 1e-12. The longest found: AK nearly always, 324-542
hands a player, all others at 1e-11: 56 seconds an iteration. A normal range with rare hands at 1 to 0.01 % never comes here. Stop gives the first iteration up at the next end of a hand; a later one is waited for, as its solve
would be lost.

A step with care (a hand of one opponent with one of the second) takes about 0.1 us. How many are always allowed before the hands are gone through, seconds for the iterations:

| | 300 | 1,000 | 3,000 |
|---|---|---|---|
| Kings, 86-104 | 0.035 | 0.040 | 0.044 |
| Four, 87-105 | 0.098 | 0.103 | 0.120 |
| Four, 46-65 | 0.089 | 0.094 | 0.137 |
| Aces, 77-95 | 0.433 | 0.428 | 0.464 |

### The estimate

Seconds of processor time an iteration, one thread: measured, the mean of 20 to 200 iterations as they come in a solve (4 to 10 for the slowest), and said,
times 0.55, this computer's own speed (`theta tune` finds it; here the mean of eight spots of three players in `../multiway_walk_2027-01-01/spots`).
Measured anew after that work came in: our own fold is counted once, and all-ins with few hands are kept between rounds.

| Spot | Measured | Said | Said / measured |
|---|---|---|---|
| River, thin (6-10 hands) | 0.00022 | 0.00017 | 0.78 |
| River, middle (27-44) | 0.0021 | 0.0013 | 0.63 |
| River, narrow (46-62) | 0.0026 | 0.0035 | 1.33 |
| River, wide (124-175) | 0.0144 | 0.0153 | 1.06 |
| River, widest (350-590) | 0.060 | 0.051 | 0.85 |
| Turn, thin | 0.0195 | 0.0212 | 1.09 |
| Turn, middle | 0.273 | 0.237 | 0.87 |
| Turn, narrow | 0.305 | 0.330 | 1.08 |
| Turn, widest | 4.37 | 4.86 | 1.11 |
| Flop, thin | 0.91 | 1.10 | 1.21 |
| Flop, narrow, check or all-in | 0.82 | 0.82 | 0.99 |
| ICM, river, 3 / 7 / 14 hands each | 0.00027 / 0.00098 / 0.0037 | 0.00035 / 0.00080 / 0.0023 | 1.28 / 0.82 / 0.61 |
| ICM, river, middle | 0.0071 | 0.0056 | 0.80 |
| ICM, river, narrow | 0.018 | 0.020 | 1.11 |
| ICM, river, wide (124-175) | 0.135 | 0.102 | 0.75 |
| ICM, river, widest | 1.09 | 1.16 | 1.06 |
| ICM, turn, thin | 0.045 | 0.072 | 1.62 |
| ICM, turn, middle | 0.89 | 1.04 | 1.18 |
| ICM, turn, narrow | 1.12 | 1.42 | 1.27 |
| ICM, flop, 3 hands each | 0.041 | 0.033 | 0.81 |

The thin flop took 2.26 s and the middle turn 1.54 s an iteration on main before this merge (`../multiway_walk_2027-01-01`, the same spots).

## Cores

A river uses them: 1 to 4 threads is 3.7x with wide ranges, 3.2x with narrow ones, 3.5x under ICM. The walk shares a street's bets since before; what it
thinks a four-player showdown costs was too little for narrow ranges, and was set anew.

## Where the time goes now

Terminals, nearly all of it. One evaluation, one thread, by hands a player (30-44 / 124-175 / 350-590): a fold 4 / 24 / 72 us, a showdown 6-7 / 83-88 / 160-175 us. Under ICM with 27-44
hands, everybody in: 82 us, before few hands were gone through apart.

Under ICM the time grows with the square of the ranges, about 10 cycles for a pair of hands.

## Three players

Their kernels are untouched: the same regrets bit for bit after 200 iterations. Wide chips 0.608 -> 0.600 s, wide ICM 1.192 -> 1.156 s, narrow 0.0353 -> 0.0342 s
(medians of 7, 200 iterations, one thread; before and after were not run in turn this time: no slower, is all it says).

Does the same idea make ICM for three players quicker? No. Its kernel (`semi`) is already a sweep over running masses: about 200 us a showdown, 1.5x
one for chips. Counting by pairs (`general`) took 4,785 us on the same terminals.

## ICM with wide ranges (a reckoning, nothing measured)

A 52 x 52 table of the deals that hold both of two cards would avoid going through every pair of hands. It would gain at most about 2x from 450 hands a player, and nothing below about 250. Not built.

## Five and more players (a reckoning, nothing measured; the plan: `docs/design/five_way_2027-01.md`)

A fourth opponent takes the method one level up. A hand that enters then asks for the deals of three others beside it, what a hand that is *read* costs
today; and a hand that is read needs two linked opponents between the traverser's two cards, a product of whole tables (52 times a row). By that count one
terminal costs 10 to 50 times as much, and a tree of five has more of them. Drawing the fifth player's hand at random each iteration and counting the other three
opponents exactly costs about what four players cost, with noise that averages out. That is the one to try first; the accuracy check would have to draw too, or take its time.
