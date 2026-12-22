# Preflop nodelocks and the flop values of the sampling rounds (2026-12-22)

Question for the owner's decision: in a preflop `nash` solve whose flop values come from sampling rounds (leaf net
or realization), when a seat is nodelocked preflop, should the rounds compute the flop values with the nodelock in
force? Measurement only: the default is unchanged.

**Today** (`theta-api` `nash/realize.rs`, `prepare`): the rounds play the game without the nodelocks; the nodelocks go
on only for the final sampling. The flop values (each hand's EQR at each flop end) are therefore computed from the
ranges of the game *without* the nodelock. **In force**: the nodelock is on from the first deal, so the rounds'
ranges, and with them the flop values, are those of the nodelocked game.

## Setup (every run)

- 6-max, 25bb stacks, SB 0.5bb, BB 1bb, **BB ante 1bb**, posted by the big blind **from the stack** (blind first, then
  the ante from what is left); no other seat posts an ante.
- Chip EV, general preflop tree, at most 3 players in a pot, 8 runouts a showdown, leaf net.
- 2 rounds of 5,000,000 deals, then 20,000,000 final deals; regrets carry over, averages restart each round (as
  `nash` does), counts from the final sampling (`count_from_here`).
- Seeds 1, 2, 3, the **same seeds both ways**. `±` below is the standard deviation over the three seeds.
- Code: `crates/theta-preflop/examples/nodelock_flop_values.rs` on branch `theta-nodelock-flops`, rebased on main
  bd125a1. Raw lines (one per run, JSON): `raw/six25_<nodelock>.jsonl`; the run logs beside them.

The three nodelocks:

| name | nodelock |
|---|---|
| wide_btn | BTN (folded to) opens 80% of hands to 2.3bb and folds the rest |
| overfold_bb | BB, facing the BTN's 2.3bb open after the SB folds, folds 65% of hands (continues the top 35%, free how) |
| tight_3bet | BB, facing the BTN's 2.3bb open after the SB folds, 3-bets small (7.59bb) only QQ+ and AK, never jams |

## Results: percent of the time, today -> in force

### wide_btn (BTN opens 80%)

| decision | action | today | in force |
|---|---|---|---|
| SB vs BTN open | fold | 57.7 ±0.6 | 62.1 ±0.0 |
| | call | 14.3 ±0.7 | 7.2 ±0.2 |
| | 3-bet small | 0.8 ±0.6 | 2.1 ±0.7 |
| | jam | 27.2 ±0.7 | 28.7 ±0.9 |
| BB vs BTN open, SB folded | fold | **9.9 ±1.9** | **1.6 ±0.0** |
| | call | 58.2 ±2.4 | 58.2 ±0.4 |
| | 3-bet small | **0.7 ±0.2** | **9.6 ±0.1** |
| | jam | 31.2 ±0.8 | 30.6 ±0.3 |

EV (bb): BTN +0.228 ±0.002 -> +0.219 ±0.001; SB +0.084 ±0.002 -> +0.062 ±0.002; BB -1.010 ±0.001 -> -0.984 ±0.004.

### overfold_bb (BB folds 65% vs the BTN open)

| decision | action | today | in force |
|---|---|---|---|
| BTN, folded to | fold | 55.4 ±0.3 | 55.4 ±0.2 |
| | open 2.3bb | 41.3 ±0.5 | 43.4 ±0.2 |
| | jam | 3.3 ±0.2 | 1.2 ±0.1 |
| SB vs BTN open | call | 12.6 ±0.2 | 10.8 ±0.2 |
| | 3-bet small | 1.5 ±0.2 | 0.4 ±0.1 |
| | jam | 18.1 ±0.2 | 20.7 ±0.2 |
| BB vs BTN open (fold nodelocked at 65%) | call | 13.7 ±0.2 | 10.9 ±0.0 |
| | 3-bet small | 0.6 ±0.3 | 3.8 ±0.4 |
| | jam | 20.7 ±0.4 | 20.3 ±0.4 |

EV (bb): BTN +0.366 ±0.001 -> +0.384 ±0.001; SB +0.009 -> +0.006 ±0.002; BB -1.075 ±0.001 -> -1.088 ±0.003.

### tight_3bet (BB 3-bets only QQ+/AK)

| decision | action | today | in force |
|---|---|---|---|
| BTN, folded to | fold | 53.1 ±0.5 | **62.5 ±0.4** |
| | open 2.3bb | **43.2 ±0.6** | **26.6 ±0.6** |
| | jam | **3.7 ±0.3** | **11.0 ±1.0** |
| SB vs BTN open | fold | 65.4 ±0.2 | 69.8 ±0.4 |
| | jam | 21.7 ±0.5 | 17.6 ±0.5 |
| BB vs BTN open, SB folded | fold | 35.6 ±0.3 | 27.2 ±0.1 |
| | call | 61.8 ±0.3 | 70.3 ±0.1 |
| | 3-bet small (nodelocked) | 2.6 | 2.6 |

EV (bb): BTN +0.378 ±0.002 -> +0.341 ±0.001; SB +0.016 -> +0.012 ±0.001; BB -1.092 ±0.001 -> -1.052 ±0.004.

Seats before the BTN move by under 1.5 points in all three; their EVs by under 0.005bb.

## Which is right

**In force.** A nodelock defines a different game: the nodelocked seat plays its fixed frequencies and everyone
else answers them. The flop values are each hand's EQR at a flop, and EQR depends on both ranges that reach that flop.
Today the solve answers the nodelocked preflop frequencies but values every flop as if the ranges there were the
un-nodelocked ones. That is two different games stitched together:

- wide_btn: today BB values defending against the BTN's normal ~45% opening range. Against the real 80% range BB's
  hands have more equity and realize more of it, and small 3-bets get called by (and play flops against) a much
  weaker range, so BB stops folding (9.9% -> 1.6% of the time) and 3-bets small 9.6% of the time instead of 0.7%.
  The SB's flat loses value with BB defending and squeezing more behind it (call 14.3% -> 7.2%).
- tight_3bet: when BB never 3-bets JJ, TT, AQ and the like, those hands sit in BB's calling range, so BB's flatting
  range is stronger than at equilibrium. Today the flops are valued against the equilibrium flatting range (which
  lost its strong hands to 3-bets), so a BTN min-raise looks better than it is. With the nodelock in force the BTN's
  hands realize less against the stronger flatting range: the BTN opens small 26.6% of the time instead of 43.2%,
  and jams 11.0% instead of 3.7% (a jam skips the flop).
- overfold_bb: the smallest change; the BTN's flops are now against BB's real top-35% continuing range, so the BTN
  jams less (3.3% -> 1.2%) and min-raises more.

Today's answer is an exploit of a nodelocked opponent computed with flop values from a game where that opponent
does not exist. The only thing in force does not capture is that the nodelock is preflop only: postflop both
players still play their best given the ranges that reach the flop, which is what the rounds compute either way.

Cost: none in deals (the same rounds run either way). One code consequence: the realization round cache
(`nash/realize.rs` `cache_key`) deliberately leaves the nodelocks out of its key today, because the rounds ignore
them; with the nodelock in force the key must include them, or a cached round from another nodelock would be reused.
(The leaf net keeps no round files, so leaf-net solves are not affected by this.)

Nothing in docs/USAGE.md or the leaf-net docs tells a user that flop values ignore a preflop nodelock today.

## The setting, and the morning switch

**Decided 2026-12-22 (owner): nodelocks re-solve the whole hand, so "in force" is the default.** The behaviour is a
setting: `postflop.nodelocks_in_rounds` (`postflop: leafnet` or `realization`), **default on**; `false` gives the old
behaviour. On, the call's `locks` / `frequency_locks` go on before the first
round (after `lock_after` deals, then `reset`), and the realization round files' key names them (off, or without a
nodelock, the key is unchanged, so existing round files stay valid). Tests: `crates/theta-api/tests/nodelocks_in_rounds.rs`.

The default is one line in `crates/theta-api/src/nash/realize.rs` (the argument default and both schemas read it):

    pub(crate) const NODELOCKS_IN_ROUNDS_DEFAULT: bool = true;

plus the "Preflop nodelocks and the flop values" bullet in docs/USAGE.md. No golden holds a nodelocked
leafnet/realization solve (none was re-recorded), and `tests/realize_cache.rs`'s nodelocked case passes
`nodelocks_in_rounds: false` explicitly (it tests the off path).

## Older runs

`results/preflop_audit_2026-12-21/raw/` holds the first runs (on b2e8a4b, before the realization fixes of
2026-12-21 reached main): wide_btn with 3 seeds today and 2 in force, plus hu60/three20/repeat runs for other
questions. Their wide_btn numbers agree with the table above within seed noise.
