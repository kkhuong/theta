# Leaf-net training data: cost per spot before the cloud run (2026-12-20)

Kevin: "before we run on the cloud to get leafnets, lets make sure code is as efficient as possible to save money".
The data run itself stays on hold (results/leafnet_fgs_2026-12-20, "Plan: the big data run"). Branch
`theta-datagen-fast` (on `theta-leafnet-fgs`). Mac only, no pod was started. Everything here was measured on Kevin's
M3 Pro while he played online and other agents built and tested (load 25-120): every timing is CPU time of
one-thread processes under `nice -n 20`, which load disturbs much less than wall time, and no timing is from a quiet
machine (the night window's `bench.sh lock --quiet` never had load under 3). Treat percentages as about +-10 %.

**Ante structure, every spot:** as in leafnet_data: heads-up flop spots, pot 10bb dead; FGS spots come from an 8-max
style table with blinds 0.5/1 and a BB ante of 1bb posted first, from the stack (`bb_ante_first`); ICM spots have no
ante (the tournament around the pot only sets the payouts).

**What a training spot is.** One heads-up flop spot of `leafnet_data` = ONE flop solve (realization's tree: flop 33 %,
turn 75 %, river check / all-in; 2 % of the pot or 60 iterations, checked every 20), plus the check-down game, plus
(FGS spots) the FGS value curve (33 points, depth 2). The "6-flop truth" is the test set only (`leafnet_fgs_eval`,
28 + 22 ends, 6 flops each); it costs about $0.50 per 24 ends and is not where the money goes.

## Verdict

**Run it on the Mac, not Runpod** (Kevin: free first, cloud only if needed): with these changes the Mac makes an
estimated 290-380 spots an hour overnight (8 one-thread workers), so 3,000 spots take one night and 5,000 about two
(section "Mac plan"). Runpod numbers below for comparison.

| | spots per pod-hour of data (cpu3c-32) | $ per 1,000 spots ($0.96/h) |
|---|---|---|
| before (2 + 2 workers x 8 threads) | 550 (measured, pod_d1) | $1.75 |
| exact savings only (same labels to the bit) | ~590 | ~$1.63 |
| **plus one thread per worker (new default)** | **~710 expected (590-800)** | **~$1.35 ($1.20-1.63)** |

- **Exact, labels bit-identical: 7 % less CPU per spot** (solver.rs, realize.rs). A tournament solve's
  exploitability check walked the best responses twice (6 tree walks; 4 needed), and the solve then walked the
  average strategies once more to read the hand EVs the last check had just computed. Now 4 walks per check and no
  extra read.
- **One thread per worker (data.sh default, big_run.sh 16 FGS + 16 ICM x 1 thread).** CPU per spot is the same in both
  layouts (measured: 764 CPU-s for the same 12 spots either way), so on a dedicated pod the gain is the time 8-thread
  solves spend waiting (synchronisation, the serial parts of a spot). That cannot be measured on a loaded Mac; the
  estimate is 1.1-1.35x. big_run.sh's first pod measures it on its own host for free (15 minutes in the old layout,
  then the new one; both phases' spots are valid data; `pod_big1/layout.txt`).
- **Kept: the stopping rule (2 % or 60 iterations).** The labels are not over-converged. Per class the solve error
  (RMS 0.02 of the swing) is tiny next to the one-flop noise (about 0.2-0.3), but the range-mean error, which is what
  the tests score, is 1.0 % of the swing at 2 %/60 and doubles to 2.0 % at 2 %/40 (bias: the in-position player low
  by 1.2 %), against a net error of 2.5-3.7 %. The 25 % saving would cost more accuracy than 25 % more data buys.
- **Not worth it / not possible:** warm starts and tree reuse (every spot has its own ranges, stack depth, flop and
  payoffs; building is 0.1 % of the time), payoff caching (already a per-terminal table; 0.1 %), fewer curve points
  (the FGS curve has kinks: dropping every other point moves it by a median 6 % of the swing), batching (already many
  spots per process), I/O and Python (none in the loop), more flops per spot (one flop per spot is the best use of a
  solve: the net learns the flop average, and more spots also cover more inputs), a GPU pod (below).

## Profile (where the time goes)

`datagen_probe` (theta-api example) runs leafnet_data's own spots (same numbers, same draws: the spot sampler moved
into `examples/leafnet_spots/mod.rs::draw`, and leafnet_data reproduces pod_d1's spot 3,100,000 bit for bit) with
`theta_postflop::realize::FlopTrace`: the process CPU of each phase of a one-thread solve, and the labels at every
exploitability check. 24 spots (12 FGS 3,100,000 + 37k, 12 ICM 2,000,000 + 37k, k = 0..11 in two workers),
solved to 200 iterations so every stopping rule can be read off one solve (`probe/`, `probe/analysis.txt`). The probe's
labels at the data's stopping point equal the pods' labels for all 17 spots in both (to its 5-decimal rounding).

CPU per spot at the data's rule (one thread, after the check fix; FGS and ICM together):

| phase | s | share |
|---|---|---|
| CFR iterations (`Game::iterate`) | 66.8 | 82.5 % |
| exploitability checks (every 20 iterations) | 8.2 | 10.1 % (15 % before the fix) |
| FGS value curve (FGS spots only: 8 s there, 0.8-21 s by table size) | 4.0 | 4.9 % |
| reading the hand EVs (now reused from the last check) | 1.8 | 2.2 % -> 0 |
| tree build + payoff table | 0.06 | 0.1 % |
| check-down game | 0.08 | 0.1 % |
| writing the line, the spot sampler, aggregation | - | < 0.1 % |

Peak memory of a one-thread worker: 1.07 GB (16-bit, suit-isomorphic trees; SPR up to 15). 32 workers fit a 64 GB pod.

The check fix in walks: before, one check cost 3.6 iterations' worth of CPU (spot 3,100,000: 2.08 s per check against
0.58 s per iteration, `probe/before_check_fix_*`), after it 2.45 (1.46 s against 0.59 s), the 4/6 expected.

