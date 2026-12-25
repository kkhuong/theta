# Late jumps: why a solve can suddenly get worse late on (2026-12-24)

Branch `theta-late-jumps`. CPU only, on a shared 4-core x86 container: iterations are the measure, seconds only a hint.
No default changes. The definitions and spot lists were committed before the runs they describe.

Two different answers, never mixed below:
- **average**: the strategy averaged over the solve (f32 and 16-bit storage; DCFR). What a normal solve returns.
- **last iterate**: the strategy of the last iteration (`low_memory` and `compact`; DCFR+). What those two return.
- (diagnostic only) **current strategy** of a normal solve: never returned to anyone.

# Conclusions (16:55 UTC)

Late = a jump that starts from below 0.5 % of the pot. Average and last iterate are different answers and are never added together.

**1. What a user can get.** The exploitability shown is that of the strategy returned, in every storage mode and for every stop (Play's three loops with a clock were
the exception; fixed on this branch). A solve that reaches its target is never returned from a jump. A solve that ends at an iteration cap, a time limit or a cancel can be,
and is then almost never told that it had been better earlier.

**2. How often.** Averages: seldom and small. Last iterates: nearly always at some point, and large.

| 2-way, no bunching, chip EV | average t^2: spots with a late jump | last iterate, `low_memory` | last iterate, compact |
|---|---|---|---|
| rivers, 32 spots | 0 | 11 | 31 |
| turns, 32 spots, 600 iterations | 7 | 26 | 32 |
| turns, 128 spots, 1,200 iterations | 13 | not run | not run |
| flops, 16 spots, to 0.05 % | 2 | not run | not run |
| highest late jump | 0.110 to 0.625 % (turn) | 0.042 to 43.6 % (turn) | 0.143 to 45.6 % (turn) |
| turns, target 0.1 %, stopped at a cap / cancelled: share of stops in a jump | 1.1 / 1.1 % | 7.0 / 8.1 % | **12.2 / 13.4 %** |

The average on the 128 turns, spots with a late jump, by board type and stack (4 spots a cell):

| | 12bb | 25bb | 50bb | 97bb | all |
|---|---|---|---|---|---|
| rainbow high | 0 | 1 | 0 | 1 | 2 of 16 |
| two-tone high | 0 | 0 | 1 | 1 | 2 of 16 |
| monotone high | 1 | 1 | 0 | 0 | 2 of 16 |
| paired high | 0 | 1 | 0 | 0 | 1 of 16 |
| rainbow low | 0 | 1 | 0 | 0 | 1 of 16 |
| two-tone middle | 2 | 0 | 0 | 0 | 2 of 16 |
| monotone middle | 0 | 0 | 0 | 0 | 0 of 16 |
| paired low | 0 | 2 | 1 | 0 | 3 of 16 |
| all | 3 of 32 | 6 of 32 | 2 of 32 | 2 of 32 | **13 of 128** |

No board type or stack stands out beyond what counts this small can show. Compact has a late jump in every one of its 32 turn cells.

Other games: ICM turns, 7 of 32 averages with a late jump; nodelocks 0 of 18; marginal bunching 3 of 36; exact bunching 4 of 9 (25bb); 3-way turns 0 of 24, 3-way flops 1 of 8. The last iterate jumps late in most solves of
every one of these where it was run.

**3. Why.** A hand's step is about its instantaneous regret over the sum of its positive regrets. Once that sum has shrunk too far, the players' alternating updates overshoot, the
current strategy runs away and the average follows. Shown by switching it off: regrets four times larger (smaller steps) stopped every jump on the 11 turns and 2 flops that had one; four times smaller
made every spot tried jump. Precision, storage, bunching and locks change *which* spot jumps. Shown for DCFR averages; for the last iterate (DCFR+) the cause was not tested separately.

**4. The fix candidate** (`+h100`: positive regrets no longer discounted from iteration 100; t^2; off by default, CPU only). On 96 turns not used to find it: late jumps 6 to 0 (p = 0.031),
iterations to 0.5 / 0.3 / 0.1 / 0.05 % 0.99 / 0.98 / 0.99 / 1.00x, but over 10 % slower on 10 and 9 of 96 at the two tight targets, and a typical turn 4 to 9 % worse at a fixed iteration late on. 16 flops: 2 to 0, no
cost at the targets. With t^4 it leaves 3 of 13. It did not help the last iterate on rivers, the mode where jumps matter most.

**Recommendation**
- **Do not make the fix a default, and do not port it to the GPU kernels now.** It insures the averages, which rarely need it, at a small price, and does nothing for `low_memory` and compact. Keep it as an option, off.
- **Build the message first** ("was at X % at iteration N, ends at Y %"), for every mode and stop, cancel included. It is small, changes no solve and covers the case users meet.
- **Then look at the last iterate itself**, compact first, since `storage: auto` picks it for big trees: its cause, and what a cancelled solve should return. Not studied here.
- t^4 against t^2 is a separate choice: sooner at every target on turns, flops and ICM (0.85 to 0.96x), with more late jumps on turns (22 against 13 of 128).

**Covered** (spots per mode; every board type unless stated)

| | average | last iterate | not covered |
|---|---|---|---|
| 2-way rivers | 32: 12, 25, 50, 97bb | 32, both storages | |
| 2-way turns | 128: all four stacks | 32, both storages | |
| 2-way flops | 16: 7 / 3 / 3 / 3 at 12 / 25 / 50 / 97bb | none | most type x stack cells |
| ICM turns | 32: all four stacks | 18: 9 at 25 and 97bb | compact; flops, rivers |
| nodelock, turns | 9 at 25 and 97bb, one lock form | same | 12, 50bb; small locks |
| marginal bunching, turns | 9 at all four stacks | same | flops, rivers |
| exact bunching, turns | 9 at 25bb | same | other stacks, flops, rivers |
| 3-way turns | 24: 12, 25, 50bb or deeper, small trees | same | larger trees |
| 3-way flops | 8: one stack each (12, 25 or 50bb), 250 iterations, small trees | none | larger trees, longer solves |
| GPU | none | none | everything here ran on the CPU |


