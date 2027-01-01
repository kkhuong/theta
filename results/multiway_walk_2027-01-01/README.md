# Three and four players: fewer showdowns in a round (2027-01-01)

Item 6 and 7 of `docs/design/multiway_speed_2027-01.md`. Intel Xeon at 2.1 GHz, 4 cores, one thread, release builds, 16-bit numbers. The spots (`spots/`) have the ranges and
stacks of that study: 30 in the pot, 60 / 15 / 35 (/ 20) behind, no ante, no rake; 50 % or all-in on the first street, on flops only all-in after it.
`cargo run --release -p theta-api --example multiway_profile -- spots/SPOT.json ROUNDS`.

## 1. An all-in before the river is priced once per board (`multiway/runouts.rs`)

Seconds of the last of so many rounds, one run of each build, one after the other.

| Spot | Hands | Rounds | Before | After | |
|---|---|---|---|---|---|
| Flop, middle | 44 / 31 / 32 | 6 | 0.680 | 0.567 | -17 % |
| Flop of one suit, middle | 44 / 31 / 32 | 6 | 0.206 | 0.171 | -17 % |
| Flop, thin | 9 / 6 / 6 | 6 | 0.180 | 0.166 | -8 % |
| Flop, wide | 180 / 127 / 164 | 2 | 4.308 | 3.030 | -30 % |
| Flop, middle, prizes | 44 / 31 / 32 | 6 | 0.800 | 0.708 | -12 % |
| Flop, thin, 4 players | 9 / 6 / 6 / 10 | 2 | 17.77 | 16.08 | -10 % |

Turns and rivers give the same bits (fingerprint of every stored number) in the same time. Flops move in the last digits: the boards are added in another order.

## 2. A walk stops at our own fold, where that settles what we lose (`Ctx::end_for`)

Seconds of all rounds, the median of 2 (flops) or 3 runs, the builds in turn; before = with 1.

| Spot | Rounds | Before | After | |
|---|---|---|---|---|
| River, wide | 400 | 0.245 | 0.179 | -27 % |
| Turn, middle | 30 | 0.348 | 0.323 | -7 % |
| Turn, wide | 30 | 2.126 | 1.979 | -7 % |
| Flop, middle | 12 | 6.718 | 6.270 | -7 % |
| Flop, thin | 12 | 1.794 | 1.699 | -5 % |

Prizes, bounties and bunching walk on as before. Each decision says who has folded: 8 bytes more.

## Recorded answers that moved (all by 2, chips only)

- `theta-postflop/tests/data/pinned_answers.tsv`: the four chip rows of 3+ players on a turn (`f32`, `16bit`, `low_memory`, `unlocked-at-20`), EVs and gains by less than 1e-6 chips.
- `theta-api/tests/golden/expected/postflop_multiway.json`: gains in the 7th digit, and the memory of the 8 bytes.

## Not measured

GTOpen beside it, and seconds to 0.3 % and 0.1 % of the pot. The time estimate before a solve still counts a flop's all-ins twice, so it says a little too much there.
