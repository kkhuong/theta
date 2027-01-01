# What the public tests cost, what they found, and what could go

422 runs of `ci.yml` in the public repository, 18 December 2026 to 1 January 2027: 12,874 jobs, 154,600 machine minutes. The reasons of the 419 failed
jobs are read from their logs. "Found alone": a failure on a commit whose whole Linux x86_64 suite had finished and not failed in that test, and
that lint, theta-check and windows-first had not shown either (what a landing waits for). 54 failed tests are not judged: Linux had not finished on that commit.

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
- Not counted: whole suites that sessions ran on their own machines, and readers' builds. GitHub does not know of them.

## The proposal, best first

| | Step | Saves | What of the past it would have let through | Risk for a wrong number |
|---|---|---|---|---|
| 1 | x86-64-v3's tests only in the nightly. The same-bits check of 20 solves stays in every full run | 80 minutes of a full run and of main's push; **a full run from about 55 to about 45 minutes** | nothing | a fault in AVX2 code that the 20 solves do not show is seen up to a day later |
| 2 | Changed goldens and fixtures alone: a train, not a full run. The other systems run on main's push, as for code | about 650 minutes each time | two commits whose recorded answers differed on ARM or Mac: known an hour or two after the landing instead of before. On Windows nothing: `windows-first`, which a train runs, has the golden tests | small: Linux still compares every golden before the landing |
| 3 | The whole suites of Mac and ARM once a day, not on every push to main, unless the diff touches what differs by system: `unsafe` or SIMD, files and processes, the GPU, Cargo files, the compiler | about 190 minutes a landing | the 14 commits of the two rows above: up to a day later | the one to think about: floating point differs on ARM. The daily run stays whole, and a release waits for it |
| 4 | Slow tests made smaller where a smaller tree proves the same. 49 tests over 2 minutes are 39 % of all test time, 132 over a minute 67 % | halving the 49: about 20 % of every suite, on every system | unknown until each is looked at | real: a smaller tree can miss a fault. One at a time: put the old fault back in and see the small test fail; the old size stays in the nightly |
| 5 | The nightly leaves out what passed on the same commit within a day | up to 550 minutes a night | nothing | none, but for faults that come by chance |

**Not worth doing: choosing tests by the crates a change touches.** Of the last 17 landings with code, 13 reached over 95 % of the test time, 94 % on average: nearly
everything ends in theta-api (49 % of the time) and theta-postflop (27 %). Only changes to theta-server, theta-cli or theta-update alone would gain, and the page
part has most of those.

Steps 1, 2, 3 and 5 are rules in `scripts/integrate.sh` (`tier_of`, TIER_CASES) and `ci.yml`, chosen from the diff and held by `scripts/ci-jobs.mjs`. First 1 and 2: they
cost no cover that has ever paid. Then 4, test by test. Step 3 last, and only if machines are still short.