## Stopping rule (label noise floor)

From `probe/analysis.txt` (24 spots; reference = the same solve at 200 iterations, 0.32 % of the pot): label error
per class (weighted RMS / max, share of the pot's prize-money swing) and of each player's range mean (RMS and mean
bias), CPU per spot.

| rule (target, max iterations) | CPU s | class RMS | class max | range-mean RMS | bias OOP / IP |
|---|---|---|---|---|---|
| **2 %, 60 (kept)** | 81.0 | 0.0215 | 0.21 | **0.0104** | -0.0030 / -0.0048 |
| 3 %, 60 | 74.4 | 0.0260 | 0.28 | 0.0106 | -0.0035 / -0.0052 |
| 4 %, 60 | 72.8 | 0.0280 | 0.28 | 0.0138 | -0.0044 / -0.0067 |
| 2 %, 40 | 60.5 | 0.0340 | 0.28 | 0.0199 | -0.0017 / -0.0118 |
| 20 iterations | 34.3 | 0.0970 | 0.93 | 0.0547 | -0.0025 / -0.0398 |
| 80 iterations | 119.4 | 0.0109 | 0.14 | 0.0051 | -0.0009 / -0.0023 |
| 2 %, 100 | 92.0 | 0.0192 | 0.21 | 0.0087 | -0.0039 / -0.0036 |

The noise floor of a one-flop label is the flop itself: one flop's value of a class varies by about 0.2-0.3 of the
swing from flop to flop (the held-out single-flop error sits at 0.22 at any data size, results/leafnet_fgs_2026-12-20;
0.3 in results/leafnet_2026-12-14). Against that, per class, every rule from 3 %/60 up is noise-free. But the error
is not noise in the range means: early DCFR averages under-value the in-position range by about 1 % of the swing at
40 iterations, the same sign in every SPR bin, and that bias does not average out over spots. The tests (whole range
RMS, 2.5-3.7 % for the shipped net) would absorb it as a floor. 3 %/60 saves 8 % with the same range-mean error
(the low-SPR spots stop at 20 iterations instead of 28); not taken, because it is inside this sample's noise and would
make the training labels looser than the solves realization itself runs (2 %/60). If anything, high-SPR spots are
under-converged (SPR 6-15: 2.8-3.4 % of the pot at 60 iterations); 2 %/100 costs 14 % more for 0.9 % range-mean error.

## Thread layout

`layout_ab.sh`: the same 12 ICM spots, A = one process x 6 threads, B = 6 processes x 1 thread, alternating, both 6
threads under `nice -n 20` (`layout/`).

| run | wall s | CPU s (user + sys) | load |
|---|---|---|---|
| A1 (1 x 6) | 253 | 778 | 48 |
| B1 (6 x 1) | 372 (busiest worker; mean worker 308) | 812 | 24 |
| A2 (1 x 6) | (paused 40 min by the coordinator: wall discarded) | 755 | 18-114 |

Labels: identical in both layouts (and to the pods' 8-thread labels). User CPU per spot is the same (764.6 s and
764.4 s; A2 742.5 s): the multi-threaded solve wastes no CPU spinning (B's system time is higher, 48 s against
12-14 s, likely six processes faulting in their trees; 4 % of the CPU, inside the load noise but noted). B2 was not
run (stopped to free the machine). Wall time on a machine at load 24-48 measures the share
the scheduler gave each run, not the layout, and B's 6 workers finish unevenly (2 spots each). So the Mac cannot
show the gain. What it would be on a pod: with every vCPU busy in both layouts, the old layout loses the time its
threads wait for each other (per-street synchronisation in each of 60 iterations, the parts of a spot that run on
one thread: build, curve set-up, aggregation). On quiet machines theta's postflop solve scales 5.1x on the M3 Pro's 11
cores (results/tune_2026-12-14) and 7.6x on 20 vCPU of an i5-13600K (turn tree, results/gpu_cloud_2026-12-20_nvidia_
geforce_rtx_4090_b), so an 8-thread solve keeps perhaps 75-90 % of its threads busy: 1.1-1.35x for one thread per
worker. Run A2/B2 were discarded (paused mid-run to protect Kevin's session).

## GPU pod?

Estimate from existing numbers only. On the RTX 4090 pod the wgpu kernel ran a turn tree 1.13x as fast as the same
pod's 20 vCPU (`gpu_cloud_2026-12-20_nvidia_geforce_rtx_4090_b`), and it refuses 16-bit storage, which the data uses
(f32 trees take twice the memory). So one 4090 is worth about 20 vCPU of multi-threaded solving, roughly 0.6 of a
cpu3c-32 pod in this layout, at $0.34/h (community) to about $0.69/h (secure): about the same per spot, with flop
trees on the GPU unmeasured and the kernel still behind a refusal for compressed storage. Not worth engineering for a
$5-10 run; CPU pods stay.

## Mac plan (free)

`results/leafnet_fgs_2026-12-20/mac_data.sh night|day` (theta/ folder; build `leafnet_data` release into
`~/Code/.theta-target-datagen` or set BIN). Measured CPU per spot on this Mac with one thread under load and `nice -n 20`:
63 s for an ICM spot (layout runs: 755-779 CPU-s per 12 spots), about 71 s for an FGS spot (plus the 8 s curve),
so about 67 s on average; on E-cores or with heavy contention up to about 100 s.

| mode | workers (threads) | spots / hour | per session |
|---|---|---|---|
| night, 22:00-08:00 | 8 x 1 (of 11 cores; ~9 GB peak) | ~290-430 (100-67 s a spot) | ~2,900-4,300 |
| day, Kevin playing | 4 x 1 (<= 6 threads rule; ~4.5 GB) | ~100-200 (the scheduler's share at nice 20) | ~1,400-2,800 over 14 h |

- **3,000 spots: one night** (worst case one night and a day). **5,000: about two nights** (one night plus a day
  at best). 10,000: three to four nights. All well under a week, so no cloud needed. Mac cost: electricity.
- Unattended and resumable: each worker appends whole lines to its own file and resumes after its last line (spot
  numbers decide the spots, so a restart never repeats or skips one; a half-written last line is dropped); a mode
  keeps its worker count (WORKERS file) so resuming stays consistent; night and day have separate spot numbers and
  files. Stop at any time by killing it (loses only the spots in progress), or `touch mac_data/PAUSE` to pause after the
  current spot.
- Guards in `leafnet_data` (new: memory and disk): waits while memory is under 10 % free (LEAFNET_MIN_FREE_PCT), the
  disk under 25 GB free (LEAFNET_MIN_DISK_GB), swap grew 256 MB in a minute, `theta tune` runs, or PAUSE exists.
  Output is small (~3 KB a spot: 5,000 spots ~ 15 MB).
- Start it from cron or by hand at 22:00 (`mac_data.sh night`; it stops itself at 08:00) and with `day` when wanted.
  Not started by this task (Kevin's call; the machine was at load 25-120 all day).

## Cost of the big run on Runpod (new defaults)

Per pod: 135 minutes booked, about 108 billed (setup and build 4-5 min, 100 min of data, fetch), $1.73 at $0.96/h; two
pods at a time. Pod-hours below count billed time (data hours x 1.08). Wall: two lanes.

| spots | before (550/h) | exact savings only (590/h) | **expected (710/h)** |
|---|---|---|---|
| 3,000 | 5.9 pod-h, $5.65, ~3.3 h | 5.5 pod-h, $5.27, ~3 h | **4.6 pod-h, $4.38, ~2.6 h** |
| 5,000 | 9.8 pod-h, $9.43, ~5.2 h | 9.2 pod-h, $8.78, ~4.9 h | **7.6 pod-h, $7.30, ~4.1 h** |
| 10,000 | 19.6 pod-h, $18.85, ~10 h | 18.3 pod-h, $17.57, ~9.5 h | **15.2 pod-h, $14.60, ~8 h** |

In whole 100-minute pods (expected ~1,180 spots each): 3 pods ~3,500 spots $5.20; 5 pods ~5,900 spots $8.65.
10,000 spots needs the $15 budget raised either way.

## Label check

- Exact changes: leafnet_data's output for FGS spot 3,100,000 is byte-identical (bar the `seconds` field) to pod_d1's
  line, after the spot-sampler move, after the check fix and after the EV reuse; ICM spot 2,000,000 likewise
  (see "Verification" below). The 12 layout-test spots have identical labels in every run and layout. Identical labels
  give the identical net, so the held-out error cannot move; no retraining was needed for these.
- The stopping rule is unchanged, so nothing to retrain for it either. `perturb.sn` (label noise of a given size, for
  a retraining check) is kept for when a looser rule is tried.

## Verification

- leafnet_data (final code) on FGS spot 3,100,000 and ICM spot 2,000,000, one thread: every field but `seconds`
  equal to pod_d1's lines (8 threads, AMD EPYC 7713).
- `cargo test --profile fast-test -p theta-postflop --lib`: 127 passed, 1 ignored.
- data.sh dry run with a stub leafnet_data: worker counts, the calibration phase and its separate files, layout.txt.
- Storage (16-bit against f32) was not measured: f32 doubles a worker's memory to about 2.2 GB, which halves the
  workers on both the Mac and a 64 GB pod, and it changes the labels; `datagen_probe` has `PROBE_STORAGE=1` for it.

## Files

- `probe/`: datagen_probe lines (24 spots; `before_check_fix_*`: 2 spots before the check fix), `analysis.txt`.
- `analyze_probe.sn` (profile and stopping-rule tables), `layout_ab.sh` and `layout/` (thread layout), `perturb.sn`.
- Code: `theta_postflop::realize::{FlopTrace, solve_flop_evs_curve_traced, solve_flop_evs_icm_traced}`,
  `Game::exploitability_fast_evs`; examples `datagen_probe` (new), `leafnet_data` (sampler moved to
  `leafnet_spots::draw`); scripts `results/leafnet_fgs_2026-12-20/{data.sh,big_run.sh}`.
