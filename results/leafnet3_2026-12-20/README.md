# Three-player leaf net (2026-12-20, branch theta-leafnet3)

Kevin approved on 2026-12-20: a learned value for flops that **three players** see with chips behind (open + flat +
big blind, called squeezes, limped pots). Today a preflop solve with `postflop: realization` or `leafnet` values those
ends with "kind means": the frequency-weighted mean table of the solved heads-up ends of the same kind (last to act
or not, stack-to-pot class < 1.5 / < 4 / more; `theta_preflop::realize::compute`). That ignores the third player:
in a three-way pot a hand realizes less of its raw share (more players to get through, more ranges that beat it).

Reference: GTOpen's three-player leaf net (PR #268 on MatthewPDingle/GTOpen, 1.56.0, Apache-2.0). Ideas taken, no
code copied (GTOpen's net is one 517-input row per spot in Python/CUDA; theta's is per class, in theta's
`LeafNet`): the net learns a **correction on top of the check-down value** (a net that outputs zero is exactly the
plain check-down solve), a flop-blind student trained on flop-aware values, chip EV only, four-way pots stay as they
are. GTOpen's own numbers: check-down 8-13 % of the pot per class on held-out games, the net 1.8-4.0 %.

## 1. Design

### What the net predicts

Per player and hand class of a three-way end: **postflop value minus check-down value, as a share of the pot**
(the same target as the heads-up net, `realize::Solved::delta`). The check-down value is the class's showdown share of
the pot on the dealt board; `delta = 0` everywhere is the plain check-down model, which is what a preflop solve without
realization uses. In a preflop solve the tables are applied as the heads-up ones (`mc::realization`): added to the
showdown value of every deal that ends there; under chip EV the three players' range-weighted means are corrected to
add up to nothing (chips only move between them).

### Inputs (one row per player and class, 45 numbers; `realize::leafnet3::rows3`)

| group | inputs |
|---|---|
| the class | the heads-up net's 20 hand features (cubic in all-in equity against the earlier opponent, pair, suited, ranks, gaps, ace), its all-in equity against each opponent, their product (a proxy for beating both), its weight in its own range, where it sits in its own range by that product |
| the three ranges | widths and mean strengths (all-in equity against a random hand) of the player's and each opponent's range; the range's mean "beats both" |
| stacks and pot | the player's stack-to-pot ratio against the deeper opponent (log and 1/(1+SPR)), each opponent's chips behind relative to the player's (log): side pots matter three-way |
| position | first, middle or last to act after the flop (one-hot); opponents come in postflop order |
| heads-up prior | **the heads-up net's value of the class against each opponent alone** (at that pair's SPR and position), their mean and product: theta's "teacher" for the two-way fights; the three-way net learns how the third player changes them |
| interaction | (beats-both minus the range's mean) x log SPR; equity difference between the two opponents |

Board class: not an input. As the heads-up net, the net is flop-blind and learns the mean over flops from one random
flop per spot (drawn from the 44 flop classes by weight); GTOpen PR #268 does the same. ICM / FGS: later (the
tournament models keep the kind means at three-way ends; the heads-up tournament nets show the way: payoff-pressure
features per player).

### Outputs and file

An ensemble of three MLPs (45 -> 48 -> 48 -> 1, tanh, theta's `LeafNet` format, `.tdat` kind 3, deterministic tanh),
one value per row, held to +-1 of the pot. Trained by `theta-preflop/examples/leafnet3_train.rs` (Adam, weighted
squared error, weight = the class's weight on the board + 0.02). Loaded from `THETA_LEAFNET3` (no net is compiled in
yet: Kevin decides what ships).

### Labels: the postflop tree

Exact single-flop solves of theta-postflop's 3-player mode (`multiway::Game`, DCFR, 16-bit, suit isomorphism; new
wrapper `theta_postflop::realize3::solve_flop_evs3`, which also builds the bet-less game for the check-down values):

- **flop 33 %, turn and river check or all-in; all-in always offered; raises all-in only; 2 bets or raises per
  street; every player the same menu** (donk bets included: in the 3-player mode anyone can bet first);
- stop at **3 % of the pot** (largest best-response gain of any player) or **30 iterations**, checked every 10.

Why: the heads-up net's tree (realization's default: flop b33 / turn b75 / river check or all-in, raises all-in
only, cap 2) was the first choice, so the two nets would value the same postflop game; three-way it costs ~110 CPU s
per iteration (section 2), so the turn bet is dropped (turn and river: check or all-in). The looser stop (3 % / 30
against 2 % / 60 heads-up) keeps a spot near ten CPU minutes; section 2 gives the convergence it reaches. The roadmap's "richer training tree" question (two flop sizes, a river b75) applies
here as well, later and only if it moves preflop answers heads-up first.

