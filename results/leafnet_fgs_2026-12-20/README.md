# Flop values under FGS: how wrong are they, and a tournament leaf net (2026-12-20)

Kevin's question: in an FGS sim a hand that sees a flop can bust a player (a cooler), and then there is no next
hand. Does Theta price that risk when it values a pot that goes postflop? Theta has an ICM leaf net for plain ICM.
Under FGS it falls back to the chip values, applied as shares of the pot's prize-money swing.

Branch `theta-leafnet-fgs`. Every solve ran on Runpod CPU pods (the Mac's benchmark lock was taken all night):
`pod/pod.sh`, `pod/job.sh` and `pod/collect.sh`, the costs in `results/gpu_cloud/ledger.tsv`.

**Ante structure, every spot:** 8-max, blinds 0.5/1, BB ante of 1bb posted first, from the stack
(`bb_ante_first` / `BigBlindAnteFirst`). No other ante.

## Verdict

**The error is material.** Under FGS Theta's flop values are off by **12.7 % of the pot's prize-money swing**
(realization today: chip solves mapped onto the swing) and **19.4 %** (the chip leaf net today). The check-down
alone is off by 15.0 %. Under tournament pressure both players lose value by playing the flop rather than checking
it down: the covered player and the player out of position lose most, 15-23 % of what the pot is worth. The chip
values miss that.

**What fixes it is pricing the tournament at all; FGS itself adds little.** Flop solves paid the plain-ICM value of
the stacks after the hand land within 0.8 % of the swing of solves paid the FGS value (at most 1.7 %, the 20bb
bubble; 0.7 % RMS over all ends). So one net that reads the payoff pressure from whatever valuation is active serves ICM and FGS alike. The
first such net, trained on the same 100 ICM spots as the ICM net, is off by **5.5 %** on the FGS ends, against
9.2 % for the ICM net.

## Step 1: the error under FGS

`leafnet_fgs_eval` (theta-api example) runs the Monte Carlo preflop solver under FGS (depth 2, 3-way pots followed
to depth 1, at most 3 players in a pot, the general tree's default sizes). It takes the chip leaf net for two rounds
of 20M deals, then 20M more. Then it takes the 3-4 most frequent heads-up ends that see a flop with chips behind,
with the ranges that reach them. Each end is solved on 6 flops (realization's default tree and accuracy: flop 33 %,
turn 75 %, river check / all-in, 2 % of the pot or 60 iterations) three times:

- **FGS-exact**, the truth: every terminal is paid the FGS value of the stacks after the hand (the next 2 hands
  simulated, then ICM; a stack of 0 busts its owner). This is the new `realization` setting `tournament: true`.
  It reads 33+ points of the end's value curve (`theta_preflop::realize::end_curve`, `Valuation::end` on every
  stack the out-of-position player can end with) into `theta_postflop::realize::solve_flop_evs_curve`.
- **ICM-exact**: the same with the plain-ICM value of the stacks after the hand.
- **chip**: a chip solve, its shares applied as Theta applies them under FGS today (the end's first player's swing).

Values: a hand class's postflop minus check-down value, as a share of what the pot is worth to that player (its
swing). Errors per end and player: whole range (the range-weighted mean error, RMS over end-players) / single
class (the weighted mean absolute error).

Cases (stacks in bb, seats UTG..BB; payouts relative 1, .68, .5, .38, .3, .24, .2, .17, normalised):

| case | stacks | payouts |
|---|---|---|
| ft_eq30 / ft_eq40 | 8 x 30 / 8 x 40 | final table, all 8 paid |
| ft_mixed | 55 40 30 25 20 35 18 27 | final table |
| ft_covered | 15 45 30 60 25 20 35 22 | final table |
| bubble_eq30 / bubble_eq20 | 8 x 30 / 8 x 20 | 7 paid (bubble) |
| bubble_mixed | 50 35 22 28 40 18 25 32 | 7 paid |
| sat5_eq30 | 8 x 30 | 5 equal seats |

**28 heads-up ends (56 end-players), errors vs FGS-exact, % of the pot's prize-money swing (whole range / single class):**

