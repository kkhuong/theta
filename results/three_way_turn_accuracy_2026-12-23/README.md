# 3-way quality-suite spots after the zero-reach fix (2026-12-23): the turn miss is gone

Branch `theta-3way-turn-accuracy-1223`, **base: a branch from `origin/theta-multiway-zero-reach`** (`origin/main` does not
contain it yet: `git merge-base --is-ancestor` failed). So it holds the 3-way zero-reach fix
(results/multiway_zero_reach_2026-12-23).

## Result

`3way_turn_Kh7d2c5s` missed its 0.5 % target at the 600-iteration cap (0.721 %, results/quality_suite_2026-12-22). With
the fix it **reaches 0.485 % at 375 iterations** (suite run, 228 s on this 4-core Linux box) and 0.189 % at 600. The
miss was the old walk's stall, not a lack of iterations. **No code change and no cap raise are needed**; the target is
untouched. Added only `crates/theta-api/examples/three_way_curve.rs` (the curve tool below).

| spot (target) | before (results/quality_suite_2026-12-22, Mac, old walk) | after (this run, Linux x86_64, 4 threads, fixed walk) |
|---|---|---|
| 3way_flop_Kh7d2c (2.0 %) | FAILED (no result recorded) | **1.824 %** at 125 iterations, 2205 s |
| 3way_flop_Th9h8c (2.0 %) | FAILED (no result recorded) | **1.710 %** at 100 iterations, 1106 s |
| 3way_turn_Kh7d2c5s (0.5 %) | 0.721 % at the 600 cap (miss) | **0.485 %** at 375 iterations, 228 s |
| 3way_river_Kh7d2c5s9h (0.3 %) | 0.297 % at 775 iterations | **0.298 %** at 250 iterations, 1.4 s |

Timings are `noisy` (not a benchmark lock run, and this machine is not the Mac). The two flop FAILED rows in the old
README have no recorded cause here; they solve in this environment (3.4 GB peak, within THETA_MEMORY_MB=6144). Raw rows:
`raw/suite_3way_results.jsonl`. The flops stop at the first check below target, so their curve is not recorded; their
iteration counts (125, 100) are within the spot's caps (200).

## Convergence curves (max player's gain, % of the pot; `three_way_curve`, no early stop, check every 25)

Turn (cap 600). `16-bit` is the suite's setting (the API default `compress`), `f32` is `compress=false`:

| iterations | 25 | 50 | 75 | 100 | 125 | 150 | 200 | 250 | 300 | 350 | 375 | 400 | 450 | 500 | 550 | 600 |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 16-bit | 17.63 | 17.09 | 8.40 | 5.10 | 3.45 | 2.62 | 1.60 | 1.01 | 0.701 | 0.537 | **0.485** | 0.429 | 0.338 | 0.276 | 0.226 | 0.189 |
| f32 | 18.68 | 14.08 | 7.98 | 4.47 | 3.00 | 2.23 | 1.34 | 0.905 | 0.648 | 0.489 | **0.447** | 0.414 | 0.359 | 0.299 | 0.252 | 0.223 |

Time: 16-bit 0.64 s per iteration (386 s for 600, 72 MB), f32 0.55 s (330 s, 136 MB). Full tables: `raw/turn_*.txt`.

River (cap 800):

| iterations | 50 | 100 | 150 | 200 | 250 | 300 | 400 |
|---|---|---|---|---|---|---|---|
| 16-bit | 3.42 | 1.15 | 0.714 | 0.466 | **0.298** | 0.204 | 0.119 |
| f32 | 3.07 | 1.01 | 0.763 | 0.428 | 0.273 | 0.181 | 0.098 |

## Cause

The old 3-way walk skipped the traverser's own decisions below any line an opponent had left, freezing their strategy
sums, so the average stalled (the repro river sat at 0.66 % where the fix reaches 0.037 %). The turn tree (b33/b75,
all-in, raises none) is full of such lines (folded opponents), hence the plateau at 0.72 %. Checks on this spot:

- **f32 vs 16-bit**: both converge; 16-bit reads 4-10 % higher between 350 and 400 iterations and lower than f32
  from 425 on (0.189 against 0.223 at 600), so storage is not the cause. Both cross 0.5 % by 375.
- **Which player**: the table is the largest player's gain; per-player gains are not in the API answer, and since the
  maximum falls smoothly 1/iteration-like (no flat stretch after iteration 75), no single stalled player is visible.
- **Discounting**: the default DCFR; curve is monotone after the early plateau (iterations 25-50 at 17 %, the
  first discount transient), nothing to fix.
- **Remaining skip in the walk**: none found; no stall left, the curve keeps falling to 0.189 % at 600.

## Cap proposal

None. The turn's cap of 600 now has 1.6x headroom (0.485 % at 375, 0.19 % at 600), the target stays 0.5 %.

## Reproduce

```
THETA_THREADS=4 THETA_CACHE=off THETA_TUNE=off THETA_MEMORY_MB=6144 \
  cargo run --release -p theta-api --example quality_suite -- run OUT --group 3way
THETA_THREADS=4 THETA_CACHE=off THETA_TUNE=off THETA_MEMORY_MB=6144 \
  cargo run --release -p theta-api --example three_way_curve -- 3way_turn_Kh7d2c5s 600 25 [compress=false]
```

**Metal (Mac, not run here)**: the same with `--features gpu` and `device=gpu` as an extra argument, e.g.
`cargo run --release -p theta-api --features gpu --example three_way_curve -- 3way_turn_Kh7d2c5s 600 25 device=gpu`; the
fixed Metal kernel matches the CPU (results/multiway_zero_reach_2026-12-23), so the curve should agree.

## Runpod

None used ($0).

## Independent review (2026-12-23)

Reviewed at e55fcb5e2 (only what it adds to `theta-multiway-zero-reach`: one example and this folder) by a session that did not write it.

- The example builds without warnings and touches no solver code.
- **Reproduced:** the river curves, 16-bit and f32, are identical to every printed digit at 50 to 400 iterations. The turn curve (16-bit, 400 iterations)
  too: 0.4850 % at 375.
- **Corrected here:** the 16-bit to f32 comparison (4-10 % higher between 350 and 400 iterations, lower from 425 on; it said 8-14 %)
  and the cap's headroom (600 / 375 = 1.6x; it said 2x). The conclusion, no cap raise, stands.
- The two flops (55 minutes) were not solved again. The Metal command above has not been run.

Checks: `check-arch.sh --strict` 0 violations, secret and path scans clean, merges cleanly with main, `theta-zero-reach-cubecl-fix` and
`theta-3way-nodelocks`.