### Spots (`theta-api/examples/leafnet3_data.rs`)

Spot `n` is drawn from its number alone (resumable, its own numbers: the heads-up generator's spot numbers are
unrelated). Pot 10 bb of dead money, **no blinds or antes postflop** (the antes are in the pot; which ante structure
built the pot does not matter to the postflop game, only the pot and the stacks do). Kinds:

| kind | share | ranges (postflop order) | SPR |
|---|---|---|---|
| srp3 (open + flat + big blind) | 45 % | BB 15-50 % capped (top 2-8 % out, 80 %), opener 10-40 %, flat 5-20 % capped (70 %); 70 % BB-opener-flat, 30 % SB flat-BB-opener | 1.5-15 |
| squeeze (called squeeze) | 20 % | squeezer 3-10 %, raiser and caller 2-10 % capped (top 1-3 %); squeezer at any position | 0.6-5 |
| limp (three limpers) | 20 % | 25-85 % each, capped 70 % (top 3-12 %) | 3-15 (25 capped by LEAF3_SPR_MAX) |
| random | 15 % | 6-65 % each, capped 40 % | 0.6-15 |

Ranges are the top share of hands by all-in equity, the last tenth mixed at 0.5, 30 % of classes at a random part
(as the heads-up generator). Stacks: 60 % of seats have the effective stack, the rest up to twice it (side pots).
Classes outside a range get the floor weight 0.002 with chance 5 % per class and spot (realization's floor puts every
class in every heads-up solve; three-way that would triple the hands and the cost, so the floor is sampled: over the
data every class gets values; 25 % cost 1.5x more, section 2).

Safety (as leafnet_data): waits while `PAUSE` sits beside the output, while `~/Code/.bench_lock` or a
`~/Code/.bench_want_*` exists, while `theta tune` runs, while swap grows by 256 MB, below 10 % free memory or 25 GB
free disk; one solver thread per worker (LEAF3_THREADS); a spot whose 16-bit state would exceed LEAF3_MAX_MB (2,500)
is written as skipped (so line numbers stay spot numbers); lines are written whole and a half line is dropped on
resume.

## 2. Cost per spot (measured 2026-12-20)

The solver's own estimate (`LEAF3_ESTIMATE=1`, `solver::estimate`: 16-bit state and CPU seconds per iteration on
the M3 Pro, within 0.86-1.19x of measured wall time per docs/reference/multiway.md), the same 60 spots (n 0-59):

| tree, floor | mean state | largest | CPU s per iteration | hands per spot (3 players) |
|---|---|---|---|---|
| flop b33, **turn b75**, river check / all-in, floor on 25 % of out-of-range classes | 2,742 MB | 6,376 MB | 107.8 | 1,815 |
| same tree, floor 5 % | 1,949 MB | 5,454 MB | 74.5 | 1,225 |
| **flop b33, turn and river check / all-in, floor 5 %** (chosen) | **474 MB** | **1,309 MB** | **23.3** | 1,225 |
| same, cap 1 (no all-in raise over a bet) | 430 MB | 1,084 MB | 18.2 | 1,225 |