| | check-down | chip exact, mapped (realization today) | chip net, mapped (leafnet today) | ICM net | ICM exact | **tournament net v0** |
|---|---|---|---|---|---|---|
| all 28 ends | 15.0 / 14.3 | 12.7 / 12.5 | 19.4 / 19.4 | 9.2 / 10.0 | 0.7 / 0.5 | **5.5 / 7.8** |

Per case, whole range RMS (from `tour_eval_v0.txt`):

| case (end-players) | check-down | chip exact, mapped | ICM net | tournament net v0 (FGS curve) |
|---|---|---|---|---|
| bubble_eq20 (8) | 16.7 | 14.9 | 3.5 | 3.8 |
| bubble_eq30 (6) | 15.4 | 14.0 | 11.8 | 6.4 |
| bubble_mixed (6) | 15.9 | 13.3 | 10.2 | 6.4 |
| sat5_eq30 (8) | 16.2 | 15.2 | 12.0 | 5.8 |
| ft_eq30 (6) | 13.7 | 11.6 | 8.5 | 5.2 |
| ft_eq40 (8) | 12.5 | 9.6 | 10.6 | 7.1 |
| ft_mixed (6) | 13.8 | 10.6 | 7.7 | 4.6 |
| ft_covered (8) | 14.7 | 10.7 | 6.1 | 3.7 |

FGS-exact range means (postflop minus check-down, share of own swing) run from -1 % (in position, covering) to -23 %
(out of position at the bubble): e.g. bubble_eq30, BB defending a 2.3x BTN open, -23 % for the BB and -6 % for
the BTN. The chip model says the BTN wins postflop. Per end: `summarize.py` over `pod*/eval.jsonl`.

The FGS curve costs 0.2-0.9 s per end (depth 2), next to 20-55 s for the end's 6-flop solve.

### A bug found on the way: prize-unit tables were forced to zero-sum

Realization subtracted from each heads-up end's two range means their average, so that they add up to zero: right
for chips, which only move between the two players. In prize units it is wrong: two players gambling postflop hand
prize money to the rest of the table, so both lose (the FGS-exact means above add up to about -20 to -30 % of the swing).
The correction handed that back to both, which cancelled most of the tournament effect. It hit the ICM net (since
2026-12-16) as well as the new tournament payoffs. Now tables in prize units (the ICM and tournament nets,
`tournament: true` solves, and kind means when the solved ends are in prize units) keep their means.
`old_zero_sum_*` in `pod_preflop2/` is a run from before the fix: with it, the BB called a BTN open 59 % of the time (chip solves:
18 %), the opposite of what the payoffs say.

### Preflop effect

`nash` under FGS (depth 2) with realization: 6 flops and the 8 most frequent heads-up ends per round, 40M deals plus
3 rounds of 20M, the general tree, at most 3 players in a pot. Chip solves (today) are set against
`tournament: true` (FGS payoffs, after the zero-sum fix), with the bucket model for reference. Tools:
`compare_preflop.py`, `preflop_ft_eq30.txt` and `preflop_bubble_mixed.txt`; raw outputs in `pod_preflop2/`
(`pod_preflop3/` ran the tournament cases).

