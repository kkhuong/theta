# What fails only on Windows, by kind (2026-12-24)

Branch `theta-windows-kinds`. The question: not one Windows failure at a time, but each kind once, everywhere, and a check that finds new ones before
CI does. Start: 69 failures of 2026-12-19 to 24 that the public CI showed only on its Windows jobs, sorted by eye.

## The 69, read again from their logs and from the trees that failed

| Kind | Failures | Cause as the logs show it |
|---|---|---|
| Paths as text | 28 | 19: `canonicalize` gives `\\?\C:\...`, where git cannot make a folder and `/name` cannot be joined (the update tests). 7: `repeat_runs` looked for `/cache/ladders/` in a path with `\`. 2: an id made of a path (`ref:C:\...`, `api_golden`) |
| An open, mapped or read-only file | 9 | ledger: `set_len` on a handle opened with `append(true)` (6, error 5); `sync_all` on a handle opened for reading (2, error 5); a write to a file still mapped (1, error 1224) |
| Clock | 6 | `working_file_and_limits` 4 (a fixed sleep of 1.6 s or 0.3 s, then the check), `a_fast_gpu_takes_the_tail` 2 |
| What the system writes | 6 | `cli_golden` 4 (`theta.exe` in help; three times the test's own `\` to `/` mask on help texts), the C text of an error (1), "made by DOS" in a zip (1, `file_formats`) |
| Socket | 1 | error 10054 where Unix ends quietly |
| Chance | 1 | `a_hand_read_back_deals_new_hands` |
| WARP, the software GPU | 14 | known, refused |
| **Not a Windows failure** | 4 | `every_web_file_is_embedded`, `serves_the_app_...` (twice each): `practice.js` was missing from the table of web files; Linux failed in the same runs |

Two corrections to the first sorting: the four web-file failures above, and `file_formats`. That one was the zip's "made by" byte. Theta's zips have no
clock in them (the `time` feature of the zip crate is off, so every date is 1980), so no zip can cross a two-second step.

## The sweep: what was fragile, most likely first

All 725 Rust files, the scripts Windows runs, and the workflows, by kind. "User": whether somebody running Theta on Windows meets it.

| # | Likely | User | What | Done |
|---|---|---|---|---|
| 1 | high | yes | **Saving over a file another program holds** (virus scanner, indexer, OneDrive, Excel): 17 places with their own "write, then rename", none tried again; six used one fixed `.tmp` name, so two writers of one path mixed; most left the `.tmp` behind on an error | `theta_runtime::files` (`write_whole`, `write_whole_with`, `replace`), used by all of them; tries again for 2 s on Windows only |
| 2 | high | yes | **The GPU's name**: read with `wmic`, which Windows 11 24H2 and Server 2025 no longer install, so `theta tune` and the device notes know no GPU | PowerShell where `wmic` is missing; the parser has a test on every system |
| 3 | high | generator only | **The spot ledger read while another process writes**: a file lock is mandatory on Windows, so the lock-free look fails with error 33 | the look waits for the lock |
| 4 | high | no | **Fixed sleeps and time bars in tests**: worker queue (5 tests), cache eviction, autosave, report queue, ledger lease, Pio's `take_a_break` | an event, a count, the stored time or a clock of the test's own |
| 5 | medium | yes | **Names from people**: an upload called `10:30.hrcz` goes into a hidden stream of a file `10` and is reported as saved; hands and player models could get names Windows cannot hold (`a:b`, `CON`) | `files::name_problem`; uploads get `_`, the others an error |
| 6 | medium | yes, every system | **Two ladders of one handle in the same second** wrote their steps into one folder | a folder of its own |
| 7 | medium | no | **Python's cp1252**: `perf_ci.py`, `bench_util.py`, `same-bits.sh`, the memory check: a processor's name with a `®` or a character that cannot be read stops the job | `encoding="utf-8"` everywhere; output with `\n` |
| 8 | medium | from source | **`python3` on Windows opens the Store**: `bench.sh` and `same-bits.sh` took it when it was on the PATH | the first Python that runs |
| 9 | high outside CI | tests only | **Git's line-end setting**: Git for Windows checks files out with `\r\n` by default; 7 update tests compare bytes and fail with it. Every CI job turns it off, so CI could not show it. Found by the Wine run; six of them fail the same way on Linux with `core.autocrlf=true` | the tests' clones set it themselves; a rule in the guard; CI's `windows-first` runs with Git's default |
| 10 | medium | from source | **The commit hook** took the first `python3` on the PATH: with the Store's, it refuses every commit. `check-arch.sh` and `unsafe-checks.sh` the same | the first Python that runs; the guard reads the hook too |
| 11 | low | no | Test folders made by hand (6) stay behind after a failure | `TempDir` |
| 12 | low | known | Free disk space unknown (`df`): only `THETA_CACHE_MB` limits the cache | open, `docs/PLATFORMS.md` item 8 |

Looked at and left, each with its reason in the source (`scripts/check-windows.sh --allowed`): bars of 10 s and more that only end a test that hangs;
sleeps after which nothing may have happened; `canonicalize` where two paths are only compared; error texts for a missing file, which Windows' C library
writes the same way.

## The guard: `scripts/check-windows.sh`

Group 10 of `check-arch.sh --strict`, so `pre-ci.sh`, `test-affected.sh`, `integrate.sh` and CI run it. 21 rules (`--rules`), 1.9 s over the whole tree, a
self-test with a wrong and a right example of each rule (`--self-test`, run by the same group). A line that is right as it is says why in a comment,
`windows: REASON` (at least three words), and a reason that allows nothing any more is a finding too; there are 42 allowed lines.

Proof on the old failures: run on the public commit of each failed run (`proof.tsv` has every row).

| Failures | Guard |
|---|---|
| 46 of the 51 real ones outside WARP | found, and in every kind the finding is on the line that failed or caused it |
| `cli_golden` 3 times | not found: the test's own path mask changed a help text |
| `the_update_endpoints` once | not found: a connection reset |
| `a_hand_read_back_deals_new_hands` | no rule: chance |
| WARP 14, missing web file 4 | not its business |

The rules were written after reading these failures, so 46 of 51 says that the known kinds are covered, not how many of the next new kind it finds.
On the day's tree it first found 62 lines, part of the sweep above; about two thirds needed a reason and not a change.

## Windows without CI: `scripts/wine-tests.sh`

It works. The Windows (GNU) test programs run on Linux under Ubuntu's Wine 9, with the real Git for Windows and sqlite3. The script runs the nextest profile
`windows-first`; `--all` the whole suite. Measured on 4 cores from an empty build folder: **6 min 54 s** (build 3 min 21 s, 321 tests 3 min 19 s), 23 GB of disk.

- **Does it show the old failures?** 25 of them, run on two old trees (79edfa6f, 3a8ea2b9): 22 fail with the messages of CI (`fatal: cannot mkdir \\?\C:\...`,
  error 1224, error 5, "No such process", "47 CLI golden case(s) differ"). The ledger's (2 tests) and the clock's (`a_fast_gpu_takes_the_tail`) do not. The test runs took 9.5 s and 6.2 s.
- **Does it fail where Windows does not?** Of the first 1,104 tests of the whole suite (stopped there: the rest is mostly solver arithmetic), 2 of
  theta-pio's goldens (MinGW's maths library), plus one that needed sqlite3, now supplied. `scripts/wine-tests.known` lists
  every test that fails only there, 10 with their reasons.
- **What it cannot show**, measured with a probe of the system calls:

| | Windows | Wine 9 |
|---|---|---|
| open `\\?\C:\dir/a` | error 123 | the same |
| `sync_all` on a handle opened for reading | error 5 | the same |
| write a file that is mapped | error 1224 | the same |
| rename over, or delete, a file held without sharing | errors 5, 32 | the same |
| open a file in a missing folder | error 3 | the same |
| `set_len` on an append handle | error 5 | **works** (the guard has a rule) |
| read a file another handle has locked | error 33 | **works** |
| write `10:30.txt` | a hidden stream of `10` | **a file of that name** |
| rename over a file open with sharing | works | **error 5** |

  Nor short names (`RUNNER~1`), Git's hooks and Git Bash (Git's `sh` hangs in every pipe and `$(...)`: probed), WARP and a runner's speed. The Windows column is from the CI logs where they show it (123, 5, 1224,
  3) and else from Microsoft's documentation.
- **Its place: once per merge session, on the merged commit before the public push; not in `pre-ci.sh`.** pre-ci is read-and-check and runs on every branch and on the
  Mac; this needs Linux with Wine and MinGW, 23 GB and 7 minutes. What it adds to the guard on the old failures is small: of the 51, the guard finds 46, Wine showed 22 of
  the 25 tried and by kind should show about 37, and the two together about 49 (the last two figures are reasoned, not run): the gain is the three `cli_golden` ones.
  What it adds on new kinds is the reason to run it: the guard finds only kinds somebody wrote down, and on its first full run Wine found one that neither the guard nor CI knew
  (line ends, 7 tests).
- MSVC builds (cargo-xwin) were not tried: they need Microsoft's SDK and its licence accepted, and the GNU build already shows what Wine can show.

## CI: Windows trouble earlier

Measured from the last 45 finished `main` and `ci/full-*` runs (GitHub API, 2026-12-24). In the 9 of them with a failed Windows test job, the failure was
known 17 to 44 minutes into the run, median 35.

| Windows job | Median | Longest | Of it: build / tests |
|---|---|---|---|
| test 1/3 | 32.0 min | 44.3 | build 2.7, the test programs 4 to 7, tests 8 to 32 |
| test 2/3 | 18.8 | 29.7 | |
| test 3/3 | 21.6 | 39.4 | |
| x86-64-v3 | 38.6 | 54.2 | builds and same bits 11.6, tests 25.4 |

Nearly every test that ever failed only on Windows takes under 5 seconds there; the exceptions are `api_golden` and `repeat_runs` (1.5 to 7 minutes).
They wait behind the long solves of their shard.

**Proposal, in the order a failure should meet it:**

1. `check-windows.sh`, two seconds, in every pre-ci (done).
2. `wine-tests.sh`, seven minutes, once per merge session before the public push (to be put into the merge session's list).
3. CI job `windows-first` (in this branch, commits of its own): the profile's tests in one job that builds only their crates and runs beside the shards. Expected 10 to 20 minutes, from the shards'
   build times above and the Wine run's test time, against a median of 35 until now. **It has never run**: its first public run gives the real figure. It adds one Windows runner per
   run; the shards run the same tests again, so nothing depends on it alone.
4. Open, for the owner: trains (`ci/train-*`) run Linux x86-64 and macOS arm64 only (decided 2026-12-20), so there a Windows failure first shows on main after the merge.
   `windows-first` could be the one Windows job of a train; the change is one condition. Left out here.

## Tests that a real Windows job runs

One for each of the sweep's points that a user or a build meets. All are in the profile `windows-first` and in the shards.

| Point | Test |
|---|---|
| 1 saving over a held file | `files::tests::a_save_waits_for_a_program_that_holds_the_file` (theta-runtime) |
| 2 the GPU's name | `sysinfo::tests::powershell_names_the_display_adapters` (theta-runtime) |
| 3 the ledger read under a lock | `a_look_during_another_writers_step_waits_for_it` (theta-ledger) |
| 5 names from people | `files::tests::a_colon_hides_the_file` (theta-runtime) |

The first passed under Wine. The other three cannot be shown there (the list says why), so **no machine has run them on Windows yet**; they are type-checked for MSVC.

## Checks

| Check | Commit | Result |
|---|---|---|
| Whole CPU suite, doctests, check-docs, pre-ci without clippy | 1dd3c2ef | 1808 of 1808 passed (34 skipped); all ok |
| The same again, with clippy | 49ecd358 | 1808 of 1808 passed (34 skipped, 28 min); all ok |
| Type checks, all targets: macOS arm64, Windows MSVC | 49ecd358 | ok, 0 warnings |
| `wine-tests.sh` | 86a8cb93 | 321 of 321 passed, 7 min 6 s from an empty folder (on 49ecd358 one failed: a test that reused a folder Wine could not delete, fixed in c7027283) |
| Update tests with `core.autocrlf=true`, Linux | 86a8cb93 | 35 of 35, theta-server's among them (before 2849bb6f: 28 of theta-update's 34) |
| theta-desktop tests, theta-tracker check | the tree of 49ecd358 | 10 of 10; ok |

## Independent review

Owed.
