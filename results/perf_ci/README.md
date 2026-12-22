# CI speed check: baseline and noise (2026-12-20)

`baseline.json` is the baseline of the CI speed-regression check (`.github/workflows/perf.yml`, docs/PLATFORMS.md
"Speed regressions in CI"): for each runner type and processor model, each case's normalised time (median wall time
over rounds / the calibration `scripts/perf_calib.rs` timed around the same round) and its tolerance. Written by
`scripts/perf_ci.py rebaseline`, committed by hand. Cases, settings and ante structure: `scripts/bench.sh list`
(postflop cases no ante; preflop cases BB ante 1bb posted first, from the stack). Builds: release with thin LTO,
rustc 1.100.1, as in perf.yml.

## Where it came from

Three runs of the same commit (theta mirror 54f4d48, monorepo 3bd9d8e), five timed rounds each (perf.yml now runs
seven): runs 50610652605, 50611983390, 50615828354 on github.com/kkhuong/theta (branches perf/perf-ci1..3).
Jobs took 5-6 minutes each with a cold cache (build 2.5-3 min, timing about 2 min); the whole run of four jobs is
about 22 runner-minutes. All runners have 4 vCPUs except macos-15 (3).

Processors seen, one per job (runners of one label are not alike):

| runner | run 1 | run 2 | run 3 |
|---|---|---|---|
| linux-x86_64 (ubuntu-24.04) | AMD EPYC 9V74 | Intel Xeon Platinum 8370C | Intel Xeon 6975P-C |
| linux-aarch64 (ubuntu-24.04-arm) | Neoverse-N2 | Neoverse-N2 | Neoverse-V3 |
| windows-msvc (windows-2025) | AMD EPYC 9V45 | AMD EPYC 9V74 | Intel Xeon 6973P-C |
| macos-arm64 (macos-15) | Apple M1 (Virtual) | Apple M1 (Virtual) | Apple M1 (Virtual) |

## Noise

Range between the three runs (max - min over median), raw wall time and normalised time, per case:

| case | x86_64 raw | x86_64 norm | Windows raw | Windows norm | aarch64 raw | aarch64 norm | macOS raw | macOS norm |
|---|---|---|---|---|---|---|---|---|
| turn | 55 % | 15 % | 57 % | 24 % | 19 % | 17 % | 33 % | 42 % |
| river2k | 40 % | 5 % | 52 % | 5 % | 14 % | 14 % | 27 % | 15 % |
| save | 48 % | 10 % | 50 % | 16 % | 24 % | 21 % | 83 % | 87 % |
| treebuild | 27 % | 21 % | 45 % | 4 % | 18 % | 18 % | 17 % | 21 % |
| play_turn | 49 % | 12 % | 55 % | 20 % | 21 % | 20 % | 25 % | 38 % |
| fgs_ft9_1 | 53 % | 16 % | 58 % | 23 % | 37 % | 36 % | 46 % | 29 % |
| fgs_ft6_2 | 50 % | 12 % | 54 % | 19 % | 39 % | 38 % | 42 % | 28 % |
| mtt1000 | 60 % | 18 % | 46 % | 9 % | 18 % | 16 % | 40 % | 15 % |
| nash6 | 49 % | 13 % | 48 % | 12 % | 35 % | 33 % | 28 % | 13 % |
| mc6_det | 31 % | 17 % | 57 % | 12 % | 27 % | 27 % | 21 % | 16 % |

- **Across processors** (x86_64 and Windows: a different processor in every run) the calibration takes the range
  from 27-60 % down to 4-24 %. Not enough for a 15 % bar, so the baseline is kept per processor model and a run
  on a processor without an entry only informs.
- **Same processor:** aarch64's two Neoverse-N2 runs agree within 1-3 % on every case (normalised); the third run's
  Neoverse-V3 is much faster at Theta's work but not at the calibration (another microarchitecture), which is all of
  aarch64's range above.
- **macOS** (always the same virtual M1, 3 vCPUs) is the noisy one: single rounds stall (turn 1.81 s then 0.91 s in
  one run), and whole runs move by up to 40 % (save 87 %). The median of rounds and the round spread without the
  fastest and slowest round absorb the stalls; the run-to-run part sets macOS's tolerances to 19-40 %.
- Timer resolution: GNU and BSD `time` print 10 ms, about 10 % of river2k (0.1 s); its tolerance is at least two
  ticks (0.02 s / wall: 17-22 %).

## Thresholds chosen

- Tolerance per case: 15 %, or 1.5 x the range between the baseline's runs, or half the median round spread, or two
  timer ticks, whichever is largest, capped at 40 %. As written: 15 % for nearly every case on Linux and Windows
  (river2k 17-22 %, a few Xeon 6973P-C Windows cases 15.5-20 %); macOS 19-40 %.
- `REGRESSION` (a warning annotation) only when this run and main's previous run on the same runner type are both
  past the tolerance, each against the baseline of its own processor; one run past it is a notice; a case whose
  middle rounds spread more than 30 % is not escalated. Nothing fails the build.
- Entries from a single run (most of x86_64's and Windows's) are the weakest: rebaseline after a few main runs
  (`perf_ci.py rebaseline` over the downloaded `perf-*` artifacts, or the perf.yml `rebaseline` input) to add runs
  and new processors.

## Update 2026-12-20 (evening): 7 runs folded in

`baseline.json` rebuilt from the three runs above, the verification run 50617330850 (perf/perf-ci4) and main's first
three runs after the merge (50648785894, 50660126836, 50676837472; seven timed rounds each), all green with no case
past its tolerance. 12 processor entries now (two new: AMD EPYC 7763 and EPYC 9V45 on linux-x86_64, Intel Xeon
Platinum 8573C on Windows). Range between runs on the **same processor** (normalised, entries with 2-4 runs):

| runner / processor | runs | range per case |
|---|---|---|
| linux-aarch64 Neoverse-N2 | 4 | 1-11 % (fgs_ft6_2 11, nash6 9, the rest 1-6) |
| linux-aarch64 Neoverse-V3 | 3 | 1-5 % |
| linux-x86_64 EPYC 9V45 | 2 | 1-4 % |
| linux-x86_64 Xeon Platinum 8370C | 2 | 0-3 % |
| windows-msvc EPYC 9V45 | 2 | 2-14 % (nash6 14, fgs_ft6_2 11) |
| windows-msvc EPYC 9V74 | 2 | 0-7 % |
| windows-msvc Xeon Platinum 8573C | 2 | 0-5 % |
| macos-arm64 M1 (Virtual) | 7 | 21-82 % (save 82, turn 54, play_turn 40) |

So on Linux and Windows a 15 % bar on the same processor is about 3x the usual noise; macOS's tolerances are now
31-40 % (40 % for eight of the ten cases): on macOS the check catches only large slowdowns (about 40 % or more).
