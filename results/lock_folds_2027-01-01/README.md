# Nodelocks to a frequency: who folds to a bet the solve hardly ever makes (2027-01-01)

The mend of what results/lock_frequency_2027-01-01 (branch theta-lock-check-0101) found, and its measurement again on the mended program: 60 rivers and 12 turns, each
solved twice, by DCFR and DCFR+ to 0.02 % of the pot, the same nodelock on both, solved again. Two players, fit `ev`.

**In short: folds set against a bet the solve hardly ever makes now take the right hands (0 wrong of 45, was 16), and two good solves agree after it far more often (3 of 45 over
1 % of the pot apart, worst 1.5 %; was 15, worst 9.9 %). Folds to a bet the solve makes do not move at all, nor do bets, raises and calls.**

| Nodelock | Program | Nodelocks | Wrong hands (over 1 % of the pot) | Worst | EV over 1 % of the pot apart | Worst |
|---|---|---|---|---|---|---|
| folds to the usual bet | both | 72 | 0 | 0.0 | 0 | 0.5 |
| folds to a bet hardly made | before | 45 | **16** | 8.4 | **15** | 9.9 |
| | now | 45 | 0 | 1.0 | 3 | 1.5 |
| raises the usual bet 30 % | both | 62 | 0 | 0.0 | 5 | 4.3 |
| bets a size the solve bets 3 to 40 % | both | 33 | 0 | 0.0 | 4 | 3.9 |
| the same, under 3 % | both | 31 | 0 | 0.1 | 9 | 12.3 |

The answer now says of the last row that the solve hardly ever makes the bet (`rarely_played.rs`). "Before" is that study's count, which judges folds by the call alone; "now" takes the smaller of that and the
best other action (by the call alone: 1 wrong hand in 45, worst 1.0 %).

## Not every hand 1 % more often, but up to 1 %

The first study's rule let every hand bet 1 % more often against any bet. It counted no wrong hands and no wider spread against the usual bet, but did not hold the nodelock before against the one after: **7 of 72
moved by over 1 % of the pot, 13 % at worst** (Qd5d6hKs9s, prizes, a bet made 9 % of the time), because many hands lose the same by a fold and the 1 % put them in another order. The EVs of the solve had taken
wrong hands only against bets made under 0.1 % of the time, and two solves were apart only under 0.3 %. So the range is filled up to 1 %, by what is missing: 0 of 72 move, and the rare bets are mended as well.

## Open: the call set to a frequency

Not in the first study. Where the player can also raise, a nodelock of the **call** has the same fault, and is left as it was:

| Nodelock | Ranked by | Nodelocks | Wrong hands | Worst | EV apart | Worst |
|---|---|---|---|---|---|---|
| calls 55 % of a bet hardly made | the solve's EVs (as it is) | 21 | **9** | 3.9 | **8** | 6.6 |
| | every hand bets 1 % more, raises too | 21 | 1 | 1.2 | 6 | 8.3 |
| | every hand bets 1 % more, the call over the fold alone | 21 | 9 | 3.6 | 1 | 1.4 |
| calls 15 points more of the usual bet | the solve's EVs (as it is) | 54 | 0 | 0.0 | 4 | 3.0 |
| | every hand bets 1 % more, raises too | 54 | 0 | 0.4 | 6 | 3.7 |

The first way takes the right hands, but two solves agree hardly better after it (filled up to 1 % only, it would leave the usual bet alone; not measured). The second makes them agree but turns good raises
into calls. What is missing is a settled worth of the raise, as for bets. Until then: set the fold, not the call. (Where the fold is all there is beside the call, setting the call is setting the fold, and is mended.)

## How far to trust this

- "Wrong" against a bet made under 0.1 % of the time is counted against the range before the bet, close to what the rule ranks by. The EV column does not depend on that.
- The 1 % was not tuned here. No flops, rake, bunching or pots of three. A line of several streets is filled up bet by bet, and was not measured.

## Again

As in results/lock_frequency_2027-01-01, with its `check.rs`, and two more nodelocks in its `locks` (`calls 55 of a rare bet`, `calls the usual bet more`); `node table.mjs FILE...` on the unpacked `raw/`.
`raw/one_percent_more_for_every_bet.txt.gz` is the first study's rule (its `LR` lines: each nodelock before against after), `raw/calls_by_the_wider_range.txt.gz` the same for calls too; `LR` lines are in every file but
that one.
