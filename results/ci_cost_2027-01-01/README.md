# What the public tests cost, what they found, and what could go

422 runs of `ci.yml` in the public repository, 18 December 2026 to 1 January 2027: 12,874 jobs, 154,600 machine minutes. The reasons of the 419 failed
jobs are read from their logs. "Found alone": a failure on a commit whose whole Linux x86_64 suite had finished and not failed in that test, and
that lint, theta-check and windows-first had not shown either (what a landing waits for). 54 failed tests are not judged: Linux had not finished on that commit.

## The full run in parts that build only what they run

Run 53091023605 before and 53098957093 after, the same code but for the CI files; minutes of each job. No test lost: the same counts on every system (Linux x86_64 3,098, ARM 3,097, macOS 3,086, Windows 3,081;
x86-64-v3 1,439 on Linux and 1,437 on Windows), no name twice, and what a system has not of Linux's is written for another system.

| | Before | After |
|---|---|---|
| Suite, Windows | 64, 48, 40 | 28, 30, 28, 26 |
| Suite, macOS ARM | 44, 44, 42 | 38, 41, 32 |
| Suite, Linux x86_64 | 33, 46, 34 | 33, 27, 33 |
| Suite, Linux ARM | 31, 30, 30 | 34, 36 |
| x86-64-v3, Windows | 73 | 20, and its tests 23, 24 |
| x86-64-v3, Linux | 39 | 15, and its tests 28 |
| GPU, Linux | 57 | 18, and over 50: in three since |
| Whole run | 73, of 850 machine minutes | everything but that GPU job 49, of 730 machine minutes |

A second run, 53104793615, balanced with each system's own times, without x86-64-v3's tests and with the Linux GPU job in three: **47 minutes, 696 machine minutes**, the same tests by name.
Windows 32, 32, 28, 47; macOS 39, 33, 38; Linux x86_64 38, 36, 31; ARM 36, 27; the GPU jobs 19 to 40. The 47 was a slow machine, not a heavy part: the same tests took 1.5 times as long there as in the first run.
Without it the run would have ended at about 44. So a full run is 40 to 50 minutes, by the machines GitHub gives.

## What each job found

| Job | Minutes | Commits with something found alone | What it was |
|---|---|---|---|
| suite, Linux x86_64 | 20,800 | (the measure) | most faults of every kind |
| suite, Windows | 29,100 | 22 | paths, files in use, git, line ends: nearly all before 24 December, when `windows-first` began. Since then: a file in use, a time shown in an answer |
| suite, Linux ARM | 16,000 | 8 | tests that were wrong, not Theta: recorded shapes, memory planned higher than used |
| suite, Mac ARM | 15,600 | 6 | the same: a memory figure, a time limit (72 ms against 23), recorded shapes |
| suite, Intel Mac | 5,200 | 19 | the peak memory figure of that machine, time limits |
| **x86-64-v3, its tests and the same-bits check** | **21,900** | 5, all Windows file faults that the Windows suite had too; **against the Windows suite: 0** | nothing of its own in 541 runs |
| GPU on Linux (software card) | 6,800 | 2 | one real: bunching gave other bits with the work cut in 6 |
| GPU on Windows (software card) | 7,700 | 0 | the older WARP jobs (3,300, gone) found 13 |
| theta-check | 5,000 | 0 | |
| setup, satellites, windows-gnu | 8,500 | 9 | an openSUSE mirror that did not answer |

**No job outside Linux x86_64 and the GPU jobs found a wrong number in an answer.** (Where ARM, Mac or Windows gave other numbers than recorded, Linux gave the same
ones: the recording was old.) Two weeks are short: that is what they did, not a proof of what they could.

## What ran more than once

- Jobs that had already passed on the same commit: 24,900 minutes (16 %). Since 31 December main's push repeats nothing that passed (`landed`): about 690 minutes,
  550 of them the nightly repeating main's push.
- Cancelled jobs: 13,800 minutes (9 %).
- Full runs: 54 % of all minutes. From 25 to 31 December 103 of them took 62,300 of 78,700 minutes.
- Today a train is about 180 machine minutes, a full run about 830, main's push after a train about 730, the nightly about 1,270.
- A small fix after a full run is tested by a whole train (180 minutes). Of the last seven such fixes four changed only scripts, `.github` or one test.
- Not counted: whole suites that sessions ran on their own machines, and readers' builds. GitHub does not know of them.

