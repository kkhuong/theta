# Data tooling readiness audit (2026-12-23)

Branch `theta-datagen-audit` (from `origin/theta-datagen-fleet`), fleet page on `theta-datagen-audit-fleetpage` and
`theta-fleet-schedule`. Nothing was collected, launched, spent or uploaded.

## Verdict: NOT READY to collect data. Ready to start the pilot after the pilot tooling below is built.

The machinery (draws, solver wrapper, records, validator, worker, resume, upload, pod launch with cost caps) is in good
shape and tested. What is not ready is the *content* the owner decided today: the draw cannot yet make a stage, a
live/online split, table formats with empty seats, real ladders, field-stack shapes, a chip-EV mix, invented spots or
bounties. Mixes 3 and 4 (the only int-v2 mixes) are still 3-9 players, final table 40 / bubble 35 / satellite 17 /
winner-take-all 8 %, no ante type, no ladder. Collecting them would be the re-collection the owner wants to avoid.

**Blockers, in order**
1. The zero-reach fix is on neither `origin/main` nor this branch (it sits on `origin/theta-zero-reach-fix`, 8 commits
   past main; this branch forked from main 443 commits ago). The design says no data before it lands.
2. The draw ("int-v3") for the decided design does not exist (item 4).
3. The pilot tooling (stage curve, ladder comparison, coverage audit, 0.5/0.3/0.05 % comparison on the new draw) does
   not exist (item 9).
4. Pre-flight gate (`datagen/preflight.json`): 14 items still `open`, incl. `pilot`; workers on open mixes refuse
   to start until they pass (correct behaviour).

## Audit table

