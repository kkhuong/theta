# Late jumps: why a solve can suddenly get worse late on (2026-12-24)

Branch `theta-late-jumps`. CPU only, on a shared 4-core x86 container: iterations are the measure, seconds only a hint.
No default changes. **In progress.** This section was written and committed before any measurement.

Two different answers, never mixed below:
- **average**: the strategy averaged over the solve (f32 and 16-bit storage; DCFR). What a normal solve returns.
- **last iterate**: the strategy of the last iteration (`low_memory` and `compact`; DCFR+). What those two return.
- (diagnostic only) **current strategy** of a normal solve: never returned to anyone.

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
`option-and-tracers-N.patch`, in order: the off-by-default option, the tracers and the replay, on top of the second. They become commits on this branch
once the train has landed on main and main is merged in.

## New turns, fixed before they were run (07:55 UTC)

24 turns not used so far, three per type, at the same four stacks (96 spots), 1,200 iterations (the solver's cap on turns), four modes: t^2, t^4,
and each with the late discount off from iteration 100 (`+h100`, chosen on the first 32 turns). They serve two questions:
1. t^2 against t^4: spots with a late jump (from below 0.5 % of the pot), paired by spot, exact McNemar test on the spots where only one of them jumps; and
   where a real solve stops (the solver's own check schedule, `real_stops`) at 0.5, 0.3, 0.1 and 0.05 %.
2. The option, on spots it was not chosen on: late jumps, and iterations to 0.5 / 0.3 / 0.1 %.

Rainbow high Ah9d4c2s KdQh8c5s QcJh3d7s; two-tone high AdTd5c8h KsJs4d2c Qh6h2s9c; monotone high KhTh6h2c QdJd5d8s Jc8c3cAd; paired high AsAh7d4c
KcKd9s3h QhQs6cJs; rainbow low 8h6c3dQs 7d5s2c9h 8c7h5dAs; two-tone middle Th9h6c3d 9d7d3sKh Ts5s4cTd; monotone middle 9h7h3hAh Ts8s6sKd 9c6c2cJh;
paired low 8s8d3cKh 5c5h4dTs 6h6c2dQs.
