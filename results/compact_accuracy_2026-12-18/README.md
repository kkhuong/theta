# Compact storage accuracy sweep (2026-12-18, after the spike guard; slot a)

Kevin's follow-up 3 (2026-12-18): compact against f32 (and low_memory) on at least six spots beyond K72r, comparing
range EVs, root strategies and especially the small frequencies, at equal measured exploitability, with the spike
guard on. Item 4 (one full GTO Wizard-exact Ks7d2c flop run in compact) is at the end: **not run** (memory; one
attempt on 2026-12-18 at 10:06 was stopped by the watchdog after 65 s).

## Settings

- **Build**: fast-test build of theta-storage-auto 2f0f965 (the spike guard and storage auto, merged as 4002c5d and
  623318d), `theta-website http` with `THETA_CACHE=off`, every core, under `scripts/bench.sh lock` (04:06-04:31, night
  window), with a no-swap watchdog (`run_sweep.sh`: the server is killed when swap grows by 1 GB while it holds
  512 MB or more, or free + inactive memory falls under 10 %).
- **Storages**: `f32` (DCFR, average strategy; `storage: "f32"`), `low_memory` (DCFR+ last iterate, f32 regrets, no
  sums), `compact` (DCFR+ last iterate, 8-bit river regrets). The spike guard is on for the last two (no solve met a
  spike at a limit: every one stopped at its target).
- **Equal measured exploitability**: every solve stops at its first check at or under the target: **0.3 % of the
  pot** (all six spots) and **0.1 %** (all six again). The exploitability each reached is in the tables (0.20-0.30 %
  and 0.06-0.10 %).
- **Ante structure**: GTO Wizard's MTTGeneral 40.125 library, 8-max, ante 0.125bb from every player, taken from the
  stack (not on top), already in the 6.1bb flop pot (2 x 2.3 + SB 0.5 + 8 x 0.125); postflop no ante is posted.
  The river spot has no ante either (its pot is dead money at the root). Chips: 1bb = 100.
- **Ranges**: the BTN open (2.3bb) and BB call of that library: the flop-root ranges of the six postflop fixtures
  (`fixtures/gtow/postflop_lib_8max_40bb_btn_bb_*.json`) combined so that no board blocks a combo (`ranges.sn` ->
  `ranges_40bb_btn_bb.json`: BTN 676.8 combos, BB 785.7). The river spot has its own polar ranges (`spots.sn`).
- **Spots** (`spots.sn` -> `spots.json`):

| spot | board | pot / behind (bb) | SPR | tree | f32 estimate |
|---|---|---|---|---|---|
| monotone | Qs8s3s (flop) | 6.1 / 37.7 | 6.2 | OOP leads 33 %, IP bets 33 / 75 %; turn 66 %, river 75 % + all-in; raises all-in; no turn / river leads | 722 MB |
| paired | QsQd5c 8h (turn, flop checked through) | 6.1 / 37.7 | 6.2 | turn and river: 33 / 75 % (OOP leads too) and all-in on the river, raises all-in | 29 MB |
| two-tone low connected | 6h5h4c Kd (turn) | 6.1 / 37.7 | 6.2 | as paired | 37 MB |
| wet broadway | QhJhTc 2s (turn) | 6.1 / 37.7 | 6.2 | as paired | 37 MB |
| deep SPR | Ah9d4c 7s (turn), 100bb deep | 6.1 / 97.7 | 16 | as paired | 36 MB |
| river polarised | Ks9d5c2h3s (river) | 20 / 20 | 1 | BB (bluff-catchers: KQ-KT, 99, 55, 22, ...) leads 33 %; BTN (value + missed draws) 75 / 150 % / all-in | 8 MB |

The paired, two-tone and wet-broadway textures were first set as flops (1.2-1.5 GB in f32). With another agent's
2.6 GB `postflop_report` and the editors holding the rest of the 18 GB, the watchdog stopped the first one (the
paired flop in f32: swap 10.1 -> 11.3 GB in its first minute), so they run as turns after a checked flop: the river
still holds nearly all of a turn tree's entries, the part compact stores in 8 bits.

