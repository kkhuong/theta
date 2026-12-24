# Flop values under FGS: how wrong are they, and a tournament leaf net (2026-12-20)

The question: in an FGS sim a hand that sees a flop can bust a player (a cooler), and then there is no next
hand. Does Theta price that risk when it values a pot that goes postflop? Theta has an ICM leaf net for plain ICM.
Under FGS it falls back to the chip values, applied as shares of the pot's prize-money swing.

Branch `theta-leafnet-fgs`. Every flop solve ran on Runpod CPU pods (the Mac's benchmark lock was busy all night;
`pod/pod.sh`, `pod/job.sh` and `pod/collect.sh`, the costs in `results/gpu_cloud/ledger.tsv`); training and the tests
ran on the Mac once the lock came free.

**Ante structure, every spot:** 8-max, blinds 0.5/1, BB ante of 1bb posted first, from the stack
(`bb_ante_first` / `BigBlindAnteFirst`). No other ante.

## Verdict

**The error is material.** Under FGS Theta's flop values are off by **12.7 % of the pot's prize-money swing**
(realization today: chip solves mapped onto the swing) and **19.4 %** (the chip leaf net today). The check-down
alone is off by 15.0 %. Under tournament pressure both players lose value by playing the flop rather than checking
it down: the covered player and the player out of position lose most, 15-23 % of what the pot is worth. The chip
values miss that.

**What fixes it is pricing the tournament at all; FGS itself adds little.** Flop solves paid the plain-ICM value of
the stacks after the hand land within 0.7 % of the swing (RMS; at most 1.7 %, the 20bb bubble) of solves paid the
FGS value. So one net that reads the payoff pressure off whatever valuation is active serves ICM and FGS alike.

**It moves preflop play.** With FGS-payoff flop solves the big blind defends 15-25 pp less at an equal-stack final
table, and less against covering openers but more against short ones at a bubble. Reach-weighted, actions move
4.5-5.9 pp on average and up to 38 pp; seat EVs move by at most 0.0002 of the prize pool.

**Step 2 is done and shipped (opt-in): one tournament leaf net for ICM, FGS, MTT ICM and bounties.** It takes 8
features read off the active valuation's value curve of each end. The shipped v2 was trained on 955 tournament spots
(418 FGS, 537 ICM) plus 204 chip spots. Errors: **2.5 %** on the FGS ends (ICM net 9.2 %, chip net 19.4 %);
**5.9 %** on the ICM net's own 9 test spots (ICM net 5.9 %, so no regression; single class 5.3 against 6.2).
`postflop: {"type": "leafnet", "icm": true}` now works under any tournament model. `realization` gains
`tournament: true`, exact flop solves with the model's payoffs.

**Checked on fresh data after shipping** (two pods, $1.57): on 22 new FGS ends the net is off by **3.7 %** (ICM net
8.4 %, chip mapped 12.4 %). On 24 new plain-ICM spots it is off by **3.6 %** against the old ICM net's **7.7 %**
(satellites 6.4 against 14.7). The plain-ICM accuracy did not regress; it improved.

**A bug fixed on the way.** Realization forced every end's two range means to add up to zero. That is right for
chips and wrong in prize money: both players lose by gambling postflop, and the rest of the table gains. It cancelled
most of the ICM net's effect since 2026-12-16.

**More data:** 3,000-5,000 tournament spots (half FGS), about 5.5-9 pod-hours, **$5-9 on Runpod** (550 spots per
pod-hour at $0.96/h), 3-4.5 hours of wall time on two pods.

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

**v0** (`pod_s2/tour_v0.tdat`) is trained on the ICM net's own data (100 ICM spots plus the 204 chip spots), 5 nets x
48 hidden, 40 epochs (`LEAFNET_TOUR=1 leafnet_train`). Against FGS-exact it is off by 5.5 %, against the ICM net's
9.2 %. Against the 9 exact ICM test spots it is off by 6.4 %, against the ICM net's 5.9 %.

