# K72r: theta vs postflop-solver after the 2026-12-15 engine work

`target-merge/release/theta-check flop_srp20` at main 22e399b, release build, 11 threads, both solvers back to back in one
process on the M3 Pro (no other solver or build running; 1-minute load average 12 at the start from the desktop apps).
Spot: Kh7d2c SRP, pot 1000, stacks 3500, bets 33 / 75 % + all-in, no ante (postflop: pot and stacks entered directly),
target 0.3 % pot exploitability.

| | iterations | time | exploitability | OOP value |
|---|---|---|---|---|
| theta | 230 | 112.6 s | 0.286 % | 26.083 % |
| postflop-solver | 270 | 163.9 s | 0.277 % | 26.089 % |

theta reaches the target 1.46x sooner. Value difference 0.006 % pot (allowed 0.663) -> PASS; per-hand EV mean
difference 0.183 % (OOP) / 0.323 % (IP). Process peak RSS 7.05 GB (theta's tree 4.2 GB of regrets and strategy sums).
Raw output: `check_k72r_quiet.txt`. Earlier run on a busy machine (2026-12-14): 224.2 s vs 328.2 s.
