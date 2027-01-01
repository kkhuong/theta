# Three players: ends of a hand counted by the weights of pairs (2027-01-01)

The method: `docs/reference/multiway.md`, "Three players, many hands" (`showdown/pairs.rs`). Intel Xeon at 2.1 GHz, 4 threads, both builds for that processor, nothing else
running; the machine's speed still moves by 10 to 20 % between runs, so only the larger differences mean something.

## Whole solves

Chips, 30 in the pot, 60 / 15 / 35 behind, bet 50 % or all-in and one all-in raise; on a flop only all-in afterwards. Board Qh9c5d(2s)(7h). Rows: `rows.jsonl`; medians of 5, flops one run.

| Spot | Hands each | A round before | After | To 0.3 % of the pot, before | After |
|---|---|---|---|---|---|
| River | 28 to 44 | 0.14 ms | 0.14 ms | 0.008 s | 0.008 s |
| River | 124 to 172 | 0.75 ms | 0.65 ms | 0.040 s | 0.040 s |
| River | 309 to 434 | 1.59 ms | 1.22 ms | 0.085 s | 0.074 s |
| Turn | 31 to 44 | 4.3 ms | 4.4 ms | 0.41 s | 0.39 s |
| Turn | 127 to 176 | 22.0 ms | 19.6 ms | 1.46 s | 1.37 s |
| Turn | 319 to 448 | 69 ms | 52 ms | 4.1 s | 3.0 s |
| Flop | 31 to 44 | 213 ms | 187 ms | | |
| Flop | 127 to 180 | 1,572 ms | 1,549 ms | | |

On a flop about a third of the ends are all-ins before the river. They are still priced one by one in the walk from node to node, which does not come by here; why the
other ends gain so little there was not looked into. With branch `theta-multiway-walk-0101`, which
sends them through the phases, the two together took the widest turn to 45 to 48 ms, the wide turn to 18, the flops to about 120 and 1,015 ms (a trial merge).

## One end of a hand

Microseconds, one thread, x86-64-v3, half of the opponents' hands there / nine in ten. A sweep of `lanes.rs` takes the whole time even if only some of its four places are filled.

| Hands each | By pairs (f32), three in | A sweep for four, three in | By pairs, one folded | A sweep for four, one folded |
|---|---|---|---|---|
| about 40 | 1.5 / 1.9 | 5 / 5 | 1.4 / 1.5 | 1.4 / 1.6 |
| about 150 | 7 / 10 | 27 / 28 | 4.6 / 6.0 | 9 / 9 |
| 370 to 400 | 17 / 24 | 125 / 130 | 11 / 16 | 40 / 44 |

(The sweeps were timed on other random ranges of the same size.) Why it pays: on turns a sweep held 3.1 ends with three in and 2.2 with one folded, of four.

What made the difference while writing it: rows aligned to a cache line and all tables in one block (1.5 and 1.3 times), f32 in place of f64 (1.3), a list of live hands without a branch. Tried
without gain: four of the traverser's hands read at once, his hands read in runs where no opponent ties.

## The same answers

- Every value against the kernels before, on 120 random rivers: in f64 but for the last digit, in f32 within 2e-7 of the scale, blocked hands exactly 0 (`pairs::tests`).
- **f32 does not limit a solve.** Rounds until nobody can gain 0.1 / 0.02 / 0.005 % of the pot, before and after: four rivers of 309 to 434 hands the same to the round, four turns of 127
  to 176 within 10 (one within 30 of 480). The check itself is in f64.
- No recorded answer moved.