The heads-up net's exact tree (turn b75) costs ~110 CPU s per iteration three-way, so about 70 CPU minutes per
spot at 40 iterations: a few hundred spots would be ~400 CPU hours. Dropping the turn bet (the turn and river keep
check or all-in, so stacks still go in at low SPR) cuts it 3-4.6x; the sampled floor (5 % of the out-of-range
classes, against realization's every class) cuts the hands by a third. What the chosen tree gives up: turn
bets below all-in, so at deep SPR (above ~6) the net learns a game where the turn is check or shove; its values there
lean toward the check-down for medium hands. Stated in the net's meta (`tree`) and here; the next tree to try is
the heads-up one (turn b75) once a GPU or cloud budget makes it affordable.

Measured: spot 1 (called squeeze, Jc7c6d, SPR 5.4, 108/108/144 hands) took 472 s on one thread under load (others'
test runs, load 70-120) with 30 iterations; the largest gain went 27.4 % (10 iterations) -> 10.3 % (20) -> 5.4 % (30)
of the pot, short of the 3 % target. Per-class delta noise at that stop is below the effect sizes (range deltas
+7.1 / -10.5 / +1.0 % of the pot for the three players), but 40 iterations would reach ~3.5 %: a choice for the full
run (+33 % cost).

Rate on this Mac: one nice-20 worker gets ~0.5-1 core while other agents build and test, so ~5-8 spots per hour
per worker; 3 workers ~15-25 an hour when the Mac is not timing (the workers wait whenever `.bench_lock` or a
`.bench_want_*` exists: most of the 22:00-08:00 window on busy nights).

## 3. Pilot (status 2026-12-21 00:30: paused)

Started 2026-12-20 22:49 (3 workers, one solver thread each, nice 20, `pilot.sh`). From 23:50 the workers mostly
waited, as the rules require: the bench lock and want files (other agents' timings), memory under 10 % free and swap
growth (other jobs). At 00:30 Kevin paused leaf-net data ("We can get leaf data later": the Mac goes to engineering
until the GPU parity work is merged). Kept: **1 spot** (`data/pilot_a_w1.jsonl`, n = 1). The other workers' spots in
progress were lost (a stop loses at most the spot being solved). No net is trained yet, so there are no accuracy
numbers yet. Restart: `results/leafnet3_2026-12-20/pilot.sh` (it resumes from the lines written).

Still to do, in this order, when data resumes:

1. ~100 spots -> `leafnet3_train` (held out n % 10 == 9) -> the error table: check-down, kind means, mean of the
   heads-up pairs, the net, per class and per range, % of the pot, by spot kind.
2. Preflop check: `leafnet3_preflop 3max40` and `6max30` (BB ante 1 bb posted first, from the stack; blinds
   0.5 / 1): kind means vs net vs exact three-way solves (4 flops) at the 3 most frequent three-way ends, plus the
   preflop decisions that moved and the share of three-way flops.
3. "Zero net = plain solve": checked by tests (`leafnet3::tests::zero_net_gives_the_checkdown`,
   `realize::tests::three_player_net_values_the_three_way_ends`: a net of zero weights gives every three-way end a
   zero table, the check-down; with the setting off the ends keep their old source).

## 4. Full data run: plan and cost

- **Size**: the heads-up chip net's learning curve flattened past ~1,000 spots (results/leafnet_2026-12-14,
  results/leafnet_fgs_2026-12-20); three players add a third range and position, so plan **2,000 spots** and
  check a learning curve (LEAFNET-style fractions) at 500 / 1,000 / 2,000.
- **Cost**: ~23 CPU s per iteration x 30 iterations + 3 checks (~2 iterations each) ~ **12 CPU minutes per spot**
  (estimate; the one measured spot, a narrow squeeze, took 8 minutes on a loaded core). 2,000 spots ~ **400 CPU
  hours**.
- **Mac only (the default)**: background workers whenever no lock or want file is held and memory and swap allow.
  6 workers on an idle Mac ~30 spots an hour; on the nights seen so far (timings and other agents most of the
  time) maybe a third of that: **~2-4 weeks** for 2,000 spots, ~4-7 days for 500. Daily: `pilot.sh` (GROUP a / b),
  `PAUSE` to stop.
- **Cloud (only with Kevin's OK)**: CPU pods, one thread per worker. A 32-vCPU pod at roughly $0.6-1.0 an hour
  does ~150 spots an hour: 2,000 spots ~13 hours, **~$8-13** (inside the $30 theta budget left after deposits;
  state the exact price before the run, auto-terminate).
- **Richer tree later** (turn b75 as heads-up): 4.6x the cost per spot (section 2): only on the GPU 3-player path or
  the cloud, and only if the heads-up "richer tree" test shows the turn bet matters for preflop answers.

## Reproduce

```
export CARGO_TARGET_DIR=~/Code/.theta-target-leaf3
cargo build --release -p theta-api --example leafnet3_data
cargo build --release -p theta-preflop --example leafnet3_train
# data: 3 workers, one thread each, nice 20
for w in 0 1 2; do LEAF3_WORKER=$w LEAF3_WORKERS=3 nice -n 20 $CARGO_TARGET_DIR/release/examples/leafnet3_data \
  results/leafnet3_2026-12-20/data/pilot_w$w.jsonl 200 & done
# train (held-out: n % 10 == 9)
LEAF3_REPORT=results/leafnet3_2026-12-20/pilot_report.json $CARGO_TARGET_DIR/release/examples/leafnet3_train \
  results/leafnet3_2026-12-20/data/pilot_w0.jsonl,... results/leafnet3_2026-12-20/leafnet3_pilot.tdat 60 3 48
```
