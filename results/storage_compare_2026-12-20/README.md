# Storage comparison: f32, 16-bit and compact, and a compact with an average (2026-12-20, slot a)

Kevin's overnight job: f32 against 16-bit against compact (8-bit river regrets) on several spots, release builds, the
time and iterations to 0.3 % and 0.1 % of the pot, ms per iteration, peak RSS and the estimate; split compact's slowdown
into (a) more iterations (the last iterate instead of the average) and (b) the cost per iteration (8-bit encode and
decode); then test one idea to make compact cheaper. Branch theta-storage-compare.

**Status: partial.** The quiet, locked run (3 repeats) did not happen: the Mac was busy all night (other agents' solves,
builds and test suites kept the load at 5-60; the benchmark lock was held by another timing run from 03:11), and at
04:00 the coordinator asked to merge with what there is and to move CPU timings to Runpod pods. What is here:

- `raw/first_pass/runs.tsv`: one repeat of the two turns under `scripts/bench.sh lock --quiet` (02:57-03:05, load under
  3 at the start): **the timings to trust**.
- `raw/loaded/runs.tsv`: one repeat of every spot, not under the lock, on the loaded machine (04:00-): **iterations
  are exact** (a solve's iterations do not depend on the load: the turns give the same counts as the quiet pass), **the
  times only indicative** (ms per iteration 1.2-1.6x the quiet pass's on the turns).
- `raw/first_pass/stochastic_probe.tsv`: the probe that found the 16-bit stall (below).

## Results

### Quiet pass (the two turns, one repeat, under the benchmark lock)

`compact_avg` here is the first version (sums rounded to nearest: it stalled, see the prototype section); its fixed
version is in the loaded pass.

| spot | storage | s to 0.3 % | iterations to 0.3 % | s to 0.1 % | iterations to 0.1 % | ms / iteration | peak RSS MB | estimate MB |
|---|---|---|---|---|---|---|---|---|
| turn | f32 | 3.45 | 160 | 9.33 | 430 | 17.6 | 209 | 219 |
| turn | 16bit | 4.83 | 200 | never (0.65 % after 4000) | - | 21.0 | 132 | 132 |
| turn | f32_dcfrp | 6.17 | 170 | 10.95 | 340 | 26.3 | 211 | 219 |
| turn | low_memory | 5.32 | 200 | 10.75 | 430 | 21.1 | 128 | 131 |
| turn | compact | 10.96 | 320 | 21.36 | 620 | 30.2 | 64 | 66 |
| turn | compact_avg (v1) | 6.26 | 170 | never (0.18 % after 4000) | - | 26.3 | 110 | 111 |
| turn_wet | f32 | 0.60 | 150 | 1.37 | 360 | 3.06 | 59 | 70 |
| turn_wet | 16bit | 0.74 | 180 | never (0.30 % after 4000) | - | 3.07 | 49 | 57 |
| turn_wet | f32_dcfrp | 0.70 | 170 | 1.36 | 330 | 3.36 | 58 | 70 |
| turn_wet | low_memory | 0.76 | 190 | 1.41 | 370 | 3.21 | 44 | 57 |
| turn_wet | compact | 0.80 | 160 | 2.06 | 420 | 4.25 | 36 | 47 |
| turn_wet | compact_avg (v1) | 0.76 | 150 | 2.11 | 430 | 4.22 | 42 | 54 |

### Loaded pass (every spot, one repeat; iterations exact, times indicative)

| spot | storage | n | s to 0.3 % | iters 0.3 % | s to 0.1 % | iters 0.1 % | ms / iteration | peak RSS MB | estimate MB |
|---|---|---|---|---|---|---|---|---|---|
| turn | f32 | 1 | 4.54 | 160 | 11.42 | 430 | 21.28 | 211 | 219 |
| turn | 16bit_sr | 1 | 7.65 | 180 | 16.97 | 330 | 42.75 | 130 | 132 |
| turn | f32_dcfrp | 1 | 7.84 | 170 | 16.72 | 340 | 40.10 | 211 | 219 |
| turn | low_memory | 1 | 9.01 | 200 | 16.15 | 430 | 31.43 | 130 | 131 |
| turn | compact | 1 | 14.69 | 320 | 25.43 | 620 | 35.97 | 66 | 66 |
| turn | compact_avg | 1 | 7.53 | 170 | 21.36 | 470 | 39.46 | 108 | 111 |
| turn_wet | f32 | 1 | 0.82 | 150 | 1.78 | 360 | 3.94 | 60 | 70 |
| turn_wet | 16bit_sr | 1 | 1.17 | 160 | 2.20 | 320 | 5.72 | 48 | 57 |
| turn_wet | f32_dcfrp | 1 | 1.27 | 170 | 2.17 | 330 | 5.40 | 60 | 70 |
| turn_wet | low_memory | 1 | 0.91 | 190 | 1.88 | 370 | 4.31 | 46 | 57 |
| turn_wet | compact | 1 | 1.05 | 160 | 2.45 | 420 | 5.03 | 38 | 47 |
| turn_wet | compact_avg | 1 | 1.21 | 150 | 2.66 | 370 | 6.24 | 44 | 54 |
| flop_small | 16bit_sr | 1 | 109.81 | 210 | 388.97 | 750 | 432.94 | 1310 | 1362 |
| flop_small | f32_dcfrp | 1 | 142.32 | 310 | 294.39 | 660 | 368.59 | 2485 | 2593 |
| flop_small | low_memory | 1 | 173.05 | 300 | 710.21 | 1270 | 474.96 | 1347 | 1362 |

The flops ran last, on a machine at load 25-60 (other agents' solves and builds; a `flop_small` solve got about 2 of
the 11 cores): compact, compact_avg and f32 on `flop_small` and all of `flop_mono` were still running or
queued when this was merged (to come: Runpod, below). Note `flop_small` is small only in compact: 2.6 GB in f32.


## The split: why compact is slower

Ratios against f32 from the quiet pass (the iterations are the same in both passes):

| spot | target | time compact / f32 | iterations low_memory / f32 (last iterate) | iterations compact / low_memory (8-bit) | ms per iteration compact / f32 | of which low_memory / f32 (DCFR+ kernel) | of which compact / low_memory (encode, decode) |
|---|---|---|---|---|---|---|---|
| turn | 0.3 % | 3.18 | 1.25 | 1.60 | 1.72 | 1.20 | 1.44 |
| turn | 0.1 % | 2.29 | 1.00 | 1.44 | 1.72 | 1.20 | 1.44 |
| turn_wet | 0.3 % | 1.34 | 1.27 | 0.84 | 1.39 | 1.05 | 1.32 |
| turn_wet | 0.1 % | 1.50 | 1.03 | 1.14 | 1.39 | 1.05 | 1.32 |

- **(a) The last iterate itself costs little at 0.1 %**: low_memory (DCFR+ last iterate, f32) needs as many iterations
  as f32 (430 / 430, 370 / 360); at 0.3 % it needs 25 % more. DCFR+ *with* its average (`f32_dcfrp`) needs the fewest
  at 0.1 % (340, 330), but its kernel is slower per iteration (the generic variants walk, not f32's dedicated DCFR
  walk), so it is no faster than f32.
- **The 8-bit river costs iterations of its own**: compact needs 1.44x low_memory's iterations on `turn` (620 vs 430)
  and 1.14x on `turn_wet`. That is the rounding noise of the 8-bit regrets, not the last iterate.
- **(b) Each iteration costs 1.4-1.7x f32's**: 1.05-1.20x is the DCFR+ kernel path that low_memory shares (the generic
  `variants::walk_k` against f32's `fast::walk`), 1.32-1.44x the 8-bit decode and encode on the river.
- So on these turns compact's 1.5-2.3x (to 0.1 %) is about half more iterations from the 8-bit rounding and half
  dearer iterations; the last-iterate-vs-average part, which the prototype targets, is the smallest share at 0.1 %.
- **On the flop it is the other way round**: on `flop_small` the last iterate (low_memory) needs **1270** iterations to
  0.1 % against 660 for DCFR+ with its average and 750 for 16-bit (stochastic sums); to 0.3 % 300 against 310 / 210.
  So on flops (a) is the larger share, as results/compact_accuracy_2026-12-18 saw, and an average is worth up to
  1.9x fewer iterations there. f32's and compact's flop runs were not done at merge time.
  (results/compact_accuracy_2026-12-18's flop numbers, fast-test on a busy machine, pointed the other way; the flops
  here are in the loaded pass.)

## Finding on the way: the default 16-bit storage cannot reach 0.1 %

`storage: "16bit"` (and `auto` when f32 does not fit) rounds its u16 strategy sums to nearest. A hand whose sums are
small against the decision's largest entry stops learning (its increments round away), and the average stalls: 0.65 %
of the pot on `turn` and 0.30 % on `turn_wet` after 4000 iterations (`raw/first_pass/runs.tsv`). With the sums rounded
stochastically (`THETA_STOCHASTIC_ROUNDING=strategy`, an existing switch) it reaches 0.1 % in **fewer** iterations than
f32 (330 vs 430 on `turn`, 320 vs 360 on `turn_wet`; 750 on `flop_small`), at 4 bytes per entry against f32's 8
(`raw/first_pass/stochastic_probe.tsv`, `raw/loaded/runs.tsv`). Regrets rounded stochastically too
(`THETA_STOCHASTIC_ROUNDING=1`) gave 320 iterations on `turn`, no better. **Not changed here** (a default change is
Kevin's call): making `strategy` the 16-bit default is a one-line change in theta-postflop `tree.rs` (`stochastic_mode`).

## What the prototype buys (iterations exact; times from the loaded pass)

| spot | compact: iterations 0.3 % / 0.1 % | compact_avg: iterations 0.3 % / 0.1 % | s to 0.1 % compact / compact_avg | ms / iteration compact / compact_avg | estimate MB compact / compact_avg / 16bit |
|---|---|---|---|---|---|
| turn | 320 / 620 | 170 / 470 | 25.4 / 21.4 | 36.0 / 39.5 | 66 / 111 / 132 |
| turn_wet | 160 / 420 | 150 / 370 | 2.45 / 2.66 | 5.03 / 6.24 | 47 / 54 / 57 |

The average halves the iterations to 0.3 % on `turn` and saves 12-24 % of them to 0.1 %, but each iteration costs
10-25 % more (the u16 sums decoded and encoded beside the 8-bit regrets) and the memory is 1.15-1.7x compact's: on
these turns it lands at 85-95 % of the 16-bit storage's estimate, which (with stochastic sums) needs fewer iterations
still and is cheaper per iteration than compact. On a flop, where the river holds nearly all entries, the sums add
2 bytes to each 1-byte river entry: about 3x compact's rows, three quarters of 16-bit's.

## Recommendation

1. **Make stochastic rounding of the sums the default of the 16-bit storage** (Kevin's call; one line). Today the
   16-bit storage, which `auto` picks whenever f32 does not fit, cannot reach 0.1 % of the pot; with it, it reaches
   0.1 % in fewer iterations than f32 at half the memory.
2. **compact_avg: not on turns; undecided on flops.** On the turns it makes compact faster to 0.3 % but barely to
   0.1 %, and gives up most of compact's memory saving (compact's only reason to exist: trees that fit nowhere else).
   On the flop the average is worth up to 1.9x fewer iterations (low_memory 1270 vs DCFR+ with average 660), so there it
   may pay, at about 3 bytes per river entry instead of 1 (three quarters of 16-bit's 4). It stays an opt-in prototype
   (`storage: "compact_avg"`, never picked by auto) until both flops are measured in compact and compact_avg; if it
   does not beat compact's time by more than its memory costs, remove it.
3. **To make compact cheaper, work on its cost per iteration**, which is half of its slowdown and the part the 8-bit
   format does not force: the last-iterate modes run the generic `variants::walk_k` (1.05-1.2x f32's dedicated walk
   per iteration, on low_memory too) and the river's decode and encode (1.3-1.45x on top). A dedicated DCFR+ walk and a
   fused decode-update-encode per river row are the next things to try; the iterations the 8-bit rounding adds
   (1.14-1.44x) are the accuracy question of the 8-bit format itself.
4. Still to measure, on a Runpod CPU pod (quiet, parallel): three repeats of everything, and both flops in every storage.
   Not run tonight: the pods build the public mirror, which does not have this branch (a ship is Kevin's call).

## Settings

- **Build**: release (`cargo build --release -p theta-cli --bin theta`, fat LTO) of this branch: main 356dbde plus
  `run.check_times` (per check: iterations, ms since the start, ms spent iterating; so one solve gives the time to both
  targets) and the `compact_avg` prototype (opt-in; the other storages run exactly as on main). CPU, 11 threads,
  `THETA_CACHE=off`, `THETA_TUNE=off`, `THETA_DEVICE=cpu`, a no-swap watchdog (`run_one.sh`).
- **Requests** (`req.sn`): `postflop_solve` with `accuracy` 0.1 (the solve stops at the first check at or under 0.1 % of
  the pot), `check_every` 10 (so the iterations to a target are known to 10), `max_iterations` 2500 (the first pass
  4000; plain `16bit` 1000, see below), `memory_mb` 12000 (never decides). The time to 0.3 % is the same solve's first
  check at or under 0.3 %. "s to target" is the solve's wall time to that check (the checks' exploitability walks
  included); ms per iteration is the iterating time alone (`run.iterate_ms` / iterations).
- **Storages**: `f32` (DCFR, average strategy; Theta's default), `16bit` (postflop-solver's i16 regrets and u16 sums,
  DCFR's average; sums rounded to nearest, the default), `16bit_sr` (the same with `THETA_STOCHASTIC_ROUNDING=strategy`:
  the sums rounded stochastically), `f32_dcfrp` (`cfr_variant` dcfr+ with f32 sums: DCFR+ with its average),
  `low_memory` (DCFR+ last iterate, f32 regrets, no sums), `compact` (DCFR+ last iterate, 8-bit river regrets, f32
  before the river, no sums; levers off: every tree here fits without them), `compact_avg` (this branch's prototype:
  compact plus sums, below).
- **Ante structure**: all four spots come from GTO Wizard's MTTGeneral 40.125 library, 8-max, BTN opens 2.3bb, BB calls;
  ante 0.125bb from every player, taken from the stack, already in the pot. The solves are postflop roots: no ante is
  posted, the pot is dead money at the root. 1bb = 100 chips.
- **Spots** (`spots.json`, from results/compact_river_2026-12-19 and results/compact_accuracy_2026-12-18):

| spot | board | pot / behind (chips) | tree |
|---|---|---|---|
| `turn` | Ks7d2c 4h (turn root) | 850 / 3650 | GTO Wizard's turn menus (IP 7 bet sizes, OOP 3; raises by level), river 20 % / 50.59 % + all-in, cap 4, all-in at 65 % committed |
| `turn_wet` | QhJhTc 2s (turn, flop checked through) | 610 / 3770 | 33 / 75 % (OOP leads too), river 75 % + all-in, raises all-in, cap 3 |
| `flop_small` | Ks7d2c | 610 / 3770 | one size per street (32.79 % flop, 50 % turn and river), raises all-in, cap 4, all-in at 65 % committed |
| `flop_mono` | Qs8s3s | 610 / 3770 | OOP leads 33 %, IP bets 33 / 75 %; turn 66 %, river 75 % + all-in; raises all-in; no turn / river leads |

## The prototype: `storage: "compact_avg"`

Compact keeps no strategy sums, so its answer is the last iterate of DCFR+. The prototype keeps a u16 strategy sum
beside every 8-bit river entry (2 bytes per entry, plus the row's f32 scale in two tail words, so the compact body's
size stays 48 bytes) and f32 sums before the river, and runs DCFR+ with its average (quartic weights, as `cfr_variant`
dcfr+ with sums). Opt-in only (`storage: "compact_avg"`; `auto` never picks it), CPU only, levers off, not with
`low_memory`. Safety: the reference is f32 DCFR+ with f32 sums (`f32_dcfrp`); test
`compact_sums_follow_f32_average` (theta-postflop `fast.rs`) checks every row gets its sums, the readers show the
average (root strategy within 0.1 of f32's), the exploitability within 1.5x of the f32 reference after 200 turn
iterations (1.085 vs 1.115 chips of a 1000 pot), the same bits on 1 and 11 threads, the f64 reader agrees, and that
asking for the last iterate again drops the sums. Code: `tree::Packed::{has_sums8, alloc_sums8}` and its
`store_strat` / `load_strat`, `Game::enable_compact_sums`, theta-study `spots.rs` (`compact_avg`).

The first version rounded the sums to nearest, as the 16-bit storage does by default, and stalled at 0.18 % of the pot
on `turn` after 4000 iterations; with the sums rounded stochastically (always, for 8-bit bodies) it reaches 0.1 %.

## Files

`spots.json`, `req.sn` (the request per storage), `run_one.sh` (one solve under `/usr/bin/time -l` and the watchdog;
one TSV line via `parse.sn`), `matrix.sh` (spots x storages x repeats, rotating order), `table.sn` (the tables),
`raw/` (runs.tsv per pass, the slim answers of the loaded pass).
