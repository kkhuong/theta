# theta's leaf net: learned flop values for preflop solving (2026-12-14 night, stream W23)

Opt-in `nash` postflop model `{"type": "leafnet"}`: every heads-up pot that sees a flop with chips behind is valued by
a small neural net instead of exact flop solves (`realization`) or the bucket model (`basic`, the default). Design and
use: docs/reference/leafnet.md; design note: docs/NIGHT_PLAN.md (end).

## Data (`data.jsonl`, `datagen.log`)

`crates/theta-realize/examples/leafnet_data.rs`: random heads-up spots (both ranges the top 6-65 % by all-in equity,
sometimes capped, noisy weights, mixed edge; SPR 0.6-15 log-uniform), each solved exactly on ONE flop drawn by weight
from the 44 flop classes with theta-realize's default tree (flop 33 %, turn 75 %, river check / all-in, all-in the only
raise, cap 2, 2 % of the pot or 60 iterations, 16-bit, floor 0.002), 4 threads, on a machine shared with two other
agents (5-50 s a spot). Resumable; it keeps running after this report (see "State").

## Cost per example (examples per minute; machine shared, load average 17-29)

Measured on 8 spots each (`lnbench`, offset 500000; files kept in `data_bench.jsonl`):

| setting | threads | time for 8 | per minute |
|---|---|---|---|
| A: 2 % pot / 60 iterations, SPR up to 15 (the first run) | 4 | 148 s | 3.2 |
| B: 3 % / 40, SPR up to 8 | 4 | 121 s | 4.0 |
| C: as B, two processes x 2 threads | 2 x 2 | 173 s | 2.8 |
| D: as B | 6 | 92 s | **5.2** |
| E: 4 % / 30, SPR up to 8 | 4 | 255 s | 1.9 (load spike: noise) |

The first run (A, 22:48-23:55) made 164 spots, about 2.3 a minute with builds and tests running beside it. Independent
processes with fewer threads were slower in total (C). From 00:05 the generator runs setting D (`data_v2.jsonl`,
`LEAFNET_TARGET=3 LEAFNET_MAXIT=40 LEAFNET_SPR_MAX=8 THETA_THREADS=6`, spot numbers from 1,000,000, stops at 08:00):
at 3-5 a minute that is about 1,400-2,400 more spots by 8am, not 20,000. SPR is capped at 8 (20bb 8-max ends are
SPR 1-7; deep cash spots are then outside the data). A single flop's value of a class varies by ~0.3 pot from flop to
flop, far more than the 3 % solve error, so the cheaper solves cost little accuracy.

Pausable: while `results/leafnet_2026-12-14/PAUSE` exists it finishes the current spot and sleeps (checks every
10 s); it also waits while `theta tune` runs or swap grows 256 MB in a minute.

## Learning curve (referee spot truth: 44-flop exact solves at Octopi's CO-open / BB-call ranges)

Ensembles of 3 nets (48 hidden, 30 epochs) on a share of the 204 spots (the same held-out tenth each time):

| spots | held-out single-flop RMS | CO rms vs truth | BB rms vs truth |
|---|---|---|---|
| 64 | 0.322 | 0.106 | 0.083 |
| 110 | 0.317 | 0.087 | 0.063 |
| 204 | 0.315 | 0.050 | 0.080 |

Check-down (a table of zeros): CO 0.146, BB 0.124; 8-flop exact realization noise on this spot (realize2): CO 0.069,
BB 0.086 (smoothed 0.052 / 0.066). The held-out single-flop error is mostly flop noise (floor about 0.30); the error
against the 44-flop truth falls with data but is noisy from one training to the next (BB 0.055-0.097 across runs at
110-204 spots). More data should help; a few hundred more spots will not settle it, a few thousand may.

## Shipped file (`crates/theta-realize/data/leafnet.tdat`, 00:16)

