# `auto` follows the measurement for every class of solve (2026-12-25)

The owner, 2026-12-25: `device: auto` kept every nodelocked 2-way solve on the CPU by a fixed rule, "until they are measured", although
`theta tune` exists to measure each machine. 3-way solves had the same kind of rule. **Ante structure**: none, every spot starts postflop
with the dead money in the pot; the preflop classes are as they were.

## What this touches (written before the first edit)

| place | what could go wrong without an error | what would notice |
|---|---|---|
| a lock made after a solve (`postflop_lock`, ladders, frequency locks, the WHY copy, UPI commands) | the device was chosen when the spot was built, for the open spot: the re-solve kept it, or fell to the CPU by the fixed rule | `the_device_is_chosen_again_for_a_locked_solve` |
| a player model, UPI locks | they are not in `Spot::locked`, so `auto` took such a solve for an open one: it ran on the device of the class without locks, and its cost was learned under that class | the same test, with a model |
| unlocking | the open spot's device must come back | the same test |
| `both` with locks | the split engine refuses locks; a class with locks must never be written as `both` | `tune` races only the CPU and the GPU there |
| 16-bit storage | takes no locks on any device | on the written list |
| exact bunching with locks | a class of its own (the breadth-first kernel on Metal) | raced in the thorough profile |
| separable bunching, trust below 1, incentives | no GPU kernel: the refusal must win over the table, and its reason must be in the note | the kernels' own refusals, unchanged |
| a lock that breaks a suit symmetry | the tree is built in full: more memory than the solve was checked for, and maybe another size class | the size and the memory check are taken from the tree as it is now |
| memory | the GPU also holds the lock list | counted in that check (`GPU_LOCK_LISTS`) |
| reports against a player model | their GPU worker was refused under auto as "not measured" | a class `report/2/flop/*+locked`, raced in the thorough profile |
| each flop of a report, and its second solve against the model | the second one is a locked solve | goes through the same choice |
| the solve cache | the key has the `device` asked for, never the one `auto` took | unchanged: an answer solved before stays, whichever device the file names now |
| live sessions (a file measured while a spot is open) | each solve reads the table in force | the choice is made at each solve's start |
| saved spots opened again | they solve on the CPU, without a word | now said in the note |
| WARP (Windows' software GPU), lavapipe | writes trees with locks out in full | software GPUs are never measured and never chosen |
| 3-way: sizes in bytes | the crossover goes with the number of decisions | the 3-way size classes count decisions |
| 3-way under ICM, bounties, FGS | another terminal kernel | a class of its own (`icm`) |
| the note of a class nobody measured | preflop's `preflop.mc/*: cpu` read as "measured fastest" | `decide` reads a path-wide CPU as not measured |
| copies | the list of measured classes in the tuner, the notes, the docs | one list, `theta_runtime::tuning_plan`, held against the tuner's own spots by a test |

Both GPU kernels: the choice sits above them. Metal and CubeCL run the same classes through the same call, and neither kernel is changed.

## The rules of `auto`, and what became of each

Places at 949fe178b. **Tuning**: measured per machine now. **Refusal**: the kernel cannot, or the answer would differ. **Stays**: a constant with a reason.

| rule | place | now |
|---|---|---|
| nodelocked 2-way: the CPU | `theta-study/src/spots/device.rs:492-498` | **tuning**: classes `...+locked` |
| `both` with nodelocks | same file `:499-509` | **refusal** of the split; `auto` then takes the faster single device |
| reports against a player model: CPU workers | `theta-study/src/postflop.rs:1492` | **tuning** (`report/2/flop/*+locked`, thorough) |
| 3-way: 10,000 decisions on CUDA, the CPU elsewhere | `theta-postflop/src/gpu_multiway_route.rs:13-22` | **tuning**: `solve/3/...`, sizes by decisions (600, 3,000) |
| 3-way under ICM, bounties, FGS: the CPU | same file `:69-81` | **tuning**: the `icm` classes |
| preflop `*/*: cpu`, said to be "measured fastest" | `theta-api/src/tune/preflop.rs:201`, `preflop_mc.rs`, `preflop_fgs.rs` | the note says **not measured** where no race was run |
| exact bunching on Metal under `THETA_TUNE=off` | `spots/device.rs:176` | **stays**: tests and benchmarks without a tuning file |
| separable bunching, Pio's algorithms, incentives, memory | `spots/device.rs:207-224` | **refusal** |
| 16-bit with exact bunching or `both`; `compact_avg`; other CFR variants | `spots/device.rs:397-405`, `spots.rs:1091`, `:1119` | **refusal** |
| 3-way nodelocks, sampling, 4+ players | `gpu_multiway_plan.rs:282-320` | **refusal** (not built) |
| fictitious play on raise trees | `theta-preflop/src/nash_gpu.rs:603` | **stays**: the strategy can differ |
| a shared report needs 2 flops and 4 threads; its GPU worker has 2 | `theta-study/src/postflop.rs:1607-1613` | **stays**: timed with the race |
| `GPU_MIN_WORK`, `min_hands`, `MIN_BREADTH_FIRST_RIVER_NODES` | the GPU paths | **stays**: inside the GPU's path, timed with it |

**Not measured yet on a machine**, always said in `run.device_note` with what times it: a nodelocked 2-way solve goes by the same tree without nodelocks (the M3 Pro's
ratios hardly move, `../device_choice_2026-12-25`); `marginal` bunching by the tree without it; on CUDA a 3-way solve goes to the GPU from 3,000 decisions, and between 600 and
3,000 from a process's second 3-way solve on (the owner's rule of 2026-12-24, `../gpu_crossover_2026-12-24`); all else the CPU.

