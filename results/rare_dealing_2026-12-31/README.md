# Dealing rare spots (step 6 of `docs/design/finish_rare_spots_2026-12-29.md`)

## Worked out before the first edit

**What must come out.** Below a decision, hands h1..hn come with probability proportional to w1(h1) x .. x wn(hn), over the deals in which no two
share a card (w: the ranges). Today: draw all, start over on a clash. Right, but slow when the ranges want the same cards.

**A weight on every deal, as proposed: not built.** Dealing one player after the other from what still fits gives a deal the weight M2 x .. x Mn (the
mass that still fits). It is fair only if every sum it goes into carries it: regrets, average strategy, bucket weights, EVs, the counts of
`line_stats`; the visits, which the marks read, would count deals of nearly no weight as full ones; and `hand_histories` writes hands, which cannot
carry one. And it does not help where help is wanted: with three players on AA and traces of other hands nearly every deal is AA, AA, trace with a
tiny weight, and the deal that counts (the trace first) still never comes.

**Built instead: look ahead, then keep or drop.** The same distribution exactly, every deal with weight 1, so nothing after the dealing changes.
- u: how many cards of each rank are gone. B(c, u): the most combos of hand class c that can be left then (never fewer than there are).
- V_k(u) = sum over c of w_k(c) x B(c, u) x V_k+1(u + c), and V = 1 after the last player.
- Player k gets class c with probability w_k(c) B(c, u) V_k+1(u + c) / V_k(u), then one of B places; a place without a combo drops the whole deal.
- A deal that is kept had the probability product of (w B V' / V) x (1 / B) = w1 x .. x wn / V_1(dead cards): all V but the first cancel. That is
  the wanted distribution. A deal is kept with probability (mass that fits) / V_1, near 1 because only suits are not looked ahead at.

**What the change touches**
| Question | Answer |
|---|---|
| Who uses it | `solve_branch` (`iterate_branch`), `hand_histories` (`playout.rs`), `line_stats` (`linestats.rs`): all through `deal_branch_hands` |
| A second copy | `RangeDealer` (hands by combo on a given board): other weights (not alike in the suits), not touched. The GPU does not deal below a decision |
| Silent error | hands dealt in wrong shares: the test that counts all deals of a small case. A wrong bound B: the test of B against a count |
| Must not change | the whole hand (does not deal here); spots that fit often keep today's draws, bit for bit |
| Modes, payoffs, storage, saves | not touched: a deal is a deal |
| Threads | the table is made before the threads start and only read; the choice is by a count of trial draws, never by a clock |

## Proof

Linux, 4 cores, `--release`; "before" is the program without this change. 200,000 deals, 4 threads, ante 0.125bb from every player. Times are whole
runs of the program, opening the file included.

**1. All deals counted** (`mc/lookahead.rs`, tests): three and four players who want the same cards, with and without dead cards, 300,000 deals of
each way against the exact probability of every deal; nine players, hand class by hand class, against draw by draw; `B` against every
combination of suits. All within 4 standard deviations.

**2. Where drawing works, the same answers** (`fair.mjs`, 6 seeds each; "always": a build that looks ahead at practically every spot). The gap is the mean over hands
and actions; the second number is what other seeds alone give. z: EVs of all players, difference over its standard error.

| Spot | Build | Gap, points | Seeds alone | Largest z of an EV |
|---|---|---:|---:|---:|
| 3 players, chips, BB behind a jam and a call | always | 4.8 | 4.5 | 2.0 |
| 3 players, ICM, the same | always | 0.29 | 0.18 | 0.5 |
| 4 players, ICM, BB behind three all-in | always | 0.005 | 0.002 | 1.6 |
| 8 players, satellite, HJ behind two all-in | always | 0.07 | 0.11 | 0.8 |
| 6 players, chips, raises, BTN against an open | always | 2.7 | 2.6 | 1.1 |
| 8 players, ICM, five all-in on AA to QQ | shipped | 1.4 | 1.1 | 1.3 |
| the same, chips | shipped | 2.8 | 3.2 | 2.0 |
| 8 players, ICM, three all-in on AA with traces | shipped | 0.94 | 0.84 | 2.3 |
| the same, 30 other seeds | shipped | 0.33 | 0.61 | 2.3, another player |
| the same, chips | shipped | 4.3 | 5.1 | 2.3 |

Hand by hand the mean z² is 0.1 to 1.0 (chance: about 1.2 with six seeds), and 2 of about 1,500 strategies are beyond 4. Heads-up only one player has
a range when the other learns, so nothing can clash: the same draws as before.

**3. Rare spots** (`hung.mjs`, `fair.mjs`)

| Spot | `solve_branch` before | after | `line_stats` before | after |
|---|---:|---:|---:|---:|
| The spot that hung: six all-in, four on AA with traces of 0.00001 (100,000 deals) | refused; until 2026-12-30 over 2.5 hours | 0.17 to 0.25 s | refused | dealt |
| Five all-in on AA to QQ | 1.02 s | 0.25 s | 1.46 s | 0.19 s |
| Three all-in on AA with traces of 0.001 to 0.003 | 1.18 s | 0.31 s | 1.46 s | 0.17 s |

In the first, the small blind goes in with 0.28 % (one thread or several); every hand is learned but AA, which it cannot hold: the aces are gone.

**The two numbers in the code** (one thread; ranges like those of the hung spot, traces of 0.000001 and 0.001 of every hand):

| Players looked ahead at | Table | Time to make it | One deal | Kept |
|---:|---:|---:|---:|---:|
| 3 | 1,912 | 2 ms | 1.0 to 1.3 µs | 98 % |
| 4 | 20,307 | 24 ms | 1.0 to 2.0 µs | 98 % |
| **5** | 140,362 | 0.16 to 0.2 s | 1.1 to 3.0 µs | 98 % |
| 6 | 706,642 | 1.3 s | 1.7 to 5.6 µs | 86 to 92 % |
| 7 | 2,762,852 | 8 s | 1.8 µs | 86 % |

A plain draw takes 14 to 32 ns, so looking ahead wins where fewer than one in 50 to 100 fits (`SELDOM`). `MAX_AHEAD` is 5: a table is made for every player who
learns below the decision.

**4. Ordinary spots are not slower, and answer the same to the last bit** (`ordinary.mjs`, one thread but the last, medians of alternating runs, ms)

| Run | Before | After |
|---|---:|---:|
| Whole hand, 3 players, chips, all-in or fold, 1M deals | 752 | 744 |
| Whole hand, 6 players, ICM, raises, 300,000 | 631 | 623 |
| Below a decision, 3 players, 1M | 279 | 278 |
| Below a decision, 6 players with raises, 300,000 | 406 | 398 |
| The same, 1.5M (16 runs) | 1,547 | 1,540 |
| 3 players, 3M, 4 threads (answers differ from run to run, as before) | 1,019 | 1,044 |

The first version was 10 % slower on the six-player spot: the compiler no longer inlined the draw. Hence the two `inline(always)`.

**5. Seeds.** One thread: the same seed gives the same answer, ordinary and rare. Several threads share the regrets without locks, so a solve differs a
little from run to run, as before; `line_stats` is the same on any fixed number of threads.

## What stays

- **A rare spot rests on traces.** Four players on AA can only be dealt with a hand that one of them plays 0.001 % of the time. The answer is right for
  those ranges; whether they mean anything is for the mark "rare line" to say (step 5).
- **More than five very tight ranges** are still slow, and refused when none of 2 million tries fits.
- **HRC mode** deals rare spots this way too, so there it no longer repeats HRC's own draws.
- **Hands on a given board** (`RangeDealer`: `hand_histories` with a board, `line_stats` after the flop) still draw and start over.
- Not measured: macOS, bounties.