| # | Area | Verdict | Evidence | Fix size |
|---|---|---|---|---|
| 1 | Build and tests | ready; clippy gap | `cargo test --profile fast-test -p theta-api --test datagen` builds; 40 tests pass, 1 ignored (`record_size_breakdown`), 0 failed in 451 s on this 4-core box; the 3 real-solve tests (`a_record_is_solved_again...`, `a_noisy_icm_record...`, `datagen_ci_solves_one_spot...`) are the slow ones (several minutes each). Details below. | none |
| 2 | Solver | gap | Branch is **not** on the zero-reach-fixed walk (neither main nor `theta-zero-reach-fix` is an ancestor). Mixes 3/4: `accuracy_target_pct` 0.5, `solve.max_iterations` 400, `retry_max_iterations` 1500, stored per mix and per record (`inputs.solver`). Mixes 1/2: 2 %, 60 / 300. `theta datagen pilot-targets --targets 0.5 0.3 --reference 0.05` takes any list, so 0.5 % vs 0.3 % vs 0.05 % is possible (`pilot.rs:39`). Open item `leafnet-open-issues`: ICM stop rule uses the mean swing. | merge zero-reach fix: small (8 commits); re-run fixture and goldens: medium |
| 3 | Records | gap | Present: board, bet menu (`inputs.tree`), ante as free text (`inputs.ante`), stacks of the pot players and the others (`payoff.stacks_bb`), ladder values (`payoff.ladder`), `players_left`, chip EV (`outputs.players[].chip_ev`), per-action EVs and strategies (`outputs.root`, OOP root and IP replies), exploitability reached, iterations, converged/retried/stalled, draw version (`inputs.draw.version`), mix sha256, code git. **Missing:** stage; share of the field left; recipe version beyond the mix id; ante *type and size* as fields; table format (max seats) and seats taken; ladder id / source; ICM model (Malmuth-Harville vs MTT/DE-ICM); field size and places paid; bounty kind (a `bounties` list exists, no kind). All can live in `inputs` once the draw makes them. | medium (record schema v2 + redraw check + tests) |
| 4 | Draws vs decisions | see next table | `draw.rs` `TournamentV1`: players 3-9, four kinds, log-normal others, `top_weights` payouts | needs code |
| 5 | Correctness checks | ready | Validator: zero-sum / EV bounds / invariants (`record.rs`, test `refuses_non_finite_values_and_broken_invariants`), duplicates (`the_validate_command_counts_refusals_and_duplicates`), seeds reproducible (integer draw, `the_draw_is_byte_identical_to_the_fixture`; x86 half still `pending-ci` in the gate), re-solve check on a sample per device (`check.rs`, `the_resolve_check_validates...`), crash resume and half-written line (`the_worker_resumes_a_partial_shard_and_drops_a_half_written_line`), partial shard closed and uploaded at stop, failed upload kept in `ready/`. Gap: the re-solve sample is 1 % by shard, not stratified by stage (stage does not exist yet). | none now |
| 6 | Fleet operations | ready after fixes | `runpod.sh`: budget (`THETA_GPU_BUDGET` $30, counted on the account balance), cost shown before launch, `--minutes` 10-180, hard stop at minutes + 30 (`timeout`, `terminateOnExit`, Runpod `stopAt`, local watchdog), terminate refuses without the results copy, ledger row per session. Preflight gate refuses bad configs. Dataset layout is versioned by mix (`mix-M`) with the mix sha256 in shard headers. **Gaps fixed here:** no low-memory guard, worker not told to stop before the hard stop (open shard could be lost), no private-repo check, spend not in the status files. **Still open:** per-run cap exists but no *data-fleet total* cap across several pods other than the account budget; upload resumes at shard level (a failed shard stays in `ready/`), not inside a shard (shards are ~400 MB, LFS multipart); recipe version is the mix id + sha, not a separate string in shard names. | small |
| 7 | Secrets | ready | `scripts/secret-scan.sh origin/main..HEAD`: clean (exit 0). `path-scan.sh` has no commit range for that argument form (printed "no commit origin/main..HEAD"); no new paths added by this audit. HF token: env only, `curl -q --config -` on stdin, `Debug` redacted, errors redacted, never sent to LFS storage URLs (`hub.rs`, test `the_uploader_speaks_the_hub_api_and_sends_the_token_only_to_the_hub`). Runpod key: read from `~/.runpod/key`, passed to curl through a file descriptor; never reaches a pod (pod env only has the secret placeholder `{{ RUNPOD_SECRET_... }}`). `deploy_space.sh` refuses token-like strings. Note: the HF token is in the environment of everything the pod script starts (cargo build included); acceptable, scoped fine-grained token. | none |
| 8 | Fleet page | ready after fix | Data fleet reports through the dataset's `status/*.json` (records done, rate, ETA, skipped by reason, errors, stale, pending shards, device by region), read by `fleet.js`. **Missing was cost.** Fixed: status files carry `usd_per_hour` and `cost_usd_run`; the page shows spend per worker and mix, $ per 1,000 records, total and burn per hour; deployed. Not on the page yet: failures per pod from Runpod itself (a pod that never starts writes no status file), the account balance, a stage-coverage chart. For a phone: the page is one self-contained `index.html` and signs in with Hugging Face (private dataset); no push alert when workers go stale (the schedule panel needs a task that checks and sends one). | small each |
| 9 | Pilot readiness | gap | Exists: `pilot-targets` (accuracy sweep on the mix's own draw), `pilot_e2e.sh` (1,000 spots end to end, validate, resolve-check, Parquet, small net). Missing: stage tagging and per-stage counts, ICM pressure by stage (risk premium curve), ladder comparison (standard fitted ladder vs 3-5 real ladders), coverage audit (stages, depths, who covers whom, SPR, textures), each spot solved twice with both labels compared per stage, the 0.5 / 0.3 / 0.05 % comparison on the new draw. | large (about 2-3 days) |

### Item 4: what the draw can express

| Decision (owner, 2026-12-23) | Status |
|---|---|
| Stage shares (early 15, middle 12, approaching money 10, bubble 10, just in money 12, deep 12, 3-2 tables 12, final table 14, heads-up 3 %) | needs code: no stage or field-share draw; players left is 3-9 only |
| Live / online split, half and half | needs code (no format dimension) |
| Live: BB ante 1 bb, 9/8/6-max 50/30/20 %, full 60, one empty 20, two+ empty 20 | needs code (ante is free text; no table format / seats) |
| Online: all-player antes ACR-style, values from structure sheets | needs data (ACR ante share of BB and ladders from real sheets; the field_stacks data shows a median ante of 0.125 bb for online, but the owner said read the structure sheets) and needs code |
| Online formats 9-max 5, 8-max 55, 6-max 40 %; full 50, one empty 25, two+ 25 % | needs code |
| Real payout ladders only | needs data (real ladders from ACR sheets / Hendon Mob; `theta-payout` has a fitted standard ladder, not stored per record) and code (ladder source in the record) |
| Field-stack shapes from `field_stacks.json` | needs code (draw currently log-normal around 8-60 bb); data exists on `theta-fleet-schedule`, thin for 20 % to final table (3-5 tournaments) |
| Chip EV mix 10-15 % | supported in kind (mixes 1 and 3 are chip mixes) but needs the new draw to share the stages; a mix is one recipe, so the 10-15 % is a separate mix with its own target |
| Invented spots mix ~10 % | needs code (a draw with deliberately off-shape stacks, flat / top-heavy ladders, 3-4 handed) |
| 3- to 9-handed tables later | needs code (3-handed is a 3-player solve; gate item `multiway-algorithm` passed for DCFR f32) |
| Bounty mixes later: fixed, mystery, PKO, ACR Mystery PKO | needs code (the `bounties` list exists; no kind, no remaining-envelope table, no head growth); needs data (published bounty tables) |
| New mixes as "proposed" | `mixes.json` supports `status: proposed`, but a mix's sha256 covers its recipe and the draw must exist, so none was added |

## What I fixed (commits)

On `theta-datagen-audit`:
- `theta: datagen status files carry the pod's price and run cost ...` (`worker.rs`: `usd_per_hour`, `cost_usd_run`,
  strict parser, unit test `spend_tests`; `runpod.sh` passes the pod's price as `THETA_DATAGEN_USD_PER_HOUR`).
- `theta: data pod guards ...` (`datagen_pod.sh`: low-memory stop with exit 10, `--stop-at` three minutes before the
  pod's minutes end so the shard is closed and uploaded, private-dataset check; tests `test_pod_guards.sh`,
  `test_pod_private.mjs`, mock extended in `test_pod_check.sn`; the snake test could not be run here, no snake).

On `theta-datagen-audit-fleetpage`, merged (fast-forward) into `theta-fleet-schedule` and deployed:
- `theta: fleet page shows data-run spend ...` (`fleet.js`, `app.js`, tests in `test_fleet_space.mjs`; both fleet-page
  test files pass). Deployed with `deploy_space.sh --yes`; the live `index.html` contains the new Spend and "$ / 1,000"
  columns, and no token.

Not changed on purpose: label recipes, accuracy targets, mix shares, defaults, goldens.

## Test and clippy results

- `cargo test --profile fast-test -p theta-api --test datagen`: 40 passed, 0 failed, 1 ignored, 451 s (4 cores). Run on
  the branch before the two script commits; the Rust change (`spend_tests`) passes on its own
  (`cargo test --profile fast-test -p theta-api --lib spend_tests`: 1 passed).
- Shell and node tests: `bash scripts/datagen/test_pod_guards.sh` ALL PASS; `node scripts/datagen/test_pod_private.mjs` ok;
  on the fleet-page branch `node scripts/datagen/test_fleet_space.mjs` (7 passed) and `test_schedule.mjs` pass.
  (The brief names `theta/datagen/space/test_*.mjs`; the files are in `theta/scripts/datagen/`.)
  `test_pod_check.sn` and the other `.sn` tests could not run: no `snake` here.
- Clippy (`cargo clippy --profile fast-test -p theta-api --tests --examples`): **not clean**. About 15 style warnings in
  datagen code and examples (`is_multiple_of` in `arrays.rs`, too many arguments in `check.rs:71` and `cli.rs:177`,
  needless casts in `inputs.rs:162` and `tests/datagen.rs`, items after the test module in `hub.rs:509`, loop-index lints in
  `check.rs:43` and the leafnet eval examples, a complex type in `datagen_probe.rs:157`), none from this audit's code, and
  419 warnings in the crate overall. Not fixed: a lint sweep touching the validator is not "clearly small"; size: small.
- `scripts/secret-scan.sh origin/main..HEAD`: exit 0. `scripts/path-scan.sh` takes a different argument form.

## What remains (ranked)

1. Land the zero-reach fix on main and rebase this branch (small, then re-run fixture and goldens).
2. Write the int-v3 draw: stage and field share (continuous, log-uniform inside a phase), live/online, table format and
   seats, ante type and size, ladder from a real-ladder table, field stacks from `field_stacks.json`, chip / invented
   variants, ICM model tag; record fields for all of it; redraw check and fixture (large, about 3 days).
3. Collect real data the draw needs: ACR ante shares and ladders from structure sheets, 3-5 real ladders at 1,000-2,000
   entries, bounty tables (owner / public pages). Cannot be done by an agent without the sheets.
4. Pilot tooling: per-stage ICM pressure curve, ladder comparison, coverage audit, 0.5 / 0.3 / 0.05 % comparison
   per stage (medium to large).
5. Close the open pre-flight items (CPU-only mixes can mark the GPU items `not applicable` with the owner's say-so).
6. Fleet page: stale-worker push alert, Runpod pod failures and balance (small).
7. Total data-fleet spend cap across pods and an in-shard upload resume (small to medium; shards are small enough that
   shard-level resume is acceptable at first).

## Exact steps to start the pilot (once items 1-4 are done)

1. `git merge origin/theta-zero-reach-fix` (or main once it lands); `cargo test --profile fast-test -p theta-api --test datagen`.
2. `theta datagen preflight`: everything but `pilot` must PASS.
3. Local accuracy sweep (free): `theta datagen pilot-targets --mix <new mix> --count 300 --targets 0.5 0.3 --reference 0.05 --max-iterations 5000 --device cpu --out results/...` per stage.
4. `bash scripts/datagen/pilot_e2e.sh <mix> /tmp/pilot 1000` (dry run, nothing uploaded).
5. Owner approves cost, then one CPU pod: `scripts/gpu-cloud/runpod.sh launch --script scripts/gpu-cloud/datagen_pod.sh --hf-secret HF_TOKEN --minutes 60 --yes` with `THETA_DATAGEN_MIX`, `THETA_DATAGEN_UPLOAD=0` first (dry run in the pod), then `=1`; `THETA_DATAGEN_WRITE_PROBE=1 THETA_DATAGEN_CHECK_ONLY=1` first to check the secret and that the dataset is private.
6. Watch the fleet page (Spend column, stale count).

## Decisions for the owner

- Accept that nothing starts before the new draw exists (recommended), or run a pilot of the old mixes 3/4 only to test the pipeline.
- Provide ACR structure sheets (ante, ladders) and 3-5 real ladders.
- Recipe version: mix id + sha (today) vs a named version in shard names.
- Whether the GPU pre-flight items are waived for a CPU-only first collection.
