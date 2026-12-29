# Theta and GTOpen side by side, 2026-12-29

[GTOpen](https://github.com/MatthewPDingle/GTOpen) (Apache-2.0) is another open solver. The same spots were solved by both
on one machine, **on the CPU only** (no GPU: both have GPU paths, not tested here).

**In short**
- **The answers are the same**, as far as an accuracy of 0.1 % of the pot lets them be. Each program's strategy was also
  measured by the other one, and the two agree on how good it is. No wrong answer was found in either.
- **Theta was faster on the turns** (2.8 to 4.3 times, the default settings of each) **and on two of the three flops**
  (1.7 to 1.8 times). The largest flop is closer: 1.3 times, on a machine whose times moved by up to 47 % there. Rivers
  take milliseconds in both.
- **GTOpen needs less memory** with its default settings on most spots; stored alike (16 bits both) it is about even on the
  largest flop.
- **One weakness of Theta's found:** on the dry flop its accuracy jumped the wrong way near the target, and it looked
  again only 200 iterations later. That cost nearly half of the solve.

## The game

100 chips = 1 big blind. All spots, ranges and sizes are in `spots.mjs`, written for this comparison. No sizing rule that
one program has and the other has not: all-in thresholds off, no rounding to whole chips, no merging of sizes, bunching off.

| | Read the same by both |
|---|---|
| Bet | % of the pot |
| Raise | % of the pot after calling |
| `a` | all-in; Theta then also lets OOP lead all-in into the last aggressor, so GTOpen was given that lead |
| Rake | 5 %, at most 3 bb, in the two raked spots |
| Accuracy | the mean of what the two players could still win with a best response, in % of the starting pot. GTOpen's own rule; Theta's `accuracy_of: "mean gain"` (its default, the larger of the two, is stricter) |

The trees were compared node by node, actions and amounts, before the answers: **every tree is the same**. The two large
flops were walked on a sample of 4 turn and 4 river cards (19,404 nodes); the others in full. That check found two
mismatches in our own first menus (the all-in lead, and an all-in turn bet), which were put right and timed again.

## Answers, both solved to 0.1 % of the pot

| Spot | Nodes compared | EV of OOP, GTOpen / Theta (chips) | Difference in game value, % of the pot | EV difference of single hands, mean / most, % of the pot | Exploitability by its own count, GTOpen / Theta, % of the pot | GTOpen's strategy measured by Theta | Theta's measured by GTOpen |
|---|---|---|---|---|---|---|---|
| River, single-raised, Kd8s4c2h9s | 69 | 478.59 / 478.74 | 0.012 | 0.24 / 0.65 | 0.097 / 0.092 | 0.097 | 0.090 |
| River, 3-bet pot, QsTd6d6h3c | 33 | 2138.23 / 2138.45 | 0.006 | 0.09 / 0.44 | 0.088 / 0.078 | 0.088 | 0.076 |
| River, raked, Kd8s4c2h9s | 69 | 443.50 / 443.64 | 0.011 | 0.31 / 1.24 | 0.095 / 0.072 | 0.095 | 0.070 |
| Turn, single-raised, Jh7d3cTs | 12,477 | 322.51 / 322.51 | 0.000 | 0.04 / 0.17 | 0.096 / 0.088 | 0.096 | 0.068 |
| Turn, 3-bet pot, AsTh5s8c | 5,265 | 1654.64 / 1654.52 | 0.005 | 0.06 / 0.26 | 0.069 / 0.071 | 0.069 | 0.069 |
| Turn, raked, Jh7d3cTs | 12,477 | 286.78 / 286.78 | 0.000 | 0.04 / 0.26 | 0.099 / 0.080 | 0.099 | 0.060 |
| Flop, wet, 3-bet pot, JhTh6c | 397,570 | 1147.20 / 1147.22 | 0.001 | 0.22 / 0.37 | 0.083 / 0.076 | 0.083 | not finished |
| Flop, one suit, Qs8s3s | 19,404 (sample) | 216.02 / 216.01 | 0.003 | 0.04 / 0.21 | 0.094 / 0.080 | not done | not done |
| Flop, dry, Ks7d2c | 19,404 (sample) | 171.05 / 171.00 | 0.008 | 0.23 / 0.85 | 0.093 / 0.057 | not done | not done |

- "Single hands": the EV of each hand at the start, the worse of the two players.
- **The two last columns are the neutral check.** GTOpen's strategy was written into every decision of Theta's tree, and
  Theta's exact best response measured it. The other way, one player was held to Theta's strategy and GTOpen solved the
  other one against it. That second solve stops short of perfect (0.001 % on the rivers and the 3-bet turn, 0.01 % on the
  other turns), so it can read up to twice that too low. Raked, it is the mean of what the free player gains over his EV in Theta's answer.
- **Where single hands differ more than 0.1 %** it is not an error of either: exploitability is an average over the range, and what
  a hand earns depends on how the *other* player mixes hands that are indifferent. The largest, 9h9c for IP on the raked
  river, is 1.24 %. Solved ten times closer (0.01 %) the ranges' EVs are 0.001 % of the pot apart at most on the five spots
  tried (three rivers, two turns), and the largest hand 0.31 %.
- **Frequencies** at the first decisions: within 2.5 points everywhere but one. IP on the 3-bet turn after a check bets
  75 % of the pot 16.5 % of the time in GTOpen and 12.4 % in Theta (33 %: 16.9 and 19.4; check: 66.6 and 68.2), with the
  EVs 0.005 % apart: the sizes earn the same. There are many equilibria; this is two of them.

Other games, each solved closer than 0.02 % of the pot or 0.0001 bb:

| Game | GTOpen | Theta |
|---|---|---|
| River with prizes 50/30/20 (12 bb pot, 34 bb behind, a third player with 25 bb): OOP / IP, prize units over giving up | 1.2727 / 1.9431 | 1.2727 / 1.9439 |
| the same: OOP checks / bets 33 % | 82.5 / 17.5 % | 83.5 / 16.5 % |
| Three-player river Qh9c5d2s7h (9 bb pot, 20 bb each): EVs, bb | 2.3118 / 3.3952 / 3.2930 | 2.3111 / 3.3932 / 3.2957 |
| Push or fold, 10 bb, chips: SB pushes / BB calls | 58.28 / 37.37 % | 58.28 / 37.37 % |
| the same: EV of the SB, bb | -0.04537 | -0.04537 |
| Push or fold, 10 bb, prizes 50/30/20, a third player with 10 bb: pushes / calls | 63.56 / 23.33 % | 63.55 / 23.28 % |

GTOpen gives prize EVs as chips; they are turned into prize units here by the prizes over the chips in play (100 / 105).
With prizes or three players the players' EVs do not have one fixed value, so small differences between two good answers are normal.
These games were compared for their answers, not timed.

## Times to 0.1 % of the pot

Median (least to most). Rivers and the 3-bet turn 7 runs, other turns and the wet flop 3, the one-suit flop 2, the dry
flop as shown. Every run a new process, the setups in turn, nothing else running.

| Spot | GTOpen, default (16 bit) | GTOpen, best (`--f32`) | Theta, portable build | Theta, as its setup builds it |
|---|---|---|---|---|
| River, single-raised | 24 ms (23-29) | 18 ms (18-22) | 15 ms (15-16) | 14 ms (12-15) |
| River, 3-bet pot | 4 ms (3-4) | 3 ms (3-3) | 4 ms (3-5) | 3 ms (3-4) |
| River, raked | 31 ms (31-37) | 24 ms (23-28) | 20 ms (18-26) | 16 ms (15-17) |
| Turn, single-raised | 5.06 s (4.44-5.11) | 4.23 s (4.00-4.65) | 2.26 s (2.12-2.40) | 1.81 s (1.55-1.88) |
| Turn, 3-bet pot | 0.43 s (0.41-0.45) | 0.41 s (0.37-0.45) | 0.13 s (0.11-0.15) | 0.10 s (0.09-0.12) |
| Turn, raked | 4.56 s (4.49-4.74) | 4.15 s (3.91-4.17) | 2.07 s (1.93-2.09) | 1.62 s (1.23-1.67) |
| Flop, wet, 3-bet pot | 7.95 s (7.45-8.10) | 8.06 s (7.93-8.27) | 4.84 s (4.73-4.87) | 4.43 s (4.43-4.67) |
| Flop, one suit | 107 s (106-107) | 83 s (81-85) | 73 s (72-74) | 62 s (61-62) |
| Flop, dry | 298 s (237-349; 3 runs) | 261 s (229-294; 2) | 270 s (239-302; 2) | 230 s (223-235; 3) |

**The default columns do not compare like with like in memory:** GTOpen's default keeps its numbers in 16 bits, Theta's in
32 where the tree fits. On the dry flop, stored alike:

| Dry flop | Solve | Iterations | Per iteration | Reached | Peak memory |
|---|---|---|---|---|---|
| GTOpen, 16 bit (default) | 298 s (237-349; 3 runs) | 300 | 0.99 s | 0.093 % | 1,280 MB |
| Theta, 16 bit (`storage: "16bit"`) | 147 s (139-155; 2) | 233 | 0.63 s | 0.081 % | 1,199 MB |
| GTOpen, 32 bit | 261 s (229-294; 2) | 300 | 0.87 s | 0.098 % | 2,338 MB |
| Theta, 32 bit (default) | 230 s (223-235; 3) | 433 | 0.53 s | 0.057 % | 2,206 MB |

Iterations, time per iteration and peak memory elsewhere (GTOpen default / Theta as its setup builds it):

| Spot | Iterations | Per iteration | Peak memory, MB |
|---|---|---|---|
| River, single-raised | 140 / 150 | 0.17 / 0.09 ms | 12 / 39 |
| River, 3-bet pot | 90 / 96 | 0.04 / 0.03 ms | 12 / 29 |
| River, raked | 170 / 187 | 0.18 / 0.09 ms | 12 / 35 |
| Turn, single-raised | 290 / 333 | 17.4 / 5.4 ms | 34 / 73 |
| Turn, 3-bet pot | 120 / 96 | 3.6 / 1.1 ms | 22 / 40 |
| Turn, raked | 250 / 283 | 18.2 / 5.7 ms | 36 / 73 |
| Flop, wet, 3-bet pot | 90 / 96 | 88 / 46 ms | 216 / 203 |
| Flop, one suit | 280 / 333 | 381 / 185 ms | 1,252 / 667 |

**Past the target, and how often each looks.** Both stop only where they measure their accuracy, and both choose when to look.
- GTOpen looked every 10 iterations at first, then every 20 to 40, and every 10 near the target. It ended 0.001 to 0.031
  points under 0.1 %.
- Theta looked at iterations 10, 20, 30, 50, 96, 150 and then where its trend says the target will be. It ended 0.008 to
  0.043 points under.
- On the dry flop Theta (32 bit) measured 0.122 % at iteration 187, then 0.484 % at 233, a jump the wrong way, and looked
  next at 433: 0.057 %. In 16 bits it did not jump and was done at 233. So Theta's 32-bit default was slower than its 16-bit
  mode there because of the jump and the long wait after it, not because of the arithmetic. (GTOpen had a smaller jump on this
  flop, 0.79 to 1.16 % at iteration 120, and looked again after 40.)

**Read the times with care**
- The dry flop's first runs were slower than its later ones in three of the four setups (GTOpen's default 349 s, then 237
  and 298 s). Differences under about a third say little there.