**New data** (Runpod, `data.sh` / `d.sh`, `leafnet_data` one flop per spot, realization's accuracy): 418 FGS spots
(`LEAFNET_FGS=1`, depth 2; `pod_s2`, `pod_d1`, `pod_t1`) and 437 ICM spots (`pod_d1`, `pod_t1`). With the old 100
ICM and 204 chip spots that makes 1,159 spots: 1,027 positions, 99 held out.

**Two training fixes**, found when v1 (`pod_t1/`) diverged on the training rows (RMS 1.45 to 2.07). Some ICM and
FGS spot-players have a pot worth almost nothing to them, such as a satellite seat all but won. Their shares of the
swing run into the tens or thousands (one was 1,069) and swamped the squared error. The trainer now leaves out a
spot-player whose share passes `LEAFNET_TOUR_LIMIT` (3): 23 of 2,310. In prize units a class can lose more than
the pot's swing (the stacks behind), so the tournament net's predictions are held to +-3, not the chip net's +-1.

**Shipped: v2, 60 epochs** (`crates/theta-preflop/data/leafnet_tour.tdat` = `train_v2/tour_v2e60_1.0.tdat`; 5
nets x 48 hidden, 39 inputs, 90 KB). It was picked from four settings (40 epochs, 10 nets, 64 hidden, 60 epochs) by
the two test sets below, which are small. That choice is a mild selection on the test data. A larger independent
test set is the first follow-up.

**Accuracy per model** (% of the pot's prize-money swing, whole range RMS / single class mean absolute):

| test set | check-down | chip net (today, mapped) | ICM net | **tournament net v2** |
|---|---|---|---|---|
| FGS: 28 ends of 8-max FGS spots, 6 flops each, FGS payoffs (56 end-players) | 15.0 / 14.3 | 19.4 / 19.4 | 9.2 / 10.0 | **2.5 / 5.5** |
| the same ends with ICM payoffs (net fed the ICM curve) | | | | 2.4 / 5.4 |
| plain ICM: the ICM net's 9 test spots, 8 flops each (18 spot-players) | 16.2 / 15.4 | 16.6 / 14.6 | 5.9 / 6.2 | **5.9 / 5.3** |

For reference, chip-exact solves mapped (realization today) are off by 12.7 / 12.5 on the FGS ends.

Per FGS case (whole range RMS): bubble_eq20 2.7, bubble_eq30 2.0, bubble_mixed 1.8, sat5_eq30 3.0, ft_eq30 2.7,
ft_eq40 2.8, ft_mixed 1.9, ft_covered 2.8. ICM net: 3.5-12.0. ICM test spots by kind: bubble 7.3 (ICM net 7.7),
final table 0.1 (3.4), satellite 5.7 (4.5), winner-take-all 0.7 (0.2). The plain-ICM total does not regress
(5.85 against 5.87; single class 5.3 against 6.2). The satellites are the weak spot, from 3 test spots.

**Learning curve** (v2, 40 epochs, fraction of the 1,159 spots, held-out positions fixed; `train_v2/`):

| training spots (tournament spots) | FGS ends | ICM test spots | held-out single-flop rows (RMS share) |
|---|---|---|---|
| v0: 304 (100) | 5.5 | 6.4 | 0.277 |
| 25 %: ~290 (~240) | 3.7 | 5.0 | 0.224 |
| 50 %: ~580 (~480) | 4.0 | 7.8 | 0.221 |
| 100 %: 1,159 (955) | 2.8 | 6.3 | 0.220 |
| 100 %, 60 epochs (shipped) | 2.5 | 5.9 | 0.221 |

The single-flop held-out error sits on its floor (one flop's value of a class varies by about 0.2 of the swing;
the chip net's own curve, `pod_s2/learning_curve.txt`, is flat at 0.263-0.267 from 285 to 2,856 spots). The
multi-flop test errors are what move, and they are noisy: the ICM set has 18 spot-players, and the 6-flop FGS
truth carries about 1-2 % of sampling noise itself.

**In a solve**: `postflop: {"type": "leafnet", "icm": true}` now uses the shipped tournament net under any
tournament model (ICM, MTT ICM, FGS, bounties, ...). The API refuses it only under chip EV. Opt-in as before; no
default changed. The golden case `nash_leafnet_icm` gains an FGS step and was re-recorded.

## Independent check: new FGS ends after shipping

The shipped net was chosen among four variants by the test sets above, so they flatter it a little. To check it on
spots no choice ever saw, a pod after shipping (`pod_testA/`, $0.70) solved **16 new ends** (32 end-players) of four
of the eight cases, at a different seed (same settings: FGS depth 2, BB ante 1bb posted first from the stack, blinds
0.5/1, 6 flops, realization defaults). `eval_new.jsonl` keeps only the ends not already in `pod*/eval.jsonl`.

Errors in % of the pot's prize-money swing, whole range RMS / single class mean abs
(`tour_eval_shipped_new.txt`):

| method | new ends | old ends (step 2) |
|---|---|---|
| check-down | 14.8 / 14.1 | 15.0 / 14.3 |
| chip exact, mapped (realization today) | 12.4 / 12.3 | 12.7 / 12.5 |
| ICM net | 8.0 / 9.2 | 9.2 / 10.0 |
| **tournament net, FGS curve** | **3.5 / 5.9** | 2.5 / 5.5 |
| tournament net, ICM curve | 3.4 / 5.9 | 2.4 / 5.4 |

By case (whole range RMS, tournament net with the FGS curve): bubble_eq30 2.6, bubble_mixed 3.8, ft_eq30 2.7,
ft_mixed 4.4. The new error is about 1 point higher than on the selection set: that is the selection bias plus the
noise of a 6-flop truth. The net still cuts the ICM net's error by more than half and the chip mapping's by
three quarters.

A second pod (`pod_testB/`, $0.86) added **6 more new ends** of two cases that the training never saw as test cases
(bubble_eq20 and ft_eq40; the run's time limit stopped it before sat5_eq30 and ft_covered) and **24 new plain-ICM
test spots** (n 9000009-9000032, 8 flops each, the same generator and settings as the 9 step-2 test spots).

New FGS ends of both pods together (22 ends, 44 end-players; `pod_testB/tour_eval_shipped_new_AB.txt`):
check-down 14.7 / 14.2, chip mapped 12.4 / 12.3, ICM net 8.4 / 9.3, **tournament net 3.7 / 6.0** (ICM curve 3.6 / 5.9).
bubble_eq20 4.2 and ft_eq40 4.4 whole range RMS.

New plain-ICM spots (48 spot-players, % of the pot; `pod_testB/icm_eval_24new_tour.txt`):

| model | whole range RMS / single class | bubble | final table | satellite | winner-take-all |
|---|---|---|---|---|---|
| check-down | 17.8 / 16.5 | 16.9 | 13.2 | 28.3 | 3.0 |
| chip net | 18.0 / 15.1 | 14.8 | 13.2 | 31.0 | 3.5 |
| ICM net (the plain-ICM net shipped before) | 7.7 / 7.0 | 4.9 | 4.1 | 14.7 | 3.0 |
| **tournament net** | **3.6 / 4.6** | 2.5 | 1.9 | 6.4 | 3.1 |

All 33 ICM test spots together (`pod_testB/icm_eval_33_tour.txt`): tournament net 4.3 / 4.8 against the ICM net's
7.2 / 6.7. So on fresh data the tournament net does not merely match the plain-ICM net, it halves its error.
Satellites, the weak spot on 3 step-2 spots, are better than the ICM net on 10 new ones (6.4 against 14.7). They
are still the hardest kind. Winner-take-all is a tie (there ICM is close to chips anyway).

## How much data, how long, what it costs

**How much.** From 100 to 955 tournament spots the FGS-end error fell from 5.5 % to 2.5-2.8 %, roughly as N^-0.3.
Going on at that rate, 3,000 tournament spots would give about 2 % and 10,000 about 1.4 %. That is already near the
noise of a 6-flop truth, so more data needs better test sets to show. Recommendation: **3,000-5,000 tournament spots,
about half under FGS**. The tournament features make FGS and ICM spots interchangeable (ICM payoffs land within
0.7 % of FGS payoffs on the same ends), so no quota per stage is needed. Still, cover each kind of the generator with
at least 500 spots: final table, bubble, satellite (the weak spot), and short stacks (others at 8-20bb). Add 24-48
held-out test spots per model at 8 flops (ICM, FGS; MTT ICM and KO if wanted).

**How long.**
- FGS-payoff flop solve, realization defaults, 20-40bb pots of 3-8bb (SPR 2.7-9), on a Runpod cpu3c pod
  (32 vCPU): 6 flops in 22-25 s on an AMD EPYC 9654 host (3.7-4.2 s per flop), 40-55 s on slower hosts (7-9 s per
  flop), two flops at a time. Chip solves cost the same; the FGS curve adds 0.2-0.9 s per end (depth 2).
- Training spots (one flop each, SPR 0.6-15): **550 spots per pod-hour** on a cpu3c-32 pod (4 workers x 8 threads;
  551 in 60 min on pod_d1, 285 in 20 min plus start-up on pod_t1), FGS and ICM alike.
- The Mac (M3 Pro): about 80 spots an hour on the whole machine (results/gtopen2_2026-12-16 §4), about 7x slower
  than a pod.
- Training: 1,159 spots, 5 nets x 48 x 60 epochs: about 1 minute on the Mac.

**What it costs.** Runpod CPU, secure cloud, 32 vCPU / 64 GB, 2026-12-20: cpu3c $0.96/h, cpu5c $1.12/h, cpu3g
$1.28/h. The account allows 64 vCPUs at once, so two pods in parallel. 3,000 more spots take 5.5 pod-hours, about
**$5.30** and 2.75 hours of wall time on two pods. 5,000 take 9 pod-hours, about **$8.70** and 4.5 hours. The 48
test spots (8 flops each) add about $0.50. Spent tonight on this work: **$6.72** in 11 pods (ledger; $5.15 before the two check pods). The ledger's
total with the other agents' sessions at 08:30 PST: $8.56 of the $15.

## Plan: the big data run (waiting for the owner's go-ahead on the budget)

Runpod is frozen since 08:35 PST (balance $6.17; about $8.80 of the $15 spent). Nothing below has been run.

**Update (results/datagen_fast_2026-12-20):** the data code is 7 % cheaper per spot with bit-identical labels, and the
default layout is now one thread per worker (expected ~710 spots per pod-hour, ~$1.35 per 1,000 spots, against 550 and
$1.75). The Mac can make the data for free: `mac_data.sh night` gives an estimated 2,900-4,300 spots a night, so
3,000 spots take one night and 5,000 about two. Cost table for Runpod (expected): 3,000 spots 4.6 pod-hours $4.38;
5,000 7.6 pod-hours $7.30; 10,000 15.2 pod-hours $14.60.

1. **Collect** (`big_run.sh PODS`, on the Mac, from theta/, after the branch is merged). It launches cpu3c-32 pods
   two at a time. Each runs `data.sh` for 100 minutes (2 FGS + 2 ICM workers, 8 threads each) at its own spot
   numbers (FGS from 4,000,000 + 100,000 k, ICM from 5,000,000 + 100,000 k), and collect.sh fetches `pod_bigK/`
   and terminates the pod. pod.sh refuses a launch that would take the ledger past $15.
   - 3 pods: about 3,000 spots, about $6, 4.5 hours of wall time. **It needs about $6 of headroom: today's balance
     just covers it.**
   - 5 pods: about 5,000 spots, about $10, 6.75 hours. **It needs the budget raised.**
   - With no cloud at all, the Mac does about 80 spots an hour: 3,000 spots take about 37 hours of the whole machine.
2. **Train** (`train.sh train_v3 v3`): it picks up `pod_big*/` by itself. About 3-5 minutes on the Mac.
3. **Check** on data no choice saw: `leafnet_tour_eval pod_testA/eval_new.jsonl,pod_testB/eval_new.jsonl` (22 FGS
   ends) and `leafnet_icm_eval` on the 24 new ICM spots (`LEAFNET_OFFSET=9000009`). Ship v3 only if it beats v2e60
   there (3.7 % FGS, 3.6 % ICM) with no kind worse, satellites above all.
4. More test truth for later (about $0.50 when the budget allows): 2 more FGS cases (sat5_eq30, ft_covered) and MTT
   ICM / bounty test spots.

### Run it with the shared spot ledger (2026-12-21, optional)

Same commands as above, with the spot numbers handed out by the ledger (docs/USAGE.md section 20; crates/theta-ledger/README.md)
instead of the fixed `FGS_OFFSET` / `ICM_OFFSET` slices. Data collection stays paused until the owner says go.

    L="cargo run --release -p theta-ledger --example ledger -- --ledger results/leafnet_fgs_2026-12-20/ledger.log"
    $L init hu-fgs --base 3100000; $L init hu-icm --base 2000000     # once; new numbers start there
    # $L exclude DS A B "why"   keeps a range someone else owns out of every claim
    # Mac: LEDGER=.../ledger.log LEAFNET_FGS=1 THETA_THREADS=1 leafnet_data OUT_w0.jsonl 100000   (one process per core)
    # Pod: before launch   $L assign hu-fgs 4000 --worker pod-big1 --machine runpod --ttl-hours 24   -> LEDGER_RANGE=a..b
    #      in the pod       LEDGER_RANGE=a..b LEAFNET_FGS=1 leafnet_data OUT.jsonl 100000       (no ledger file on the pod)
    # On retrieval:         $L reconcile hu-fgs pod_big1/*.jsonl --merge pod_big1/merged.jsonl; $L release ID; $L status

Old slice data joins the ledger the same way: `init`, then `reconcile` on its files.

## Files

- `pod*/eval.jsonl`: every solved end: inputs (ranges, pot, stacks, the FGS and ICM curves, the ICM features), the
  per-class values of every method, the solve settings (`settings`), times. `pod*/machine.txt`: the pod's CPU, the
  commit and the patch.
- `summarize.py` (step 1 table), `compare_preflop.py`, `preflop_*.json` and `preflop_runs.sh` (preflop effect;
  outputs in `pod_preflop2/`, `pod_preflop3/`), `s2.sh` (step 2 pod), `data.sh` / `d.sh` (training data:
  `pod_d1/`, `pod_t1/`, `pod_s2/`), `train.sh` (training and both test sets; `train_v2/`), `learning_curve.sh`,
  `fin.sh` (a gate pod, unused: the Mac's lock came free).
- Code: `theta_postflop::realize::{FlopCurve, solve_flop_evs_curve}`, `theta_preflop::realize::{EndCurve,
  end_curve, end_curve_with, value_curve}`, `Settings::tournament`, `leafnet::{tournament_features,
  tournament_features_icm, rows_tour, LeafNet::predict_tour, shipped_tour}`; examples `leafnet_fgs_eval` (theta-api),
  `leafnet_tour_eval` (theta-preflop), `leafnet_data` with `LEAFNET_FGS=1`, `leafnet_train` with `LEAFNET_TOUR=1`,
  `leafnet_icm_eval` with `LEAFNET_TOUR_NET`.
