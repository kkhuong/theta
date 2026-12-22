# Faster merging: merge train, tiered gates, night window (2026-12-17)

The order (2026-12-17), because development was too slow: A merge train with a queue, B tiered gates and a nightly
full run, C a faster suite, E timing windows. Mid-task scope change: keep A, B and E lean; cut C to the
quick wins (doctests beside nextest, one build reused by every step), no slow-test rewrites, one rough measurement
instead of a before/after study. Branch `theta-merge-speed` (slot d), from main 13fa067. Usage: `docs/agents.md` §9
and the header of `scripts/integrate.sh`. No ante anywhere here (no poker results).

## Commands

| Command | What it does |
|---|---|
| `scripts/integrate.sh --queue BRANCH` | what agents use: appends to `~/Code/.integrate_queue`, waits for the integrate lock; the holder takes every queued branch as one train and pushes; prints this branch's outcome (from `~/Code/.integrate_done`), exit 0 only if merged |
| `scripts/integrate.sh --train B1 B2 ... --push` | merge B1, B2, ... in order, gate once, bisect on a failure, push the passing result (a run with `--push` also takes the queue) |
| `scripts/integrate.sh BRANCH --push` | a train of one |
| `scripts/integrate.sh --gates-only [--push]` | gates on main as it is, at the tier of origin/main..HEAD |
| `scripts/integrate.sh --drop-pending` | takes an unverified merge (`~/Code/.integrate_pending`) off local main, keeping later commits |
| `scripts/integrate.sh --nightly` | the full tier and every smoke page on main as it is (no merge); `~/Code/.integrate_nightly` gets `last_run`, `last_pass`, `log` |
| `--tier full\|web\|docs` | overrides the tier |
| `scripts/bench.sh wait` | returns once no timing run holds the benchmark lock (window rules below) |
| `scripts/slot.sh run SLOT -- CMD` | CMD in the slot's theta/ with its `CARGO_TARGET_DIR`, after `bench.sh wait` |
| `APP_SMOKE_PAGES=all scripts/app-smoke.sh BIN` | the app smoke with every page of the smoke folder (31 pages) |