**ft_eq30** (8 x 30bb, final table). The big blind defends much less once the flop is priced in prize money. It
calls opens 18-26 % instead of 38-51 %: vs BTN 26 % instead of 51 %, vs UTG 18 % instead of 38 %. It folds 15-20 pp
more and 3-bets slightly more. The SB completes 20 % instead of 42 % and folds 35 % instead of 17 %. 41 decisions
are reached in at least 2 % of deals; they move 4.5 pp on average (reach-weighted), 28 pp at most. With tournament
payoffs the BB's folding frequencies land next to the bucket model's (e.g. vs CO 59 % against the bucket model's
59 % and the chip realization's 44 %). Seat EVs move by at most 0.0002 of the prize pool (BB -0.00021, SB -0.00010).

**bubble_mixed** (8 players, 7 paid, stacks 50 35 22 28 40 18 25 32). 46 decisions, 5.9 pp on average, 38 pp at most,
almost all at the BB, and the direction follows who covers whom. Against covering openers the BB defends less: vs
UTG (50bb, covering the BB's 32bb) it calls 14 % instead of 50 %, vs UTG+1 (35bb) 14 % instead of 39 %. Against
short openers it covers, it defends more: vs LJ (22bb) 61 % instead of 22 %, vs BTN (18bb) 55 % instead of 18 %. Seat
EVs move by at most 0.0002 of the prize pool.

Caveat: three realization rounds are not a converged solve. In every run the flop-end frequencies still moved
16-18 % of deals in round 3, so single numbers are noisy. The direction (less defence, more so against covering
stacks) is what the payoffs predict.

## Step 2: one tournament net for ICM and FGS

**Inputs** (`leafnet::tournament_features`, 8 more than the chip net's 31): for each player, own then other, four
log ratios to a chip game (0 there), all read off the active valuation's value curve of the end:

1. what winning the pot plus the effective stack adds over winning the pot, per the player's swing, against E/pot;
2. what losing the effective stack after losing the pot costs, likewise;
3. and 4. the same for half the effective stack (the curve's bend).

The ICM net had 2 features: the log of (1) over (2) at the full stack. Any valuation gives these numbers: ICM,
MTT ICM, FGS, bounties (their jumps at a bust are in the curve). In a solve they come from `end_curve`. In training
they come from the spot's ICM table (`tournament_features_icm`) or from the FGS curve the generator stores
(`leafnet_data` with `LEAFNET_FGS=1`).

**v0** (`pod_s2/tour_v0.tdat`): the ICM net's own data (100 ICM spots plus the 204 chip spots), 5 nets x 48
hidden, 40 epochs (`LEAFNET_TOUR=1 leafnet_train`). Single-flop held-out ICM rows: RMS 0.1998 of the swing (the ICM
net: 0.202 when it was trained; chip net 0.249, check-down 0.264). Against FGS-exact: table above, 5.5 % against the
ICM net's 9.2 %.

PENDING: v1 on new ICM + FGS data, ICM truth check (no regression), accuracy table per model.

## How much data, how long, what it costs

PENDING learning curves (`pod_s2/learning_curve/`).

Measured speeds:
- FGS-payoff flop solve, realization defaults, 20-40bb pots of 3-8bb (SPR 2.7-9): on a Runpod cpu3c pod (32 vCPU),
  6 flops took 22-25 s on an AMD EPYC 9654 host (3.7-4.2 s per flop) and 40-55 s on slower hosts (7-9 s per flop),
  two flops at a time. A chip solve costs the same (20-50 s), so tournament payoffs are free apart from the curve
  (0.2-0.9 s per end under FGS depth 2, instant under ICM).
- Training data (`leafnet_data`, one flop per spot, SPR 0.6-15): 4 workers x 8 threads on a cpu3c-32 pod, 24-26 s
  per spot per worker, so about 6.5 s per spot or 550 spots per pod-hour (FGS and ICM alike).
- The Mac (M3 Pro, 11 cores): the earlier measurement was 37 s per ICM spot on 4 threads under load, about 80 spots
  an hour on the whole machine (results/gtopen2_2026-12-16 §4).

Runpod CPU prices (2026-12-20, secure cloud, 32 vCPU / 64 GB): cpu3c $0.96/h, cpu5c $1.12/h, cpu3g $1.28/h. The
account allows 64 vCPUs at once, so two 32-vCPU pods.

## Files

- `pod*/eval.jsonl`: every solved end: inputs (ranges, pot, stacks, the FGS and ICM curves, the ICM features), the
  per-class values of every method, the solve settings (`settings`), times. `pod*/machine.txt`: the pod's CPU, the
  commit and the patch.
- `summarize.py` (step 1 table), `compare_preflop.py`, `preflop_*.json` and `preflop_runs.sh` (preflop effect),
  `s2.sh` (step 2 pod), `data.sh` (training data), `learning_curve.sh`.
- Code: `theta_postflop::realize::{FlopCurve, solve_flop_evs_curve}`, `theta_preflop::realize::{EndCurve,
  end_curve, end_curve_with, value_curve}`, `Settings::tournament`, `leafnet::{tournament_features,
  tournament_features_icm, rows_tour, LeafNet::predict_tour, shipped_tour}`; examples `leafnet_fgs_eval` (theta-api),
  `leafnet_tour_eval` (theta-preflop), `leafnet_data` with `LEAFNET_FGS=1`, `leafnet_train` with `LEAFNET_TOUR=1`,
  `leafnet_icm_eval` with `LEAFNET_TOUR_NET`.