## The proposal, best first

Decided by the owner on 1 January 2027: 1 and 2, built the same day, with a guard: `scripts/ship.sh` refuses a version on which not everything the nightly has
passed. The others are open.

| | Step | Saves | What of the past it would have let through | Risk for a wrong number |
|---|---|---|---|---|
| 1 | x86-64-v3's tests only in the nightly. The same-bits check of 20 solves stays in every full run | 80 minutes of a full run and of main's push; **a full run from about 55 to about 45 minutes** | nothing | a fault in AVX2 code that the 20 solves do not show is seen up to a day later |
| 1b | Or only Windows' half of them to the nightly, Linux's stays | 60 minutes; about 48 instead of 45 | nothing | as 1, for Windows only: the same Rust code, the compiler's other target |
| 2 | Changed goldens and fixtures alone: a train, not a full run. The other systems run on main's push, as for code | about 650 minutes each time | two commits whose recorded answers differed on ARM or Mac: known an hour or two after the landing instead of before. On Windows nothing: `windows-first`, which a train runs, has the golden tests | small: Linux still compares every golden before the landing |
| 3 | The whole suites of Mac and ARM once a day, not on every push to main, unless the diff touches what differs by system: `unsafe` or SIMD, files and processes, the GPU, Cargo files, the compiler | about 190 minutes a landing | the 14 commits of the two rows above: up to a day later | the one to think about: floating point differs on ARM. The daily run stays whole, and a release waits for it |
| 4 | The 49 tests over 2 minutes: 39 % of all test time (below) | 14 to 20 % of every suite, on every system | unknown until each is looked at | real, and different by kind: below |
| 5 | After a run that passed, a fix on top is tested by what the fix changed, not by what the whole landing changed: `--ci-kind PASSED HEAD` instead of main to HEAD. Both ways: a train after a full run, a full run after a train (there Linux x86_64's suite, 105 minutes, is not run again where only other systems' files changed). Needs a new kind for "scripts and `.github` only": lint and the scripts' self-tests | 160 of a train's 180 minutes, in four of the last seven | nothing | none where no crate changed; where one did, the train runs as today |
| 6 | The nightly leaves out what passed on the same commit within a day | up to 550 minutes a night | nothing | none, but for faults that come by chance |

**Not worth doing: choosing tests by the crates a change touches.** Of the last 17 landings with code, 13 reached over 95 % of the test time, 94 % on average: nearly
everything ends in theta-api (49 % of the time) and theta-postflop (27 %). Only changes to theta-server, theta-cli or theta-update alone would gain, and the page
part has most of those.

## The 49 slow tests

Most are slow because they go through many combinations, not because their hand is large. A smaller hand helps only the second kind. Sorted by reading what each says it proves and how it starts, not
by trying; the seconds are Linux x86_64's.

| Kind | Tests | Seconds | What could be done | What it risks |
|---|---|---|---|---|
| **Many combinations, each a small solve**: every field of a file or hand changed, every pair of settings, every solver with every payoff and storage, random hands | 24 | 5,084 | a third of the combinations before a landing, in turn, and all of them every night (taking turns is done already: `nightly_every_combination_solves_on_reduced_trees` solves a fifth a night): **14 % of the suite** | a fault in a combination not in turn is seen the next morning. These tests are what finds the silent wrong answers (one change right alone and wrong with another): never fewer at night |
| **The same solve twice, compared**: from a file, from the cache, from a record, after a stop | 12 | 2,114 | a turn or a river for a flop: they ask whether two answers are equal, not whether they are good. About 4 to 6 % | small, where the file or the record holds the same fields. Flop-only fields need one flop |
| **Needs its size**: memory plans, a flop through both cards to come, suits alike only on a flop, run-to-run spread, the NVIDIA rule (610, the longest) | 13 | 2,678 | leave them. The longest solves five planted faults one after another: as five tests it would divide better, not cost less | |

The names are in `scripts/ci_part_times.tsv` (120 and more). Before any of them is cut: put the fault it was written for back in, and see the cut test fail.

## Where the rules go

Steps 1, 2, 3, 5 and 6 are rules in `scripts/integrate.sh` (`tier_of`, TIER_CASES) and `ci.yml`, chosen from the diff and held by `scripts/ci-jobs.mjs`. First 1, 2 and 5: they
cost no cover that has ever paid. Then 4, kind by kind. Step 3 last, and only if machines are still short.