## Definitions, fixed before the runs

- Trace: exploitability in % of the pot, on the strategy the mode returns, every 2 iterations (turns, rivers) or every 5
  (flops, 3-way), from iteration 20. 2-way: the mean of both players' best-response gains (what Theta reports). 3-way: the largest gain of a player.
  ICM: the same gain over the value of winning the pot instead of losing it (mean of both players).
- **Jump**: a check at least 1.25x the best check so far and at least 0.02 % of the pot above it. It lasts until a check is back
  within 1.05x of that best. **Large jump**: at least 2x and at least 0.05 % of the pot above it.
- Per solve: number of jumps, the largest (peak, factor, iteration), iterations inside jumps, and the share of all stopping points
  (iteration 20 to the end) that lie in a jump: how likely an iteration cap, a time limit or a cancel lands in one.
- Traces run to 600 iterations (turns, rivers) and 300 (flops, 3-way), or to 0.02 % of the pot.
- Cost of a jump to a solve with a target (0.5 / 0.3 / 0.1 %): iterations to the first check at the target.

## Spots, fixed before the runs

No ante: the pot is dead money. BB (OOP) against a BTN open, pot 5.5 bb, the same ranges at every depth (kept fixed on purpose, so
stack effects are not range effects). Bets 33 % on the flop, 33 and 75 % on a turn start, 75 % later, raises 60 %, all-in offered, cap 3 (flops: cap 2).
Behind: 12, 25, 50 and 97 bb.

| type | flop | turn | river |
|---|---|---|---|
| rainbow, high | Ks7h2d | Ks7d2c5h | Ks7d2c5hJc |
| two-tone, high | QsTs8h | QsTs8h3c | QsTs8h3c3d |
| monotone, high | As7s3s | As7s3s9d | As7s3s9dKs |
| paired, high | JsJh5d | JsJh5d8s | JsJh5d8s2c |
| rainbow, low | 6s5h4d | 6s5h4dKc | 6s5h4dKc6h |
| two-tone, middle | 9s6s5h | 9s6s5h9d | 9s6s5h9d2s |
| monotone, middle | Td8d4d | Td8d4d2c | Td8d4d2c7h |
| paired, low | 7s7h2s | 7s7h2s4s | 7s7h2s4sAd |

All 8 x 4 cells in turns and rivers; flops as many as time allows, listed with the results. Modes: average f32, average with t^4 weights, average 16-bit,
last iterate (`low_memory`), last iterate `compact`. Then, on the turns: cheap (marginal) bunching, exact bunching, a nodelock, ICM.
3-way: SB, BB and BTN, pot 6, one bet size a street, one bet per street, on the eight flops, stacks spread over them, and on turns.
Turn Kh9h5d2d is added for the known bunching case.

`patches/`: `theta-play-true-exploitability.patch`, the Play fix on main, and `...-on-train-6b9cdc1f.patch`, the same on the merge train's tip;
`option-and-tracers-N.patch`, in order: the off-by-default option, the tracers and the replay, on top of the second. They are commits on this branch
since the train landed on main and main was merged in; the files are kept as the record.

## New turns, fixed before they were run (07:55 UTC)

