# Spike guard for the last-iterate modes (2026-12-18, slot a, branch theta-spike-guard)

Kevin's decision (2026-12-18): in the low-memory (last-iterate) modes keep the accuracy checks, detect spikes smartly,
keep going when a limit arrives during a spike, and when that runs out stop, report the result anyway and flag it
clearly as possibly unreliable. Background: `results/speed_pass_2026-12-17/README.md` ("A last iterate can spike").

**Ante structure**: every spot here is postflop with no ante (the pot is dead money at the root).

## What was built

- **theta-postflop `convergence`** (safe code, its own file): `Monitor` classifies each exploitability check as
  `at_target`, `converging`, `plateau` (oscillating) or `spike`; `Guard` is the policy every stop path applies;
  `assess` classifies a whole history (tests, tools).
- **Stop paths** (every loop that stops a postflop solve at a limit):
  - theta-study `spots::run_solver_with`: `postflop_solve` (as an HTTP job too: `theta-website`'s `/api/jobs`
    passes its progress through), the continuation of a Fast solve, and every operation that solves an open spot
    again (`postflop_resolve`, `postflop_lock`, `postflop_trust`, `postflop_exploit`'s level runs, play as model):
    iteration limit and time limit;
  - `Game::solve_with` / `Game::solve_guarded` (theta-postflop's own loop);
  - `multiway::run::run` (`postflop_solve_multiway`, whose `low_memory` is DCFR's last iterate): iteration limit.
  - Not guarded, on purpose: theta-check's harness (it measures convergence itself; its last-iterate switch is a
    research knob with a 3000-iteration cap), `realize` and Play's exact solver (DCFR's average, never a last
    iterate), the exploit fit loop (no exploitability stop).
- **Policy**: on by default when the answer is the last iterate (`low_memory`, `storage: "compact"`, a
  last-iterate-only variant; multiway `low_memory`), off for DCFR's average; `spike_guard: true|false` overrides,
  `spike_grace` sets the grace (default 0.25: a quarter of `max_iterations` more, and a quarter of `time_limit` more,
  from where the limit arrived). When a limit arrives and the latest check is a spike: checks twice as close
  (`check_every` or the adaptive spacing, halved), stop at the first check back in the band of the recent best at
  the limit (at most 2x it, or less than the absolute rise of a spike above it) or at the target; grace out still
  outside the band: stop, flag. (Recovery asks for the best's band, not just "not a spike": the first version
  stopped on a spike's tail that the trend's robust band covered, the trend through the spike's run-up rising: the
  compact toy at cap 150 stopped at 0.72 % with the best at 0.16 %.) Only one extension per run. A solve that
  reaches its target, or meets no spike at its limit, runs exactly as without the guard (same iterations, same
  checks, same bits: `tests/spike_guard.rs` in theta-postflop and theta-api).
- **Result**: `run.checks` (`[{iteration, exploitability_pct}]`) in every solve; `run.spike_guard` (limit,
  at_iteration, spike_pct, best_pct, best_iteration, max_iterations, max_seconds, grace, grace_iterations,
  grace_seconds, ending) when the guard extended a solve; `accuracy_warning` (top level and in `run`: kind `spike`,
  exploitability_pct, best_exploitability_pct, best_iteration, limit, grace_iterations, grace_seconds) when the grace
  ran out; `accuracy.unstable` on mode calls; a line in the text answer (`postflop_solve`, `postflop_resolve`,
  `postflop_lock`); in the job progress the last 100 checks (`checks_total`), `convergence` (the latest state) and
  `spike_guard` while extending. Multiway: `spike_guard` and `accuracy_warning` beside its `convergence` log.
- **App**: an amber **Unstable** pill after the accuracy line and beside Exploitable in the side panel, numbers in
  the tooltip only ("Final 1.24% · Best 0.31% (it 340) · Grace +250 it, 12.3 s"); the progress line adds
  "spike guard to N it" while extending.

## How the detector works, and why

Every quantity is in logs: y = ln(exploitability % of the pot), x = ln(iteration). CFR's error falls roughly as a
power of the iteration count, so its trend is close to a line in log-log, a spike is a multiplicative jump, and the
noise of a check is multiplicative too.

1. **Reference**: the last 8 checks before the latest that were not spikes themselves, from the recent part of the
   solve (iteration at least a quarter of the latest's). Leaving earlier spikes out keeps a spike that lasts several
   checks from becoming its own reference (E3's turn spikes last 3-10 checks at 5-iteration spacing); the horizon
   lets a lasting change of level become the new reference once it fills the recent part of the solve.
2. **Trend**: Theil–Sen line through the reference (median of pairwise slopes, median intercept; Theil 1950, Sen
   1968): up to ~29 % of wild points do not move it.
3. **Spread**: 1.4826 x the median absolute deviation of the reference's residuals from that line (Hampel 1974; the
   factor makes it the standard deviation for normal noise), at least 0.05 (5 %).
4. **Spike** = all three of: (a) robust z-score of the latest's residual over 3.5 (Iglewicz and Hoaglin's modified
   z-score rule, 1993): an outlier of the recent trend; (b) at least 2x the recent best (3x while the reference has
   fewer than 4 checks: the first checks of a solve swing widely); (c) at least max(0.02 % of the pot, half the
   target) above the recent best. A check at or under the target is never a spike.
   (a) alone would flag noise in a smooth descent (its spread is tiny); (b) and (c) are the practical gates: a spike
   at least doubles the distance from equilibrium (the measured spikes are 8-35x), and the oscillation of a plateau
   (turn_srp's last iterate 0.06-0.14 %) is not one. 1.5x was tried first (results below): it also flagged the first
   peaks of plateaus that the 2x gate leaves alone.
5. **Converging or plateau** (reported, not used by the policy): Theil–Sen slope over up to 24 recent non-spike
   checks and the latest at most -0.25 and Kendall's tau at most -0.4: still descending; else plateau. The longer
   window matters late in a solve: 8 evenly spaced checks span a small range of ln(iteration), over which a true
   descent is no bigger than the noise.

**A statistics crate?** Evaluated and not taken. What is needed is a median, a MAD and a Theil–Sen slope over at
most a few dozen points: about 60 lines in `convergence.rs`, tested against hand-computed values. `statrs` 0.19 (MIT,
maintained) has medians but no Theil–Sen or MAD, and its default features bring nalgebra and rand into the engine's
build; `anofox-regression` 0.12 (MIT, one maintainer) has robust regressions inside a regression framework; the
SciRS2 stats crate is part of a large ecosystem. None pays for the dependency (build time, the supply chain, the unsafe
gate's review of what the engine links) against 60 lines. Sources credited in the module header: the estimators are
the published ones, re-implemented; no code was copied (theta's outside-code rule).

## Tests

- `convergence::tests` (theta-postflop, synthetic histories): the estimators against hand-computed values (median,
  Theil–Sen through a line with a wild point, MAD, Kendall's tau); a clean power-law descent (converging, then at the
  target, never a spike); a noisy descent (+-25 % multiplicative noise: no spike, converging); a single spike (that
  check and its decay flagged, the next one back, the spike out of the next reference); an oscillating plateau
  (0.06-0.14 %: plateau, never a spike; all at the target under 0.3 %); early checks (3x needed, the first check never
  a spike); noise near the target (a check at the target is never a spike; 1.9x is not one, 2.1x is; under a deep
  target 2.5x but 0.018 % of the pot is not); a lasting new level becomes the reference; hysteresis on the compact
  toy's real checks; the policy (extension, halved spacing, recovery, grace out and flag, grace 0, the target during
  the extension, a time limit, cancel in a spike); the call settings.
- `tests/convergence_histories.rs` (theta-postflop): the detector on 2,277 real checks of 28 series
  (`tests/data/check_histories.tsv`, extracted by `extract_histories.sn` from results/speed_pass_2026-12-17/compact
  and results/experiments_2026-12-14, E3 repeat 0; target 0.3 %): DCFR's average never spikes; every series but the
  broken 8-bit linear storage has at most 15 % spike checks; the spikes the notes describe are caught at their peaks
  (turn_srp f32 7.5 % at 110 after 0.93 %, 8-bit linear 15 % at 360, E3 turn_srp DCFR+ 16.2 % at 110, ICM turn DCFR+
  8.6 % at 185, DCFR 16.9 % at 100, ...); the polarised river's 1-2 % oscillation reads as a plateau (at least 75 %
  of its checks after iteration 300; 1-2 spikes in 171); and the guard replayed with a cap at every check of every
  last-iterate series (707 capped runs): **27 end mid-spike without the guard, none with it unflagged, 2 flagged**
  (mid-spike: the final check at least 3x the best before it and 0.5 % of the pot above it, a rule independent of
  the detector).
- `tests/spike_guard.rs` (theta-postflop): the toy solved with `Game::solve_guarded` at caps 60-300 in f32 last
  iterate and compact: without the guard caps 180-200 (f32) and 150-170 (compact) end mid-spike; with it none end
  mid-spike unflagged; up to the cap the checks are the unguarded run's; a solve that reaches its target is the same
  bits with the guard on or off.
- `tests/spike_guard.rs` (theta-api): the same through `postflop_solve` (low_memory and compact, caps 60-300): the
  same numbers as the engine test, `run.checks`, `run.spike_guard`, `accuracy_warning`, the text lines, checks 5
  apart past the cap; DCFR's average reports its checks and is unchanged with `spike_guard: true`; the job progress
  carries the checks and the state. `theta_study::spike_guard` tests the JSON and the text.
- Goldens: re-recorded for the new keys only (`run.checks` in every solve, the schema's `spike_guard` /
  `spike_grace`): 12 golden_api cases and golden_cli's `ops_json` and `postflop_solve_json`. A script compared the
  old and new expected JSON key by key: **0 differences outside the new keys** (every number, text and strategy the
  same). `scripts/test-affected.sh`: 826 tests passed (theta-api, theta-check, theta-cli, theta-pio, theta-play,
  theta-postflop, theta-server, theta-study), check-docs, check-arch 0 violations.

## Measurements

**Capped solves** (`caps.sn`, `caps.tsv`, `caps_summary.sn`; fast-test build of the branch, every core, `check_every`
10, accuracy 0.01 % so every solve runs to its cap; mid-spike as above):

| spot | storage | caps | mid-spike without the guard | extended with it | recovered / target / grace out | mid-spike unflagged | flagged | extra iterations (median, max) |
|---|---|---|---|---|---|---|---|---|
| toy (Kh7h2h5d, pot 100, 150 behind) | low_memory | 40-400 by 10 | 3 (180, 190, 200) | 9 | 5 / 0 / 4 | 0 | 4 | 43, 50 |
| toy | compact | 40-400 by 10 | 3 (150, 160, 170) | 5 | 4 / 0 / 1 | 0 | 1 | 30, 40 |
| turn_srp (Kh7d2c5s, pot 1000, 2000 behind) | low_memory | 100-800 by 50 | 0 | 0 | - | 0 | 0 | - |
| turn_srp | compact | 100-800 by 50 | 2 (100, 400) | 3 | 3 / 0 / 0 | 0 | 0 | 10, 60 |

Examples: the toy's f32 last iterate capped at 180 ends at 6.33 % of the pot (best 0.09 %); with the guard it goes on
to 225 and ends at 0.32 %, still above twice the best, so flagged (`accuracy_warning`: final 0.32 %, best 0.094 % at
iteration 150, grace 45 iterations); capped at 210-250 it recovers at 260 (0.19 %). turn_srp compact capped at 400
ends at 1.27 % (best 0.08 %); with the guard at 460, 0.16 %. Every run the guard did not extend is the unguarded run,
check for check.

**Detector settings tried.** A 1.5x relative gate also flagged, under a deep target (0.01 %), the peaks of the 8-bit
block-float format's plateau (results/speed_pass_2026-12-17, 0.18-0.20 % at 250-340 against a best of 0.11 %) and the
8-bit linear format's 0.16 % at 330, and turn_srp's f32 last iterate at 100 (1.69 % after 0.93 %, the run-up of its
7.5 % spike); 2x keeps every spike of the notes and none of those plateau peaks. The recovery rule "not a spike" let the
compact toy capped at 150 stop at 0.72 % (best 0.16 %): the Theil–Sen line through the spike's run-up (0.21 % at 130,
0.37 % at 140) rose, and its robust band covered the tail; recovery now needs the best's band, and a spike lasts
until a check is back in it (hysteresis). On the real histories this changes nothing (the same 707 replays), on the
toy it removes the unflagged stops.

**Cost**: a classification sorts at most a few dozen numbers per check (microseconds) against an exploitability walk
of 2 iterations' work; the guard costs nothing until a limit arrives in a spike, then at most `spike_grace` of the
limit (median 30-43 extra iterations on the toy, 10-60 on turn_srp).
