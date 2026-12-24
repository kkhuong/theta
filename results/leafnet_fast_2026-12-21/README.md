# Cheaper leaf-net data: warm starts and turn subgames (2026-12-21)

Two ways to get more heads-up leaf-net training data per CPU-hour, without a looser stop rule (2 % of the pot or 60
iterations). **Both are negative results.** The code stays opt-in and off.

| idea | result |
|---|---|
| start each solve from a similar spot on the same flop | no iterations saved: 0.9 to 14.3 more per spot on average at the same check cadence, 12 to 58 % more CPU than today's solve |
| read turn subgames out of each solve as extra samples | 5.6 samples per solve for no measurable CPU, but the net gets no better: held-out error 0.2701 with them, 0.2688 without |
| check the stop rule every 2 iterations instead of 20 | 7 fewer iterations per spot, 3 % more CPU, labels further from the truth: stays at 20 |

## Setup

- Spots: `leafnet_spots` chip spots: heads-up, one flop each, a 10bb pot, no ante, stacks behind = SPR x pot, the
  generator's random ranges and default tree.
- Pod leaffast-2: Runpod cpu3c-32 (32 threads of an EPYC 7702P), commit 8c907b2 plus the branch's patch
  (`leaffast-2/machine.txt`). The bench and the generator ran side by side, 16 threads each.
- Rounding: every solve here, on the pod and on the Mac, cold ones included, used stochastic rounding of the strategy
  sums (the default since 9611a39). These lines were written before the `label_version` field existed, so they do not
  carry it. The evaluation set, `results/leafnet_2026-12-14/data_v2.jsonl`, was solved with nearest rounding; it is
  the same for every net compared.
- Truth: the same spot solved cold to 0.3 % of the pot or 300 iterations (reached 0.22 % on average, 96 iterations).

## Warm starts

`leaffast-2/bench.jsonl`: 38 spots on the most frequent flops, 35 of them with a seed (the first spot of a flop has
none). The goal was 50 spots; the pod was stopped early because the answer was clear. `cold20` is today's solve; the
others check every 2 iterations. Class error: mean absolute difference per hand
class, weighted by the class's weight in the range, % of the pot.

| variant | iterations | CPU vs today | stopped over 2 % | class error vs truth | iterations saved vs cold2, per seeded spot | faster / equal / slower |
|---|---|---|---|---|---|---|
| cold20 (today) | 38.4 | 1.000 | 4 | 1.17 | | |
| cold2 | 31.4 | 1.032 | 3 | 1.64 | | |
| ws2: strategy, counts as 2 iterations | 32.3 | 1.144 | 6 | 1.92 | -2.0 | 10 / 0 / 25 |
| ws5: strategy, 5 iterations | 36.6 | 1.286 | 6 | 2.15 | -6.7 | 1 / 0 / 34 |
| ws10: strategy, 10 iterations | 45.7 | 1.584 | 19 | 2.75 | -16.6 | 0 / 0 / 35 |
| wr3: regrets at weight 0.3 | 33.2 | 1.124 | 6 | 1.97 | -1.9 | 10 / 7 / 18 |

The paired column counts the iteration that maps the seed. Heavier seeds do worse.

A third method, the seed's strategy written as regrets of a cold solve's size, ran on the Mac only
(`mac/bench_sar.jsonl`, 15 spots, 14 seeded): 28.0 iterations cold, 29.2 for ws2, 31.1 at weight 0.3, 34.0 at weight
1.0. Also slower.

**Why, as far as measured.** Neighbouring spots on a flop are not close: their tight labels differ by 11.7 % of the pot
per class. The exploitability curve was not compared between warm and cold solves, nor the size of the regrets, so the
cause is not proven.

**Limit: label bias is not settled.** Warm labels are further from the truth, but the truth is itself a cold solve that
continues the cold solve's path, which favours cold labels. A tight truth started warm would separate the two
(`LEAFNET_TRUTH_WARM` in the bench); it was not run, because there is no speed gain to pay for it. The errors show no
pull towards the seed's labels (correlations -0.04 to -0.19 warm, -0.16 to -0.19 cold), with the same confounded truth.

**How a seed enters.**
- DCFR's discounts are all 0 at iteration 1, so a seed written at clock 0 would be erased. The clock therefore starts at
  the number of iterations the seed counts as.
- Ranges differ between neighbours. `transfer` refuses that; `transfer_from_neighbour` allows it. The hands are the
  same, because realization's floor (0.002) keeps every combo the board does not block. Bets map by size.

## Turn subgames

After a solve, `LEAFNET_SUBS=2` reads two turn cards on each flop line that reaches the turn, as samples rooted on that
turn. Each has its own exploitability and is kept only within the 2 % target.

- Bench: 190 read, 163 kept (4.3 per spot). Own exploitability: median 0.94 % of the pot, 90th percentile 2.27 %. The
  solve's CPU is unchanged (0.995).
- Generator (`leaffast-2/subs_data*.jsonl`): 278 parents, 1,266 subgames kept, 172 dropped; 0.29 parents and 1.63
  samples per CPU-minute.

Net error on the same held-out set for every arm: all 2,652 spots of `data_v2.jsonl`, which only measure, plus the 27
held-out parents of the new data. Parents and their subgames stay on the same side of the split. RMS, share of the
pot; 5 seeds per arm (`train_arms.sh`, logs and nets in `leaffast-2/train/`):

| training data | epochs | mean of 5 seeds | lowest to highest | the 5 averaged |
|---|---|---|---|---|
| parents | 40 | **0.2688** | 0.2684 to 0.2691 | 0.2676 |
| parents + subgames | 40 | 0.2701 | 0.2694 to 0.2714 | 0.2689 |
| parents + subgames at weight 0.3 | 40 | 0.2699 | 0.2694 to 0.2706 | 0.2686 |
| parents, about as many training steps as the subgame arms | 220 | 0.2839 | 0.2821 to 0.2866 | 0.2777 |

For scale: predicting check-down values scores 0.2978 and a linear fit on the parents 0.2701. The last row only shows
that training longer on 251 parents overfits.

**Limits.**
- One draw of 278 parents. The seed ranges cover the net's starting point and shuffling, not another draw of spots.
- Every label is one flop's value, and that noise dominates the error, so a small real gain or loss could be hidden.
- The subgames differ from what the net is asked: they start on the turn, at lower SPR (median 2.0 against 3.2), and the
  net's inputs do not say which street a sample is from. An input for the street was not tried.

## Files

- `leaffast-2/`: everything the pod wrote, checked against the pod's sha256 before it was terminated (`SHA256SUMS`
  covers the files as stored; `subs_data.sub.jsonl` is gzipped since).
- `mac/`: the Mac runs: `bench.jsonl` (5 spots), `bench_sar.jsonl` (15), `subs_data*.jsonl` (13 parents, 60 subgames).
- `pod_run.sh` is what the pod ran; its three trainings were replaced by `train_arms.sh`. The pod was driven by
  `results/leafnet_fgs_2026-12-20/pod/` (then a copy of it that fetched one commit instead of cloning, since merged
  back).
- `summarize.py DIR` prints the bench tables (it reads the subgame lines gzipped or not).

## Cost

| pod | time | estimate at $0.96/h | |
|---|---|---|---|
| leaffast-1 | 33 min | $0.53 | cloning the mirror never finished; no solve ran, nothing to keep |
| leaffast-2 | 76 min | $1.22 | everything above |

Both answered 404 after termination. The amounts are rate x minutes: the account balance had not moved when
leaffast-2 ended, and other pods share the account, so it gives no separate figure.