- The solve only: for GTOpen from `go` to the answer of `wait_for_solver`, measured from outside (its script tool prints no
  time), for Theta the time in its answer. Building the tree and starting are outside GTOpen's figure and small: whole
  processes differ from it by 0.01 to 0.1 s, Theta's by 0.01 to 3 s.
- "Best" was searched for both on two turns, one run each: GTOpen's three methods in both storages, and eight settings of
  Theta's. GTOpen's default method in 32 bits and Theta's defaults were the fastest. On the wet flop GTOpen's 16 bits were as fast.
- One kind of machine, with 4 threads. Other processors, more threads or a GPU can change the order.

## Not compared
GPU solves; four players; bounties; nodelocks as a feature; Theta's wet-flop strategy measured by GTOpen (stopped half way, it is slow); preflop beyond push or fold; the neutral check on the two large
flops; times of the ICM, three-player and push-or-fold games.

## Versions, settings, machine
- GTOpen 1.114.3, commit `5a914b42e6cf8917aa7e5c3a5c820cea6d470f86`, built as its documents say (`cargo build --release -p server`
  and `-p solver`, tuned for the processor by its own settings), Rust 1.100.1. Run through `solve-cli upi`; the other games through its server.
- Theta: this repository at `cf83bb9b`, Rust 1.101.0. "Portable": `cargo build --release`, `THETA_TUNE=off`. "As its setup builds it":
  the same with `-C target-cpu=native`, as `scripts/setup.sh` does by default, after `theta tune --quick`. `THETA_CACHE=off` in both.
- 4 cores of an Intel Xeon at 2.3 GHz (a virtual machine), 16 GB, Linux. Peak memory: `/usr/bin/time -v`.

## Again
Node 22, no packages. `configs.json` as described at the top of `times.mjs`.

    node answers.mjs --gtopen PATH/solve-cli --theta PATH/theta-website --out answers.json river_srp turn_3bp
    node answers.mjs ... --judge gtopen flop_wet3bp       # a big tree, one direction at a time (theta: the other)
    node answers.mjs ... --judge 0 --cards 4 flop_dry     # a sample of the cards, no check across
    node extras.mjs --server PATH/gto-server --cwd GTOPEN_FOLDER --theta PATH/theta --out extras.json
    node times.mjs --configs configs.json --out times.json --runs 3 turn_srp && node summary.mjs times.json

Raw numbers: `answers_raw.json`, `times_raw.json`, `flop_times_raw.json`.