24 turns not used so far, three per type, at the same four stacks (96 spots), 1,200 iterations (the solver's cap on turns), four modes: t^2, t^4,
and each with the late discount off from iteration 100 (`+h100`, chosen on the first 32 turns). They serve two questions:
1. t^2 against t^4: spots with a late jump (from below 0.5 % of the pot), paired by spot, exact McNemar test on the spots where only one of them jumps; and
   where a real solve stops (the solver's own check schedule, `real_stops`) at 0.5, 0.3, 0.1 and 0.05 %.
2. The option, on spots it was not chosen on: late jumps, and iterations to 0.5 / 0.3 / 0.1 %.

Rainbow high Ah9d4c2s KdQh8c5s QcJh3d7s; two-tone high AdTd5c8h KsJs4d2c Qh6h2s9c; monotone high KhTh6h2c QdJd5d8s Jc8c3cAd; paired high AsAh7d4c
KcKd9s3h QhQs6cJs; rainbow low 8h6c3dQs 7d5s2c9h 8c7h5dAs; two-tone middle Th9h6c3d 9d7d3sKh Ts5s4cTd; monotone middle 9h7h3hAh Ts8s6sKd 9c6c2cJh;
paired low 8s8d3cKh 5c5h4dTs 6h6c2dQs.

# First report (08:55 UTC): what a user can get, and how often

Figures in this first report: 2-way postflop, chip EV, no bunching, CPU. Flops, ICM, nodelocks, 3-way, bunching and compact turns have their own sections below.

## 1. t^2 against t^4 on turns (128 spots, 32 boards x 4 stacks, to the solver's cap of 1,200 iterations)

As a real solve stops (the solver's own check timing): each cell is t^2 / t^4 unless it says otherwise.

| target | reached | median stop | t^4 iterations against t^2 (geometric mean) | t^4 sooner / same / later | t^4 over 10 % slower | stopped at the cap in a jump |
|---|---|---|---|---|---|---|
| 0.5 % | 128 / 128 | 150 / 150 | 0.90x | 66 / 61 / 1 | 1 | 0 / 0 |
| 0.3 % | 128 / 128 | 187 / 187 | 0.88x | 79 / 49 / 0 | 0 | 0 / 0 |
| 0.1 % | 128 / 128 | 333 / 333 | 0.93x | 61 / 65 / 2 | 1 | 0 / 0 |
| 0.05 % | 127 / 128 | 483 / 483 | 0.95x | 54 / 69 / 4 | 1 | 0 / 0 |

A solve with a target **that it reaches** loses time to a jump, never accuracy: it stops at a check at its target, and the number is that strategy's own. A solve that does not reach it
stops at the cap like one without a target (here one: KsJs4d2c 97bb with t^2, 0.058 % at 1,200 against 0.05 %, after its jump).

Without a target (a fixed iteration count, a run continued past its target), at the same iteration on the same spot (`node paired.mjs avg g4 raw/turns1200.jsonl raw/new.jsonl`; "clearly worse" =
at least 1.25x and 0.02 % of the pot above the other):

| iteration | spots still running | t^4 better / same / worse | t^4 / t^2: median, geometric mean | worst for t^4 | t^4 clearly worse | t^2 clearly worse |
|---|---|---|---|---|---|---|
| 100 | 128 | 128 / 0 / 0 | 0.83, 0.83 | 0.97 | 0 | 37 |
| 200 | 128 | 126 / 0 / 2 | 0.84, 0.83 | 1.13 | 0 | 39 |
| 300 | 127 | 122 / 0 / 5 | 0.87, 0.87 | 1.52 | 2 | 23 |
| 400 | 113 | 100 / 1 / 12 | 0.90, 0.90 | 1.51 | 2 | 18 |
| 600 | 86 | 75 / 3 / 8 | 0.92, 0.90 | 1.12 | 0 | 1 |
| 1000 | 41 | 28 / 1 / 12 | 0.95, 0.95 | 1.44 | 1 | 1 |

Over all 44,435 common checks from iteration 100 on, t^4 is lower at 88.8 %; clearly worse at 398 checks on 14 spots, t^2 at 5,736 checks on 96 spots. (A spot drops out once either trace is under 0.02 %.)
So **t^4 is usually the better answer at a fixed count too, with a rare bad tail**: KsJs4d2c 97bb at iteration 500 gives 0.958 % with t^4 and 0.625 % with t^2.

**Correction (10:30 UTC).** This section first said "without a target t^4 is the worse one". That does not follow from the jump counts below: a jump is measured against the solve's own best, not against
the other weight. The counts themselves stand (a second reader recomputed them, found the wrong conclusion and gave the paired figures above; `paired.mjs` gets the same ones).

t^4 does rise more often and higher. Late jumps, from below 0.5 % of the pot: the 96 new spots have 6 with t^2 and 13 with t^4 (all 6 among the 13; exact McNemar p = 0.016), the first 32 have 7 and 9, all 128 have 13 and 22.
Its jumps also go further: 0.110 to 0.625 % with t^2 is 0.100 to 0.961 % with t^4 (KsJs4d2c, 97bb). Of all stopping points from iteration 100 on, 2.5 % and 2.8 % lie in a
jump. The user is told the true number, not that the solve was better a moment before.
By board type and stack: `tables_t2_t4.md`. Late jumps come on every board type and every stack (monotone middle boards only with t^4); by stack, t^2 / t^4 of 32:
12bb 3 / 5, 25bb 6 / 7, 50bb 2 / 7, 97bb 2 / 3.

## 2. What a stop can return

| stop | average (f32, 16-bit) | last iterate (`low_memory`, compact) |
|---|---|---|
| target reached | at the target, true number | at the target, true number |
| iteration cap, time | true number; can lie in a jump; no flag (the guard is off for averages) | true number; the guard waits up to a quarter of the limit when the last check is a spike, and flags only if that did not help |
| cancel | true number; can lie in a jump; no flag | true number; can lie in a jump; no guard, no flag |

From the code: `postflop_solve` (CPU, GPU, both) and 3-way `run` measure the strategy they return. Play's three loops with a clock did not (fixed, `patches/`).

How often, for the last iterate: caps every 10 iterations from 60 to 480, "in a jump" = at least 1.25x and 0.02 % of the pot worse than the best check the solve had made.
`low_memory`: 32 rivers and 32 turns; compact: 32 rivers.

| mode | target | stop | stops in a jump | median, how far off | of these not flagged | not flagged and 2x or more |
|---|---|---|---|---|---|---|
| low_memory | 0.5 % | cap | 3.4 % | 1.56x | 90 of 94 | 13 |
| low_memory | 0.5 % | cancel | 4.2 % | 1.85x | all 115 | 49 |
| compact | 0.5 % | cap | 2.5 % | 1.61x | 31 of 34 | 5 |
| compact | 0.5 % | cancel | 3.9 % | 2.16x | all 53 | 32 |
| compact | 0.1 % | cap | 5.7 % | 1.66x | 71 of 79 | 11 |
| compact | 0.1 % | cancel | 7.6 % | 2.63x | all 105 | 63 |

The guard lets a jumped stop through unflagged when (a) the solve is cancelled; (b) the last check is under 2x the best (3x with fewer than four checks), which it does
not count as a spike; (c) it waited and came back to within 2x of the best. Worst unflagged at a cap: 2.13 to 10.13 % (Td8d4d2c7h 25bb, iteration 70).

## 3. How often in normal solves

| mode | rivers (32) | turns (32) |
|---|---|---|
| average t^2 | 0 late; 14 early, from above 0.5 % | 7 late |
| average t^4 | 2 late | 9 late |
| average, 16-bit | 1 late | 4 late |
| `low_memory` | 32 jump, 11 late | 32 jump, 26 late |
| compact (full tree) | 32 jump, 31 late | 32 jump, 32 late |

## 4. The cause, so far, and a fix candidate

A hand's step is about its instantaneous regret over the sum of its positive regrets. When that sum is too small, the alternating updates overshoot: each iteration
undoes the last and the swing grows. On As7s3s9d 25bb, which jumps at 300: every regret times 4 at iteration 200 (the strategies unchanged) and there is no jump up to 420; times 0.25
and it jumps at once (0.13 to 2.5 %). No late discount of the positive regrets: no jump. Weights moved in the last bit, or the f64 walk: the jump moves, it does not
go away. So precision decides when, step size decides whether. One spot so far; more to come.

(Its price at a fixed iteration count: "Flops, ICM and the fix, paired" below.)

**Candidate:** DCFR as it is, but positive regrets are not discounted from iteration 100 on (one number per iteration; an engine option, off). On the 96 new spots, none of
them used to choose it: late jumps 6 to 0 with t^2 (p = 0.031), 13 to 3 with t^4 (p = 0.002). Iterations against the same average without it, geometric mean at 0.5 / 0.3 / 0.1 / 0.05 %:
0.99x / 0.98x / 0.99x / 1.00x (t^2), 1.00x / 0.99x / 0.99x / 1.03x (t^4). Its cost shows at tight targets: over 10 % slower at 0.05 % on 9 (t^2) and 18 (t^4) of 96 spots, mostly one
step of the check grid later. It does not help the last iterate on rivers.

## Second round, fixed before it was run (08:55 UTC)

- **Flops** to their default target, 0.05 % of the pot, cap 2,000, checked every 5 iterations; a trace ends 60 iterations after it is under 0.045 %. 16 spots, every board type:
  all eight flops at 12bb; QsTs8h, JsJh5d, 6s5h4d at 25bb; Ks7h2d, 9s6s5h, Td8d4d at 50bb; As7s3s, 7s7h2s at 97bb. First t^2 and t^4, then the options below with t^2. In that order, as far as time goes.
- **ICM** turns: the 32 cells of the first table, t^2 and t^4, cap 1,200. Six left, the two players' stacks equal, the others 0.5x, 1x, 1.5x and 3x theirs, payouts 40 / 25 / 15 / 10 / 6 / 4.
- **The option's start**: `+h100` (as before), `+h200`, and `+p1`: from the first check at or below 1 % of the pot. That one follows the solve's own progress, so a large tree that
  needs more iterations keeps the discount longer (late jumps start below 0.5 %). On turns: the 96 new spots again, plus the flops above. Judged on late jumps and iterations to 0.5 / 0.3 / 0.1 (flops also 0.05) %.

## The message "was at X % at iteration N, ends at Y %": what it would cost (no code yet)

Small: one function, no extra measurement, no change to any solve.
- **Where:** `convergence.rs`, `Guard::finish`. Every loop records its checks there with the guard on or off (`Guard::record`) and ends with it: `run_solver_loop` (2-way: CPU, GPU, both;
  cap, time, cancel), `multiway/run.rs` and `gpu_multiway_plan.rs` (3-way), `Game::solve_guarded`. Today it warns only after an extension that did not recover. It would also
  compare the last check with the lowest one, by the rule used here (at least 1.25x and 0.02 % of the pot), as a second `kind` of `AccuracyWarning`.
- **What carries it already:** `accuracy_warning` in the answer (`spots.rs`, `multiway.rs`), the line in the text answer (`spike_guard.rs`, `run_text`: needs a second wording), the app's
  badge (`postflop.js`, `unstableBadge`).
- **Not covered by that one place:** a cancel or clock stop between two checks: `run_solver_loop` measures again after the loop (`stale`) without recording it; one `guard.record` more.
- **Limits:** it knows only the checks the solve made; the check timing skips some, so a dip between two checks stays unseen. Under ICM in 3-way the 0.02 % rule needs the pot's worth, as the guard's own.
- **Tests:** the warning's unit tests, one per stop path, and any golden that stops at a cap inside a jump.

## The cause on ten more turns (09:00 UTC)

The change is made once, 60 iterations before that spot's own jump begins; the strategies at that iteration are the same bits in every column.
`node cause.mjs raw/cause.jsonl`:

| spot | T | average at T | unchanged: peak | regrets x4 | regrets x0.25 | no discount from T | current strategy, peak: unchanged | x4 | x0.25 | no discount |
|---|---|---|---|---|---|---|---|---|---|---|
| 5c5h4dTs 25bb, paired low | 90 | 0.474 | 0.344 (1.7x) | no jump | 4.153 (8.8x) | no jump | 21.01 | 0.75 | 24.73 | 1.86 |
| Ks7d2c5h 25bb, rainbow high | 200 | 0.187 | 0.195 (1.6x) | no jump | 2.594 (13.9x) | 0.208 (1.9x) | 10.35 | 0.37 | 27.67 | 19.05 |
| 9d7d3sKh 12bb, two-tone middle | 220 | 0.047 | 0.277 (8.7x) | no jump | 1.229 (26.2x) | 0.139 (4.4x) | 17.30 | 0.07 | 19.41 | 13.99 |
| Jc8c3cAd 12bb, monotone high | 220 | 0.059 | 0.196 (4.7x) | no jump | 1.363 (23.1x) | 0.185 (4.4x) | 15.72 | 0.12 | 13.11 | 11.20 |
| JsJh5d8s 25bb, paired high | 260 | 0.113 | 0.163 (1.9x) | no jump | 1.803 (15.9x) | no jump | 13.65 | 0.19 | 28.04 | 5.46 |
| 7s7h2s4s 25bb, paired low | 270 | 0.089 | 0.172 (2.6x) | no jump | 2.051 (23.0x) | 0.263 (3.5x) | 17.93 | 0.12 | 28.57 | 19.18 |
| 9s6s5h9d 12bb, two-tone middle | 270 | 0.047 | 0.099 (2.8x) | no jump | 0.803 (16.9x) | 0.102 (3.4x) | 12.53 | 0.07 | 16.88 | 8.53 |
| 7s7h2s4s 50bb, paired low | 290 | 0.139 | 0.225 (2.0x) | no jump | 2.873 (20.7x) | 0.229 (2.1x) | 18.26 | 0.31 | 46.22 | 17.88 |
| KsJs4d2c 50bb, two-tone high | 310 | 0.101 | 0.255 (3.1x) | no jump | 2.240 (22.2x) | no jump | 13.85 | 0.20 | 37.48 | 0.33 |
| KsJs4d2c 97bb, two-tone high | 400 | 0.130 | 0.625 (5.6x) | no jump | 3.415 (26.2x) | 0.141 (1.9x) | 54.73 | 0.26 | 87.76 | 19.94 |
4: 0 of 10 jump; base: 10 of 10 jump; 0.25: 10 of 10 jump; nodisc: 7 of 10 jump

- **Step size decides whether a solve jumps**, on every one: regrets x4 (smaller steps) stop all ten; x0.25 (larger steps) make all ten jump, and harder. The current strategy runs away first
  (to 10-55 % of the pot), the average follows it.
- **Correction** to "No late discount ... no jump" in section 4: that was one spot. Dropping the discount only 60 iterations before the jump stops 3 of 10. From iteration 100 it stops nearly all (first
  report), because the regrets stay larger from then on. The discount is what lets them shrink towards the edge; it is not the only thing that decides when a solve crosses it.
- x4 is a test, not a fix: with it the average converges more slowly afterwards.

## Flops, ICM and the fix, paired (10:30 UTC)

**Flops** (16 spots, all eight board types, to their default target; `raw/flops.jsonl`), t^4 against t^2:

| target | reached: t^2 / t^4 | t^4 iterations (geometric mean) | sooner / same / later | over 10 % slower |
|---|---|---|---|---|
| 0.5 % | 16 / 16 | 0.90x | 8 / 8 / 0 | 0 |
| 0.3 % | 16 / 16 | 0.89x | 9 / 7 / 0 | 0 |
| 0.1 % | 16 / 16 | 0.90x | 10 / 6 / 0 | 0 |
| 0.05 % | 16 / 16 | 0.85x | 13 / 3 / 0 | 0 |

- Late jumps on the same 2 of 16 with either weight: 6s5h4d 25bb 0.113 to 0.244 % (t^2), 0.101 to 0.333 % (t^4); Ks7h2d 50bb 0.053 to 0.092 % (t^2), 0.040 to 0.112 % (t^4; that trace ends inside the jump).
- Same iteration: t^4 better on 16 of 16 at 100 and at 200, 7 of 8 at 300, 6 of 6 at 400 (median 0.78 to 0.84). All 1,082 common checks from 100 on: t^4 lower at 97.9 %, clearly worse at 8 checks on 1 spot,
  t^2 at 278 on 13 spots.
- **A jump also costs time through the check timing.** After a jump the solve looks slow, so the solver plans its next check far ahead. 6s5h4d 25bb is under 0.05 % at iteration 490 (t^4) and 555 (t^2) and stops at 683
  with both. In 3 of the 32 flop runs that planned check lies behind the end of the trace; the replay (`option-and-tracers-3.patch`) counts the stop there (no new jump assumed). Before, it dropped them, which would have hidden
  exactly the spots that jump. No turn, river or ICM figure is affected.
- Two spots a board type and two to eight a stack: too few to tell types or stacks apart. t^4 was later on none.

**ICM turns** (32 spots, cap 1,200; `raw/icm.jsonl`), t^4 against t^2: every target reached by both; iterations 0.90x / 0.90x / 0.94x / 0.96x at 0.5 / 0.3 / 0.1 / 0.05 %; over 10 % slower on 0 / 0 / 1 / 2.
Late jumps 7 (t^2), 8 (t^4). Same iteration: better on 32 of 32 at 100, 31 at 200, 29 at 300, 28 of 31 at 400, 23 of 25 at 600, 8 of 12 at 1,000 (median 0.82 to 0.95, worst 1.44). Of 11,959 common checks t^4 is lower at 88.1 %;
clearly worse at 109 on 6 spots, t^2 at 1,228 on 23.

ICM, last iterate (`low_memory`, nine turns at 25 and 97bb, 600 iterations; `raw/extras.jsonl`, added 16:45 UTC): all 18 jump, 17 late, 16 with a large jump; largest factor 327x (0.052 to 16.9 %, 7s7h2s4s 25bb).
The t^2 average of the same 18: 3 late, none large, at most 1.4x. As without ICM.

**The fix candidate, `+h100`** (96 new turns), against the same weight without it, same iteration:

| | iteration | better / worse | median, geometric mean | clearly worse with it | clearly worse without it |
|---|---|---|---|---|---|
| t^2 | 200 | 45 / 51 | 1.00, 0.98 | 0 | 3 |
| t^2 | 400 | 25 / 60 | 1.04, 0.97 | 0 | 4 |
| t^2 | 600 | 17 / 43 | 1.07, 0.99 | 0 | 3 |
| t^2 | 1000 | 5 / 23 | 1.09, 1.00 | 0 | 2 |
| t^4 | 200 | 35 / 61 | 1.02, 0.98 | 0 | 3 |
| t^4 | 400 | 17 / 67 | 1.07, 1.00 | 0 | 3 |
| t^4 | 600 | 6 / 54 | 1.10, 1.03 | 0 | 3 |
| t^4 | 1000 | 3 / 26 | 1.11, 1.05 | 1 | 2 |

All common checks from 100 on: with t^2 the option is clearly worse at none, its absence at 1,142 on 13 spots; with t^4 at 75 on 2 spots against 1,084 on 16. So the jump counts alone flattered it: it is **an insurance with a price**.
It removes nearly the whole bad tail, and the typical turn is a few per cent worse for it, up to 7-11 % late in a long run. On average the two about cancel (t^2) or cost a little (t^4, from 600 on).

## The cause on flops (12:10 UTC)

Same experiment on five flops (`cause_flop_jobs.txt`, `node cause.mjs raw/cause_flops.jsonl`): the two of the 16 that jump, changed about 60 iterations before their jump, and a two-tone, a monotone and a
paired flop that do not jump by themselves, changed at iteration 200. No two-tone, monotone or paired flop jumped by itself, so there the only question is whether larger steps alone make it.

| spot | T | average at T | unchanged: peak | regrets x4 | regrets x0.25 | no discount from T | current strategy, peak: unchanged | x4 | x0.25 | no discount |
|---|---|---|---|---|---|---|---|---|---|---|
| 6s5h4d 25bb, rainbow low | 195 | 0.173 | 0.243 (2.2x) | no jump | 2.376 (13.7x) | 0.196 (2.0x) | 13.39 | 0.42 | 68.70 | 9.83 |
| Ks7h2d 50bb, rainbow high | 350 | 0.068 | 0.092 (1.7x) | no jump | 2.545 (37.6x) | 0.094 (1.8x) | 3.02 | 0.08 | 71.10 | 3.74 |
| QsTs8h 25bb, two-tone high | 200 | 0.163 | no jump | no jump | 1.805 (11.1x) | - | 0.21 | 0.17 | 21.65 | - |
| As7s3s 12bb, monotone high | 200 | 0.059 | no jump | no jump | 1.498 (25.5x) | - | 0.18 | 0.10 | 19.16 | - |
| JsJh5d 25bb, paired high | 200 | 0.073 | no jump | no jump | 1.826 (24.8x) | - | 0.06 | 0.06 | 28.41 | - |

- **Step size again decides**: larger steps (regrets x0.25) make all five jump at once, 11-38x, the three quiet ones too; smaller steps (x4) stop both jumps.
- Dropping the discount shortly before the jump does not stop it (0 of 2; turns 3 of 10). From iteration 100 on it does: the option `+h100` with t^2 on the 16 flops has no late jump (without it 2).
- So the cause is the same on turns and flops, on every board type tried. Tested by hand on 11 turns and 5 flops, 2-way, chip EV.
- `+h100` with t^2 on the flops costs nothing at the targets: iterations 0.99x / 1.00x / 0.96x / 0.92x at 0.5 / 0.3 / 0.1 / 0.05 %, over 10 % slower on none; at the same iteration never clearly worse, clearly better at 60 checks on the
  two spots that jump, 2-8 % worse late (600 and 800 iterations, 4 and 2 spots left). The other starts and t^4: next section.

## Where the fix starts, on flops (14:00 UTC)

The same 16 flops to 0.05 %, three start rules with t^2 and `+h100` with t^4, each against the same weight without the
option. "Iterations" is the geometric mean at 0.5 / 0.3 / 0.1 / 0.05 %. "Clearly worse" is paired: same spot, same
iteration, from iteration 100 on.

| option | late jumps, without / with | iterations with it | over 10 % slower, spots per target | checks clearly worse with it | without it |
|---|---|---|---|---|---|
| t^2 `+h100` | 2 / 0 | 0.99 / 1.00 / 0.96 / 0.92x | 0 / 0 / 0 / 0 | 0 | 60 on 2 spots |
| t^2 `+h200` | 2 / 0 | 1.00 / 1.00 / 0.96 / 0.93x | 0 / 0 / 0 / 0 | 0 | 63 on 2 spots |
| t^2 `+p1` | 2 / 0 | 1.00 / 1.00 / 0.97 / 0.92x | 0 / 1 / 1 / 0 | 0 | 62 on 2 spots |
| t^4 `+h100` | 2 / 0 | 1.00 / 1.00 / 0.96 / 0.97x | 0 / 0 / 1 / 1 | 0 | 42 on 2 spots |

- All four remove both late jumps, and these flops do not tell the start rules apart. Two jumps are too few to show an
  effect by themselves (p = 0.5); the turns carry that evidence.
- The mean gain at 0.1 and 0.05 % comes from very few spots: 12 to 15 of the 16 stop at the same check at each of these
  targets, so the median is 1.00x everywhere.
- Outside the jumps the option is about even or slightly worse: with it the figure is lower at 53.6 % (`+h100`), 36.8 % (`+h200`), 43.6 % (`+p1`)
  and 38.1 % (t^4 `+h100`) of the common checks (`+h200` is identical up to iteration 200, and ties count as not lower). For t^4 the four spots still running at 600 iterations are all worse with
  it (median 1.06x), the two at 800 as well (1.12x). The same price as on turns.

## Where the fix starts, on the 96 turns (14:25 UTC)

The 96 turns of the second round, t^2, to 1,200 iterations: the two other start rules (`raw/options.jsonl`) beside `+h100` (`raw/new.jsonl`), each
against plain t^2. "Iterations" is the geometric mean at 0.5 / 0.3 / 0.1 / 0.05 %; the last two columns are paired (same spot, same iteration, from 100 on).

| option | late jumps, without / with (p) | iterations with it | over 10 % slower, spots per target | at 400 / 600 / 1000 iterations: median ratio | clearly worse with it | clearly worse without it |
|---|---|---|---|---|---|---|
| `+h100` | 6 / 0 (0.031) | 0.99 / 0.98 / 0.99 / 1.00x | 0 / 1 / 10 / 9 | 1.04 / 1.07 / 1.09 | 0 | 1,142 checks, 13 spots |
| `+h200` | 6 / 2 (0.125) | 1.00 / 0.99 / 0.99 / 0.99x | 0 / 0 / 2 / 2 | 1.01 / 1.03 / 1.05 | 221 checks, 1 spot | 894 checks, 8 spots |
| `+p1` | 6 / 1 (0.063) | 1.00 / 0.99 / 1.00 / 1.00x | 0 / 1 / 13 / 10 | 1.03 / 1.04 / 1.05 | 57 checks, 1 spot | 1,234 checks, 12 spots |

What the later starts leave:
- 5c5h4dTs 25bb with `+h200`: the jump comes at iteration 140-160, before the option starts. A fixed late start cannot help there.
- Jc8c3cAd 12bb with `+h200`: the jump comes later than without the option (after 300 instead of after 260) and is larger: 0.035 to 0.325 % against 0.041 to 0.196 %.
- KsJs4d2c 50bb with `+p1`: a small jump (0.155 to 0.205 %) at about 250 to 280, long after the option had started, where plain t^2 has none yet (its own, larger one
  comes later: 0.080 to 0.256 %). At 0.1 % this solve stops at 533 instead of 333. **So no start rule here is a guarantee**; `+h100` having none on 96 turns and 16 flops is a
  count, not a proof, and with t^4 it leaves 3 on the turns.

Reading: an earlier start buys more protection and costs more. `+h200` is the cheapest and leaves the most; `+p1` is no better than `+h100` on either side. The rules are not
separated from each other statistically (0, 1 and 2 jumps left). If the option is kept, `+h100` is the start these data favour. It was also the first candidate, chosen on the first
32 turns, so these 96 turns are a test of it and not a pick of the best of three.

`+h100` by board type (12 spots each) and stack (24 each), iterations at 0.1 and 0.05 %:

| cell | late jumps without / with | 0.1 % | 0.05 % |
|---|---|---|---|
| rainbow high | 1 / 0 | 1.01x | 1.01x |
| two-tone high | 2 / 0 | 0.94x | 0.97x |
| monotone high | 1 / 0 | 0.98x | 0.96x |
| paired high | 0 / 0 | 1.02x | 1.02x |
| rainbow low | 0 / 0 | 1.05x | 1.03x |
| two-tone middle | 1 / 0 | 0.99x | 1.02x |
| monotone middle | 0 / 0 | 1.00x | 0.99x |
| paired low | 1 / 0 | 0.97x | 1.00x |
| 12bb | 2 / 0 | 1.01x | 0.97x |
| 25bb | 1 / 0 | 0.99x | 0.99x |
| 50bb | 1 / 0 | 1.01x | 1.03x |
| 97bb | 2 / 0 | 0.96x | 1.02x |

The gain sits where solves jump; the board types without a jump pay up to 5 %.

## Nodelocks (14:25 UTC)

One lock form: the player in position, after a check, checks back half of every hand and splits the rest evenly over its bets. Nine turns (the first eight, one per board type of this study,
and Kh9h5d2d), 25 and 97bb, 600 iterations, t^2 average and the DCFR+ last iterate. Beside them the same eight turns without a lock.
Averages and last iterates are separate rows on purpose. `node analyze.mjs --by mode,stack --list 20 raw/extras.jsonl` (rows with extra "lock").

| solve | stack | with a late jump | checks inside a jump | largest factor of any jump |
|---|---|---|---|---|
| average, no lock | 25bb | 5 of 8 | 17.1 % | 0.064 to 0.317 % (As7s3s9d) |
| average, nodelock | 25bb | **0 of 9** | 0 % | - |
| average, no lock | 97bb | 0 of 8 | 0 % | - |
| average, nodelock | 97bb | **0 of 9** | 0 % | - |
| last iterate, no lock | 25bb | 6 of 8 | 13.7 % | 0.042 to 43.6 % (As7s3s9d) |
| last iterate, nodelock | 25bb | 6 of 9 | 8.1 % | 0.025 to 0.277 % (11x, As7s3s9d) |
| last iterate, no lock | 97bb | 8 of 8 | 40.8 % | 0.501 to 7.946 % (Ks7d2c5h) |
| last iterate, nodelock | 97bb | 9 of 9 | 25.3 % | 0.125 to 4.345 % (Ks7d2c5h) |

- With this lock the average did not jump. On the eight shared turns at 25bb: 5 without, 0 with (exact McNemar p = 0.063, 8 spots).
- The last iterate jumps almost as often as without a lock, less far in the worst cases.
- A lock makes another game, so this is no comparison of quality, only of whether jumps occur. Why the average is quiet here was not tested. A lock on a small, rarely
  reached decision leaves nearly the whole game unlocked and should be expected to behave like the unlocked solve; that was not run.

## 3-way turns (14:35 UTC)

SB, BB and BTN, pot 6, one bet size and one bet per street, so small trees. Eight turns, each to 0.02 % of the pot or 600 iterations. The figure is the largest gain
of a player. `node analyze.mjs --by mode --list 100 raw/three.jsonl`.

**Correction to the plan: 24 spots, not 32.** With one bet per street nobody can put in 50bb, so the 97bb runs are the 50bb runs again (all 24 traces identical, bit for bit
in the printed figures). They are left out below; for 3-way the cells are 12, 25 and 50bb-or-deeper.

| mode | spots | with a jump | late (from below 0.5 %) | checks inside a jump | largest factor |
|---|---|---|---|---|---|
| average t^2, f32 | 24 | 1 (early: from 2.1 to 2.9 %) | **0** | 0.1 % | 1.4x |
| average t^2, 16-bit | 24 | 2 | 2 (both 9s6s5h9d) | 1.4 % | 2.2x (0.071 to 0.153 %, 25bb) |
| last iterate (`low_memory`) | 24 | 20 | 18 | 14.0 % | 20.7x (0.193 to 3.992 %, 9s6s5h9d 12bb) |

- **The f32 average is quiet here**, but these solves are done after 180 to 290 iterations; the 2-way ones that jump late mostly run longer. It does not show that larger 3-way trees are quiet.
- **16-bit storage has two late jumps the f32 average has not**, on one turn. Paired from iteration 100 on it is clearly worse at 94 of 1,451 checks on 3 spots, never clearly better.
  On the 64 2-way turns and rivers there is no such lean: clearly worse at 898 checks on 10 spots, clearly better at 1,056 on 10. So storage moves a jump, as the other
  small changes of precision did, rather than causing it; two spots of one board do not show more.
- **The last iterate jumps on nearly every turn**, on all eight board types, as in 2-way.

## Compact storage on turns, and what its stops return (14:45 UTC)

Matters most, because `storage: auto` picks compact when a tree is too big for the others. DCFR+ last iterate, full tree (isomorphism off, so compact's separate suit bug
plays no part), the first 32 turns, 600 iterations. **All 32 have a late jump, 31 a large one; 31.1 % of all checks lie inside a jump.** Largest: Td8d4d2c 25bb, 0.062 to 45.1 %
of the pot. By stack, checks inside a jump: 19.3 % (12bb), 35.1 % (25bb), 27.8 % (50bb), 42.2 % (97bb); by board type 18.6 % (two-tone high) to 39.9 % (paired low).

What a stop returns, replayed as in section 2 (caps every 10 iterations from 60 to 480, 1,376 stops a row; `guard_replay FILE TARGET | node stop_table.mjs NAME`).
"In a jump" is again the share of all stops, those at the target included.

| mode, turns | target | stop | stops in a jump | median, how far off | not flagged | not flagged and 2x or more | worst not flagged |
|---|---|---|---|---|---|---|---|
| compact | 0.5 % | cap | 4.0 % | 1.53x | all 55 | 11 | 1.873 to 5.602 % |
| compact | 0.5 % | cancel | 4.4 % | 1.84x | all 61 | 27 | 0.642 to 27.350 % |
| compact | 0.1 % | cap | **12.2 %** | 1.58x | 164 of 168 | 19 | 0.217 to 0.844 % |
| compact | 0.1 % | cancel | **13.4 %** | 2.01x | all 184 | 92 | 0.233 to 45.620 % |
| low_memory | 0.5 % | cap | 3.7 % | 1.48x | all 51 | 3 | 2.611 to 6.582 % |
| low_memory | 0.5 % | cancel | 4.5 % | 1.61x | all 62 | 25 | 1.019 to 7.095 % |
| low_memory | 0.1 % | cap | 7.0 % | 1.53x | 93 of 97 | 6 | 2.611 to 6.582 % |
| low_memory | 0.1 % | cancel | 8.1 % | 1.91x | all 112 | 53 | 0.144 to 11.466 % |
| average t^2 | 0.5 % | cap, cancel | 0 | - | - | - | - |
| average t^2 | 0.1 % | cap, cancel | 1.1 % | 1.65x | all 15 | 2 | 0.109 to 0.225 % |

- The number shown is the true one in every case. What is missing is the message that the solve had been better.
- On turns compact is about as exposed as `low_memory` at 0.5 % and nearly twice as much at 0.1 %, and more than on rivers (2.5 and 5.7 % at a cap). A tight target means
  more iterations, so more chances to be stopped inside a jump.
- The guard limits how far off a capped solve is. It does nothing for a cancel, which can return 45 % of the pot where 0.23 % had been reached.

## Cheap (marginal) bunching (14:45 UTC)

Six folded players' ranges, marginal method, nine turns (the first eight and Kh9h5d2d) at four stacks, 600 iterations.

| mode | with a late jump, marginal | the same without bunching (eight turns) | checks inside a jump | largest factor, marginal |
|---|---|---|---|---|
| average t^2 | 3 of 36 (25bb twice, 50bb once) | 7 of 32 | 1.6 / 6.8 % | 3.1x (0.088 to 0.269 %, As7s3s9d 25bb) |
| last iterate (`low_memory`) | 31 of 36 (all 36 jump) | 26 of 32 (all 32 jump) | 25.7 / 21.3 % | 483x (0.069 to 33.3 %, Ks7d2c5h 25bb) |

- Bunching neither causes nor removes the jumps. Which spot jumps changes with it (9s6s5h9d 50bb jumps only with it, five others only without), as with any small change of the game.
- The known case Kh9h5d2d does not jump in the average at any of the four stacks; its last iterate does.
- Stops of the last iterate in a jump at 0.1 %: 9.9 % (cap) and 10.7 % (cancel). Of the average: 0.2 %.

## Exact bunching (16:45 UTC)

The same nine turns with the same folded ranges, exact method, 25bb only: a solve takes 5 to 9 minutes on two threads here (without bunching: 8 to 22 seconds, on another number of threads, so no exact ratio).
600 iterations. The eight turns that all three have, side by side, late jumps only (from below 0.5 %):

| turn, 25bb, average t^2 | no bunching | marginal | exact |
|---|---|---|---|
| QsTs8h3c | - | - | - |
| Ks7d2c5h | 0.119 to 0.195 % | 0.229 to 0.371 % | - |
| As7s3s9d | 0.064 to 0.317 % | 0.088 to 0.269 % | 0.049 to 0.362 % |
| JsJh5d8s | 0.082 to 0.165 % | - | - |
| 6s5h4dKc | 0.035 to 0.097 % | - | 0.029 to 0.061 % |
| 9s6s5h9d | - | - | 0.189 to 0.318 % |
| Td8d4d2c | - | - | - |
| 7s7h2s4s | 0.066 to 0.180 % | - | 0.082 to 0.251 % |
| **late, of 8** | **5** | **2** | **4** |
| checks inside a jump | 17.1 % | 5.2 % | 11.8 % |

- The known case Kh9h5d2d does not jump in the average with exact bunching either.
- Last iterate (`low_memory`): all nine jump with exact bunching, 7 of 9 late (no bunching 6 of 8, marginal 7 of 9); largest 0.049 to 31.6 % (As7s3s9d), 0.084 to 44.4 % (6s5h4dKc).
- Stops in a jump at a 0.1 % target: average 3.9 % (cap and cancel, 15 of 387, none flagged, worst 0.108 to 0.251 %); last iterate 4.4 % (cap), 4.9 % (cancel, worst 0.570 to 17.2 %).
  At 0.5 %: average 0, last iterate 3.1 and 3.9 %.
- Same reading as for marginal bunching: it neither causes nor removes jumps, it changes which spots have one. Eight spots of one stack do not rank the three.
  Other stacks with exact bunching: not run.

## 3-way flops (16:50 UTC)

Average t^2 only, eight flops, one stack each, the same small trees as the 3-way turns (one bet size, one bet per street), 250 iterations, a check every 5.
The last iterate was not run (2 to 17 minutes a solve here). `node analyze.mjs --by mode --list 20 raw/three_flops.jsonl`; the figure is the largest gain of a player.

| flop | stack | first check at 0.5 / 0.3 / 0.1 / 0.05 % | at 250 iterations (or the end) | late jump |
|---|---|---|---|---|
| Td8d4d | 12bb | 50 / 65 / 110 / 150 | 0.020 % (240) | - |
| Ks7h2d | 12bb | 65 / 85 / 150 / 210 | 0.035 % | - |
| 9s6s5h | 12bb | 50 / 65 / 105 / 150 | 0.020 % | - |
| QsTs8h | 25bb | 95 / 130 / 250 / - | 0.097 % | - |
| 7s7h2s | 25bb | 120 / 150 / - / - | 0.108 % | - |
| 6s5h4d | 25bb | 95 / 120 / - / - | 0.149 % | **0.116 to 0.185 % (1.6x), from 205, not back at 250** |
| As7s3s | 50bb | 80 / 100 / 155 / 215 | 0.035 % | - |
| JsJh5d | 50bb | 125 / 150 / 235 / - | 0.084 % | - |

- One late jump in eight, small, on the board and stack that also jumps 2-way (6s5h4d 25bb). 3-way averages are therefore not free of them, though the 24 3-way turns had none.
- **These traces are short.** Four of the eight had not reached 0.05 % at 250 iterations and most 2-way late jumps start after that, so one in eight is a lower bound.