5 nets x 48 hidden, 40 epochs, 204 spots (`data.jsonl` + `data_bench.jsonl`): held-out 0.315 (check-down 0.341,
linear fit 0.313). Against the referee truth (`referee_eval.txt`): CO rms 0.048 (bias +0.005), BB rms 0.097 (bias
**+0.054**: the net values the BB's flop about 5 % of the pot higher than the exact solves over its calling range, so
a preflop solve would make the BB call MORE, the opposite of GTOpen's documented risk of flats too tight; the worst
classes are BB's weak offsuit kings and small pairs, valued 0.2-0.25 pot too high).

## Octopi 20bb 8-max (`octopi20.args.json`, `octopi20.log`, `compare_octopi20.txt`)

Same hand and method as results/realize2_2026-12-14 (Octopi's tree script, 8 x 20bb, SB 0.5 / BB 1, **ante 0.125bb
from every player, on top of the stack**, ChipEV, Monte Carlo 100M final deals, compared with
poker-coach/tools/experiments/octopi_match/compare.js), `postflop: {"type": "leafnet", "rounds": 6, "average": true,
"round_iterations": 30000000}`, the shipped net (204 spots), 4 threads on a loaded machine: 1,098 s, 282 MB peak.
381 heads-up ends valued per round (realization solves 8), the rounds converging (flop-end frequencies moved 4.5 % of
deals in the last round).

| Spot | basic (buckets) | realization runB | **leafnet** | Octopi |
|---|---|---|---|---|
| UTG / UTG+1 / LJ / HJ / CO open | 16.4 / 18.6 / 21.3 / 25.3 / 30.7 | 16.1 / 17.5 / 20.0 / 24.7 / 31.0 | 15.9 / 17.0 / 20.3 / 25.0 / 30.3 | 17.3 / 19.5 / 22.3 / 25.9 / 31.9 |
| BTN jam / raise | 5.6 / 34.6 | 5.5 / 37.9 | 8.2 / 34.7 | 4.7 / 36.9 |
| SB jam / raise / limp / fold | 12.7 / 19.2 / 52.8 / 15.3 | 21.3 / 0.7 / 57.4 / 20.6 | 19.4 / 19.2 / 43.3 / 18.1 | 11.0 / 20.3 / 53.0 / 15.7 |
| BB vs UTG / UTG+1 / LJ open: call | 60.7 / 64.3 / 64.5 | 52.7 / 53.5 / 57.0 | **66.3 / 65.2 / 65.9** | 65.7 / 66.1 / 67.5 |
| BB vs HJ / CO open: call | 66.6 / 66.4 | 59.5 / 58.3 | 61.1 / 57.5 | 68.6 / 68.6 |
| BB vs BTN open: call | 64.3 | 54.4 | **29.7** | 66.5 |
| SB vs UTG / CO / BTN open: call | 13.6 / 11.2 / 8.3 | 7.8 / 3.1 / 2.0 | 14.6 / 10.6 / 7.9 | 12.0 / 6.2 / 3.9 |
| BB vs SB limp: raise / jam | 30.8 / 11.7 | 29.2 / 10.3 | 27.6 / 21.2 | 33.8 / 9.6 |
| **Weighted mean gap (points per action)** | **1.43** | 2.72 (2.66 runC) | **2.33** | |

Verdict: closer to Octopi than exact realization (2.33 vs 2.66-2.72) and the BB's defence against early opens is now
right (66 % vs Octopi's 66-68 %, realization 53-57 %), and the SB raises again (19 % vs Octopi's 20 %; realization
1 %); but it is still further from Octopi than the bucket model (1.43), with one large miss: the BB defends only 30 %
against a BTN open (Octopi 66 %). So the leaf net **stays opt-in** (the bucket model stays the default). GTOpen's
documented bias (flats too tight) is not what theta's net shows on the referee spot (it values the BB's flop 5 % of
the pot too HIGH there), but the BTN-open line shows a much worse error of the other kind on wider ranges: a likely
cause is the training data (204 spots, BTN-like 35-45 % opens against wide defends sit at the edge), to be checked
with the data generated overnight.

## State (00:40)

- `data_v2.jsonl` is still growing (setting D, stops at 08:00, pausable with `PAUSE`). To retrain and re-check:

      ~/.cache/theta-leafnet/leafnet_train2 results/leafnet_2026-12-14/data.jsonl,results/leafnet_2026-12-14/data_bench.jsonl,results/leafnet_2026-12-14/data_v2.jsonl crates/theta-realize/data/leafnet.tdat 40 5 48
      ~/.cache/theta-leafnet/leafnet_eval results/referee_bb_vs_co_20bb/ranges.json octopi results/realize2_2026-12-14/perflop_octopi_default.json crates/theta-realize/data/leafnet.tdat
      cd results/leafnet_2026-12-14 && THETA_LEAFNET=$PWD/../../crates/theta-realize/data/leafnet.tdat theta --json call nash @octopi20.args.json > octopi20.json 2> octopi20.log && bash post.sh octopi20

  (or `cargo run --release -p theta-realize --example leafnet_train -- ...`; the binaries in ~/.cache/theta-leafnet are
  copies of this night's builds).