**The train.** Each branch is merged in order; a conflict aborts that merge and skips only that branch. The gates
run once on the result. A failure bisects over prefixes (`git reset --keep`, which refuses rather than touch another
project's uncommitted files): prefix halves are gated until the first failing branch is found; it stays unmerged,
the branches after it are merged again on the passing prefix and gated again; the passing result is pushed. If two
rounds blame their first branch for the same gate, main alone is gated, and when main itself fails the run stops.
integrate.sh copies itself to a temporary file and execs that copy, so a merge that changes the script does not
change the running run.

Tested on a scratch monorepo with stub gates (five branches: one docs, one breaking the gates, one Rust, two
conflicting with each other): the conflict was skipped, the bisect found the breaking branch in two extra gate runs,
the rest were re-merged and pushed. Then three `--queue` callers behind a held lock: the first holder took all three,
the other two printed their outcome from `.integrate_done` (exit 0 merged, 1 gate failed). `--nightly` wrote
`.integrate_nightly`. bash 3.2 note: macOS `seq 0 -1` counts down (prints `0 -1`); loops use `for ((...))`.

**Unverified merges** (added after 178a971, a merge that failed its app smoke under the old script, was pushed by a
later `--run -- git push`): a run that ends with commits no gate passed writes `~/Code/.integrate_pending`; trains,
queued runs and pushing `--run` commands refuse while it exists; `--gates-only` passing removes it; `--drop-pending`
takes the unverified commits off local main (reset --keep to the last verified commit, later commits applied again).
Tested on the scratch repo: a failed `--gates-only` recorded it, `--run -- git push` and a train were refused (exit 3),
`--drop-pending` dropped the bad merge and kept a docs commit made after it; a train killed during its build
(SIGTERM) recorded its merge as pending and released the lock.

## Tiers

The diff to be pushed (origin/main..result) picks the tier; the run prints it and the file that decided it.

| Tier | Files (all of the diff) | Gates |
|---|---|---|
| docs | `*.md` `*.tex` `*.pdf` `*.bib`, `docs/` (not `docs/operations.md`: theta-api's reference test reads it), `results/` (not a results folder that crate code names, e.g. `results/models_2026-12-15`, `results/leafnet_2026-12-14`; not the smoke pages), `.github/`, LICENSE, NOTICE, scripts no gate runs (`NO_GATE_SCRIPTS`) | check-arch `--strict`, build of the programs (a no-op when warm), check-docs, stale paths |
| web | `crates/theta-server/web/**`, `results/gui_merge_2026-12-16/smoke/**`, plus docs files | docs gates + theta-website's tests (its binary embeds the web files) + app smoke with every page |
| full | anything else: Rust, Cargo files, `.config/`, gate scripts, fixtures and goldens, `safety/`, `version.txt` (paths outside theta/ do not count) | check-arch, build, check-docs, nextest + doctests beside it, stale paths, theta-check, app smoke, unsafe heavy checks when a module with unsafe sites changed |

check-arch runs first in every tier (plain bash, about a second), so an architecture failure costs no build.

## Timing window (E)

`bench.sh run`, `ab` and `lock --quiet` refuse outside 22:00-08:00 (`BENCH_WINDOW=22-8`) with exit 4 and the reason,
unless `BENCH_ANYTIME=1`; a timing run marks the lock with a `timing` file. `bench.sh wait`: in the window any lock
holder makes builds wait; by day only a `timing` holder does (plain `bench.sh lock -- cargo ...` builds run side by
side by day). integrate.sh calls it before each cargo step, test-affected.sh before it builds, `slot.sh run` before
CMD. A lock held by our own outer `bench.sh lock` (`BENCH_LOCK_OWNER`) never blocks us.

## Nightly entry (not installed; for the owner)

```
# crontab -e   (cargo, cargo-nextest, node and snake must be on cron's PATH; cron does not expand ~ there, so write your home folder out)
PATH=~/.cargo/bin:/opt/homebrew/bin:~/.snake/bin:~/.nvm/versions/node/v26.13.1/bin:/usr/bin:/bin:/usr/sbin:/sbin
30 5 * * * ~/Code/theta/scripts/integrate.sh --nightly >/dev/null 2>&1
```
Check the paths with `which cargo snake node` first. The result is in `~/Code/.integrate_nightly`.

## Measurement (one rough run)

Slot d's build folder, under `scripts/bench.sh lock`, 19:45-20:17, CARGO_BUILD_JOBS=6. The machine was **not
quiet**: other agents built and tested beside it (load average 8-85 during the run), so the numbers are rough.

| Step | Time |
|---|---|
| test build after cleaning theta's crates (not part of a normal merge) | 314 s |
| old: `cargo build -p theta-server` after the test build (app-smoke.sh) | 37 s (rebuild: `-p` resolves features for one package) |
| old: `cargo run -p theta-check` build after that | 31 s (rebuild, same reason) |
| new: `cargo build --workspace --bins` after those | 6 s; again: 0 s; test build after it: 2 s |
| doctests alone (warm) | 4 s |
| doctests beside nextest (started at nextest's "Starting") | 8 s, hidden inside the suite |
| nextest suite (1189 tests, 4 threads) | 1126 s wall (sum of test times 3452 s) |
| theta-check binary run (river_polar, river_srp, turn_srp) | 15 s |
| app smoke, every page (31 pages, all checks pass) | 366 s |

Earlier full integrate runs with the old script, from their logs: 18:13-18:33 (theta-unsafe-gate) 20 min 4 s with
nextest 863 s and a 76 s build; 19:11-19:31 (theta-ci-unsafe) 20 min 4 s with nextest 1053 s.

What C changed: the per-package `cargo build -p` / `cargo run -p` rebuilds (about 70 s per full merge here) are gone,
and the doctests no longer add their time after the suite; the full tier stays bound by nextest (about 15-19 min).
The big win is the tiers and the train: a docs-only merge takes check-arch, a warm no-op build, check-docs and the
stale-path check (under a minute instead of about 20), a web-only merge about 8 minutes (most of it the 31-page
smoke), and N queued branches share one full gate run instead of N.

Slowest tests of the run (nextest's JUnit report, now printed by integrate.sh after the suite): theta-api
`my_hands::reviews_preflop_and_postflop_decisions` 310 s, theta-play `off_tree_sizes_get_safe_resolves` 293 s,
theta-api `nash::live::mc::tests::random_runs_equal_the_working_file` 265 s, theta-play
`resolve_gadget_protects_the_alternative` 246 s, theta-pio `gen_pf_tables_writes_the_holdem_file` 198 s, theta-play
`playing_thetas_main_action_costs_nothing` 186 s, theta-api `monte_carlo_parts_equal_the_whole` 170 s,
`golden_api` 145 s. Cutting them was out of scope after the scope change; they are the place to look next
(the 310 s test alone is over a quarter of the suite's wall time on 4 threads).

## Merges and what went wrong on the way

1. `e014a69` theta: merge theta-merge-speed, with the integrate.sh that was on main (run from a copy, so the merge
   could not change the running script). Its gates failed the app smoke's Quick MTT page: b03be4c (new GTOW spot
   files, committed straight to main) had broken that page's expectations, not this branch. The old script left the
   merge on local main, unpushed - the exact case the unverified-merge guard is for.
2. The new integrate.sh, now on local main, was used by two other agents' trains (theta-tourney-smoke-fix,
   theta-speed-1) and failed both at once on a bug of mine: `cargo nextest run --no-fail-fast --no-run` is refused by
   nextest ("cannot be used with --no-run"); the stub-gate tests never ran real cargo. Both branches were left
   unmerged and nothing was pushed (the train did what it should with a broken gate). Fixed in 1a19e15.
3. Meanwhile slot d was taken over by the tourney-fix agent (its branch was created on top of this one's commits,
   and `theta-merge-speed` was deleted), so the guard, the fix and the tourney fix travelled together on
   `theta-tourney-smoke-fix`. A train run with the fixed script (`--train theta-merge-speed theta-tourney-smoke-fix
   theta-speed-1 --push`) merged both branches, gated once (full tier, under load average 40-86) and pushed
   **48f3fdb**, which also verified e014a69: check-arch 7 s, build 10 s, check-docs 3 s, nextest 1044 s (1200
   tests) with the doctests beside it (step 1240 s, including the test build), stale paths 29 s, theta-check 1 s,
   app smoke 23 s. About 22 min for two branches plus this one's leftover merge, under heavy load.
4. That run classified the diff as full because of hiros commits on local main (`hiros-rs/...`): paths outside
   theta/ no longer count for the tier (theta-merge-speed-2, merged with `--queue`).