Files: `acc03_solves.tsv` / `acc01_solves.tsv` (each solve: iterations, exploitability, seconds, estimate, range EVs),
`acc03_nodes.tsv` / `acc01_nodes.tsv` (every action frequency at the nodes read), `compare_acc03.md` / `.json` and
`compare_acc01.md` / `.json` (`compare.sn`: per node, per action, per-combo distances, small actions), `runs.log`.
The raw answers with every combo (3 MB a solve) stayed out of the repo; `sweep.sn` makes them again.
Nodes read: the root (OOP), each decision one action below it (`c`: IP after OOP checks; `b201`: IP facing OOP's
33 % lead, ...) and the reply to the most used bet there (`c, b201`: OOP facing IP's 33 % bet). A node reached by
under 2 % of the hands in any of the answers is left out of the maxima below (its strategy hardly matters and is
noisy: the river spot's IP facing a 0.46 % lead).

## Results

Range EVs and the largest strategy differences near the root (`table.sn`); "li" is low_memory; the per-combo
distance is half the L1 distance between two answers' strategies for a hand, averaged over the actor's range (0 the
same, 1 disjoint):

**Target 0.3 % of the pot**

| spot | exploitability % pot f32 / li / compact | max ΔEV vs f32, % pot: li / compact | ΔEV compact vs li, % pot | max Δ action frequency, points: li vs f32 / compact vs f32 / compact vs li | mean per-combo distance (same) |
|---|---|---|---|---|---|
| monotone flop | 0.298 / 0.249 / 0.230 | 0.055 / 0.049 | 0.006 | 7.97 / 8.73 / 1.39 | 0.080 / 0.087 / 0.019 |
| paired turn | 0.257 / 0.260 / 0.202 | 0.020 / 0.011 | 0.009 | 1.43 / 2.26 / 1.81 | 0.032 / 0.044 / 0.031 |
| two-tone low turn | 0.271 / 0.296 / 0.242 | 0.005 / 0.006 | 0.001 | 2.52 / 2.65 / 5.07 | 0.056 / 0.098 / 0.088 |
| wet broadway turn | 0.282 / 0.281 / 0.246 | 0.045 / 0.049 | 0.004 | 6.43 / 7.33 / 0.90 | 0.065 / 0.074 / 0.030 |
| deep SPR turn | 0.275 / 0.136 / 0.296 | 0.004 / 0.004 | 0.000 | 3.06 / 3.34 / 0.89 | 0.082 / 0.058 / 0.067 |
| river polarised | 0.246 / 0.203 / 0.274 | 0.055 / 0.049 | 0.007 | 2.58 / 2.35 / 0.79 | 0.091 / 0.079 / 0.031 |

**Target 0.1 % of the pot**

| spot | exploitability % pot f32 / li / compact | max ΔEV vs f32, % pot: li / compact | ΔEV compact vs li, % pot | max Δ action frequency, points: li vs f32 / compact vs f32 / compact vs li | mean per-combo distance (same) |
|---|---|---|---|---|---|
| monotone flop | 0.083 / 0.082 / 0.091 | 0.007 / 0.007 | 0.000 | 2.37 / 2.42 / 0.05 | 0.025 / 0.025 / 0.004 |
| paired turn | 0.089 / 0.090 / 0.097 | 0.008 / 0.010 | 0.002 | 0.41 / 0.69 / 0.28 | 0.023 / 0.030 / 0.014 |
| two-tone low turn | 0.097 / 0.093 / 0.089 | 0.005 / 0.005 | 0.000 | 1.30 / 1.36 / 0.12 | 0.047 / 0.054 / 0.019 |
| wet broadway turn | 0.087 / 0.091 / 0.095 | 0.012 / 0.013 | 0.001 | 4.38 / 4.86 / 0.54 | 0.046 / 0.050 / 0.017 |
| deep SPR turn | 0.085 / 0.099 / 0.099 | 0.000 / 0.001 | 0.001 | 1.33 / 1.29 / 0.46 | 0.041 / 0.036 / 0.016 |
| river polarised | 0.092 / 0.057 / 0.100 | 0.040 / 0.041 | 0.001 | 1.14 / 1.13 / 0.15 | 0.091 / 0.097 / 0.044 |

**Small frequencies** (actions under 5 % in the f32 answer at the nodes read; f32 / li / compact):

| spot, node, action | at 0.3 % | at 0.1 % |
|---|---|---|
| river polarised: BB leads 33 % (root) | 0.46 / 0.00 / 0.00 | 0.03 / 0.00 / 0.00 |
| river polarised: BTN bets 75 % after BB checks | 3.41 / 0.83 / 1.08 | 1.14 / 0.00 / 0.01 |
| river polarised: BTN calls BB's 33 % lead (`b660`) | 2.52 / 2.80 / 2.86 | 2.58 / 2.80 / 2.86 |
| monotone: BTN checks back the flop | 1.33 / 0.05 / 0.01 | 0.25 / 0.00 / 0.00 |
| monotone: BTN bets 75 % on the flop | 6.61 / 6.37 / 5.01 | 3.64 / 2.70 / 2.70 |
| deep SPR: BB leads 75 % on the turn | 0.44 / 0.00 / 0.11 | 0.10 / 0.01 / 0.01 |
| deep SPR: BTN checks back the turn | 1.52 / 0.01 / 0.39 | 1.07 / 0.05 / 0.20 |
| deep SPR: BTN jams over BB's 33 % / 75 % lead (`b201`, `b458`) | 5.02 / 4.85 / 4.84; 4.35 / 4.60 / 4.45 | 4.86 / 4.82 / 4.83; 4.24 / 4.53 / 4.40 |
| wet broadway: BB leads 75 % on the turn | 0.15 / 0.00 / 0.00 | 0.07 / 0.00 / 0.00 |
| wet broadway: BTN checks back the turn | 2.41 / 2.82 / 2.72 | 3.41 / 4.14 / 3.79 |
| two-tone: BTN jams over BB's 33 % lead (`b201`) | 3.57 / 3.52 / 3.56 | 3.50 / 3.49 / 3.49 |
| paired: BTN folds to BB's 33 % lead / jams over it (`b201`) | 4.84 / 4.83 / 5.10; 2.94 / 3.33 / 3.02 | 4.49 / 4.19 / 4.14; 3.25 / 3.28 / 3.22 |

## What it says

- **Range EVs: compact agrees with f32 to 0.055 % of the pot or better at 0.3 %, 0.041 % at 0.1 %** (at most 0.011bb
  on the 20bb river, 0.003bb on the flops and turns), well inside each solve's exploitability. Compact against
  low_memory (the 8-bit river alone): **0.009 % of the pot at most**.
- **The 8-bit river barely moves the strategies**: compact against low_memory differs by at most 1.8 points near the
  root at 0.3 % (the two-tone turn 5.1) and at most 0.54 points at 0.1 %; per-combo distances 0.004-0.044 at 0.1 %.
  The larger differences against f32 (up to 8.7 points at 0.3 %: the monotone flop's 33 % lead, which is close to
  indifferent; 4.9 at 0.1 %) are there for low_memory too: they are the last iterate's, not the storage's,
  and they shrink as both converge (0.3 % -> 0.1 %: 8.7 -> 2.4 points on the monotone flop).
- **Small frequencies are where the last iterate differs**: actions the averaged f32 answer plays 0.1-3.4 % of the
  time (the river BB's 33 % lead, the BTN's 75 % river bet with few bluffs left, checking back a flop or a turn) are
  0.0-1.1 % in both last-iterate answers. The average carries early iterations' mixes and loses them as it converges
  (the river BTN's 75 % bet: 3.41 % at 0.3 %, 1.14 % at 0.1 %; the last iterates 0.8-1.1 % and 0-0.01 %); the last
  iterate drops an action whose regret is not positive. Small actions both answers keep (3-5 %: the BTN's jams over
  a lead, its folds and calls facing one, checking back) agree within 0.1-0.7 points. For study, an action under
  about 1 % in an f32 answer at 0.3 % is not a reliable "bluff frequency", and a last-iterate answer showing 0 % does
  not contradict it.
- **Time** (fast-test build, a shared machine: only indicative): compact took 2.3-4.2x f32's wall time to the same
  target on the monotone flop (169 vs 73 s at 0.3 %, 276 vs 66 s at 0.1 %): more iterations (433 vs 233, 583 vs 433)
  and dearer ones (8-bit decoding and encoding on the river). The turns and the river take seconds either way.
- No solve here met a spike at a limit (they all stopped at their targets), so the spike guard did nothing in the
  sweep; its own tests are results/spike_guard_2026-12-18.

## Item 4: the full GTO Wizard-exact Ks7d2c flop in compact: not run

The condition (Kevin's): at least 14 GB of free + inactive memory and no other agent's heavy process. Through the
night the machine never got there: 18 GB of RAM, 4.4 GB wired, 5-6 GB in the compressor, swap 8.8-11.3 GB in use,
free + inactive + speculative 4-5.5 GB (04:00-04:30), with another agent's 2.6 GB `postflop_report` running for over
an hour, a 2.9 GB node runtime and the editors. Even with every other program closed the wired memory alone leaves
about 14 GB, so the run needs a quiet machine, not just a quiet night. Ready to run:

- `gtow_request_postflop_solve.json`: the exact request `scripts/compare_gtow.js --flop` builds for
  `fixtures/gtow/postflop_lib_8max_40bb_btn_bb_Ks7d2c.json` (GTO Wizard's flop menus, the saved turn's and river's
  sizes on every runout, raises by level, `allin_commit` 0.65 on the flop and turn, min-raise), captured with a
  stand-in for the CLI, so nothing was solved;
- `fullrun.sh BIN OUT` starts `theta-website http`, solves it in compact (`accuracy` 0.3, `memory_mb` 16500) under the
  watchdog (swap +1 GB, or free + inactive under 10 %: killed), and `fullrun.sn` records iterations, exploitability,
  wall time, the range EVs and BB's root and BTN's c-bet frequencies (`mem.log` has the RSS every 5 s for the peak),
  to compare with GTO Wizard's (BB checks 100 %; BTN b20 57.6 / b33 32.3 / check 9.0 / b55 1.0 / b83 0.2).
  results/speed_pass_2026-12-17/compact/run_gtow_flop.md has the same run through compare_gtow.js.

### Attempt, 2026-12-18 10:06: stopped by the watchdog after 65 s

`fullrun.sh` with a release `theta-website` built from main c96e417, after Kevin closed every desktop program except
VS Code + Claude Code (about 3.2 GB) to free memory. Files: `fullrun_2026-12-18_1006/` (`run.log`, `mem.log`,
`vm_before.txt`, and `estimate.json`, the `estimate_only` answer for `storage` compact and auto a minute earlier).

- Estimate: 13.88 GB in compact (`auto` picks compact too: f32 80.1 GB, 16-bit 42.6 GB), 14,530,320 nodes (suit
  isomorphic), hands 815 / 639, about 51 min (25-76). theta reported 13.72 GB available.
- Machine at the start: swap 3.16 GB in use, free + inactive + speculative 42 % of the 18 GB, 3.9 GB wired.
- The solver's RSS reached 7.5 GB after 12 s; the next sample came 36 s later (the machine stalled), with the RSS down
  to 2.6 GB (macOS compressing it) and swap growing. The watchdog killed the server at 3.16 -> 4.41 GB of swap
  (+1.25 GB, limit +1 GB) and free + inactive at 16 %. Nothing was solved.

Two findings: with an editor and Claude Code open, this Mac gives a solver roughly 7-8 GB before it compresses, far
below the 13.72 GB that theta's macOS `available_memory` (free + file-backed + purgeable pages) reported; and the
compact tree needs to shrink before this run can succeed here. Both are in the arena storage item
(docs/ROADMAP.md, "Next three", item 3): smaller node metadata and per-board tables for compact trees, and an honest
`available_memory` on macOS.