## The races gave the CPU a head start (found on the Mac by `scripts/device-times.mjs`, the same day)

An edited spot solved under the handle of the one before starts from its answer: on the CPU only. The tuner kept every 2-way spot under one handle, so each CPU run
after the first went on from the last answer, since c6151b835 (2026-12-22), on main too. The new test on the old code, CPU iterations:

| race | three runs | a first solve |
|---|---|---|
| river, chip EV | 62, 10, 10 | 62 |
| turn of the quick profile, chip EV | 30, 10, 10 | 30 |
| the same turn, nodelocked | 10, 20, 20 | 20 |

Its rivers under ICM and with exact bunching were not hit, nor were the other storages. The thread and split races of a turn run a fixed number of iterations, but from a
solved spot. Now each run closes the last spot first, untimed, and a run that reports a head start is an error (`tune.rs`, `timed`;
`every_run_of_a_race_starts_from_nothing`).

- **Files**: a new compared fingerprint field, `races`, has every format-3 file measured again. Format 2 is from before head starts.
- **Not hit, by the code**: the preflop races (a new solver a run), reports (a handle of their own per flop, closed after it), the realization's flops, 3-way
  solves (no handle), `scripts/bench.sh` (a process per case).

## After the first reading

| fault | now |
|---|---|
| a CPU win on a small tree stood against a GPU default for a big one: a 3-way river of 5,000 decisions on CUDA left the GPU after `theta tune`, a medium nodelocked turn left it though the open one had won there | it does not (`device::decide`, `stand_in`); the note says whether a profile times this size or a smaller one |
| `marginal` bunching, the default method, was measured and learned from as no bunching | a class of its own, 2-way and 3-way, with races; `separable` too, so its CPU solves teach nothing else |
| an unasked calibration could be the thorough one, and ran on beside a solve | never past the default profile; it stops for any solve of any Theta program and goes on when the machine is quiet (after the second reading: with what it has) |
| a running website kept its old tuning until it was started again; "being measured in the background" was said of a run that had ended | the file is looked at again every 2 seconds at most; said only while a run waits or runs |
| a CPU run that failed in a repeat could win on an empty median | the class is then not measured |

## The profiles' time

Budgets for the device races: quick 2 minutes (as before), default 10 (was 8), thorough 45 (was 25); a class not started in time is listed as not measured.

**Timed on the M3 Pro at d0c19cf39**: quick 30.2 s, default 666.6 s. Every choice was the one the whole-solve timings give, the holdout's regret 0 in 6 of 6. Three faults showed:

| fault | now |
|---|---|
| the default profile's time was used up before any flop, Monte Carlo, FGS or enumerated class: exact bunching on turns alone took 305 of 432 s | the cheap classes of every kind first, the dear ones of any after; a path of half a second and more at over twice the fastest one's time, in the warm-up and in the first run, is not run again (exact bunching on a turn: two runs of the CPU instead of four); the CPU+GPU split, whose times on turns varied by 33 to 134 %, is raced there by `--thorough` only; FGS with 6 players at depth 3 and 9 at depth 2 is in the default profile |
| "low confidence: busy" on a quiet machine: the load average was the calibration's own work | the load of other programs only: the average less this process's share, from its CPU time |
| the 3-way river "differs": EVs 0.034 apart, gains 0.05 | it was the storage and an unsettled solve, not the device: see below |

**3-way answers.** The race solves in 16 bits on the CPU and the kernels keep f32. On the CPU alone (that river, chips, pot 12; the largest gap of the three players):

| iterations | 16 bits against f32: EV, gain | f32 with one hand's weight moved by 1e-6: EV, gain |
|---|---|---|
| 10 | 0.0229, 0.756 | 0.0000, 0.0000 |
| 20 | 0.0477, 0.362 | 0.0000, 0.0000 |
| 50 (the race) | 0.0270, 0.183 | 0.0167, 0.105 |
| 200 | 0.0047, 0.003 | 0.0011, 0.001 |
| 4,000 | 0.0003, 0.0001 | 0.0001, 0.0000 |

So the devices are now compared on the same f32 solve after 10 iterations, with the bound as it was (0.1 % of the pot), and the race only times. The times of the
changed profiles are not measured yet. The kernel itself passes that bound on software Vulkan with compensated f32 (`the_devices_agree_after_ten_iterations`): EV and
gain apart by 0.000006 and 0.00002 % of the pot on a river, 0.009 and 0.041 % on a turn. A user's solve of few iterations can still differ between the devices, and
`run.device_note` says so.

## After the second reading, and the first real GPU

| fault | now |
|---|---|
| a calibration nobody asked for started from nothing after every solve, without end | it stands still during a solve and keeps every class it has; 30 pauses or an hour of them end it; the file then has what was measured, the next one takes that over, and after three it is left to `theta tune` (`tune/pause.rs`) |
| one slow run could stop a path: a river of 12 ms with a hiccup of 50 | only where the runs take half a second and the warm-up agrees (`hopeless`) |
| five real solves that said "CPU" were thrown away where a default said "GPU" | a result learned from solves counts as a race at its own size (`Reach`, `theta-runtime/tests/learned.rs`) |
| a small nodelocked turn's GPU win went before the open medium turn's CPU win | a race at the solve's own size first, both ways round |
| a live preflop hand in the app, and a saved spot opened by solving it again, did not stop a calibration; a batch of flops ran to its end | they do; it stops at its next flop |
| Windows has no load average, so a machine was never busy | the processors' busy time from the system, averaged over a minute the same way (not run on Windows yet) |
| a 3-way check that fell back to the CPU compared it with itself; a failed one ended the calibration | the device is looked at; the path or the class is left out, with the reason |
| no flop in the default profile; the CPU+GPU split never on turns; no 3-way river from 3,000 decisions; no 3-way nodelock | a flop last in the default profile; the other two with `--thorough`; a nodelocked 3-way turn in the default one |
| two calibrations waiting at once could take each other's look at the lock for a solve | a solve is one that is still there at four looks out of step |
| "measured 0.8x faster" | "the better choice" where the CPU's lead is under 5 % |
| with `THETA_TUNE=off` a GPU's work went to the CPU without a word (exact bunching with a nodelock) | the note says it was never timed, and what times it |
| notes of three lines | a sentence, what times it, and the class in brackets |

**After the third reading, and the public CI on 9447681a5:**

| fault | now |
|---|---|
| a table of 10 players, which every preflop engine takes, was on none of the lists: a debug build stopped, a release build gave the CPU without a usable reason; so did a test of the flop solves with a class the program never builds | 10 players are on the lists, the test asks with the real class; `theta-api/tests/device_classes.rs` goes through every builder of a class, and fails when a class is built anywhere else |
| a whole quick calibration took away what an interrupted default one had measured, and its count of tries | kept, by profile (`pause::joined`) |
| `theta tune` by hand was sent away while one in the background stood still | the one in the background ends and saves what it has; the one by hand goes on at once |

**Nodelocks everywhere, one rule** (with theta-nodelock-gpu): a class of its own; not timed, the same solve without them stands in, 2-way, 3-way and preflop.
