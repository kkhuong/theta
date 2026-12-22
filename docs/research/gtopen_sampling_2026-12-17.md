# A share of the samples while a solve is rough: GTOpen 1.45.0 and theta's Monte Carlo engine (2026-12-17)

A design note for the micro-optimisation step of the roadmap ("Order after the refactor", item 2). Nothing here
changes code. The speed pass owns engine speed work and runs it on a quiet machine; this note says what to build, where,
how to keep it inside the accuracy contract (docs/ARCHITECTURE.md principles 8 and 9), and how to decide whether it
ships.

**Source.** GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0), read-only in `vendor/GTOpen`, version 1.45.0:
commits `b05d8055b`, `fc6c31c17`, `ce56834e7`, `9ce56a108`, merged in `a61519aaf` (PR #230). As with the earlier GTOpen
batches, the idea would be re-implemented in theta's own design and credited (file header, docs, `results/`); no code
would be copied, because GTOpen's code is a CUDA table swap that has no counterpart in theta.

**Labels:** **[G]** read in GTOpen's source or commit messages; **[T]** a fact about theta, from this repository;
**[R]** my own reasoning or estimate, not measured.

**Summary.** GTOpen's full-width GPU CFR prices multiway pots on 1,024 fixed sample deals. While a solve is rough it
learns on a rotating window of 64 of them and goes back to all 1,024 once its check says the solve is close. theta has
no fixed sample set (see the earlier verdict in
[results/gtopen2_2026-12-16/README.md](../../results/gtopen2_2026-12-16/README.md) §7). Its Monte Carlo engine has one
structure of the same shape: the **runouts per showdown** (default 8). The idea maps onto it as "value showdowns on
fewer runouts while the convergence indicator is high, on all of them once it is low". The mapping is clean and cheap
to build. However, theta's own measurements from 2026-12-14 show 8 runouts beating fewer runouts per CPU second at every
solve length tested, early ones included. **The prediction is that it will not pay [R]**, so the plan below starts with
a no-code go / no-go gate.

---

## 1. What GTOpen does [G]

### The setting

`crates/solver/src/preflop/multiway.rs`: GTOpen prices pots with three or more players on a fixed "latent showdown
game". `SAMPLES = 1024` sample deals (`CoupledDeck`: per sample, a shared random deck order and, per hand class, its
CDF indices `order` / `lower` / `upper`) are built once and kept on the GPU. Its preflop engine
(`crates/solver/src/preflop/gpu.rs`, `PreflopGpu`) is level-synchronous DCFR. One round (`iterate` /
`try_iterate_counter`) does one learning pass per seat in turn (alternating updates). Each pass walks every hand class
and prices each multiway end over the samples, in batches of `mw_batch` (32 in the tests). The discount kernel follows
the passes. An **accuracy check** (`gaps_and_evs`) computes each seat's best-response gain ("gap") in bb. The app runs
one every `check_every` rounds (default 20, `crates/server/src/main.rs`, `default_check_every`).

### The share (`crates/solver/src/preflop/gpu/sample_rotation.rs`, new in `b05d8055b`)

- **What the share is.** `learn_on_samples(s, samples, seed)` sets up a `Rotation`. A learning pass then prices
  multiway pots on `samples` of the 1,024 (app default `LEARN_SAMPLES = 64`, i.e. 1/16). The number must be whole
  batches, more than zero and fewer than 1,024. The kernels are not changed. Before a seat's pass, `rotate_samples`
  copies a **rotated copy** of the sample tables over the device tables (`order`, `lower`, `upper`, and the static-CDF
  layout's `prefix`, `hand`, `offsets` when that layout is in use) and sets `mw_samples` to the share. The pass's loop
  `for sample_start in (0..samples).step_by(mw_batch)` (`gpu.rs`, and `exact_reuse.rs`) then reads only the first
  `samples` rows. Overwriting the tables in place, rather than pointing at new ones, keeps every address a captured CUDA
  graph holds valid.
- **How it rotates.** There are `SAMPLES / batch` precomputed tables (32 at batch 32). Table `i` is the original order
  turned to start at sample `i * batch` (`rotated`). So a window is `samples` consecutive original samples, wrapping
  round, always made of whole original batches, which guarantees that no static-CDF row outgrows its slot. The window
  of seat `seat` in round `round` is `Rotation::window`: SplitMix64 of `seed + ((round << 8) | seat) * golden + golden`,
  modulo the table count. It is pseudo-random, not round-robin, and is a pure function of (seed, round, seat). In
  `b05d8055b` it was a running counter; `fc6c31c17` made it this function, so that a solve stopped and resumed by a new
  engine ends on the same digits as one that ran straight through (card test
  `a_rotated_solve_is_the_same_in_one_go_or_in_parts`). App seed: `LEARN_SEED = 90211`. Every window start is drawn
  about equally often (`every_window_start_is_drawn`), so "each deal is used equally often and the estimate of the full
  mean is unbiased" (module doc).
- **What is updated on the share and what on everything.** On the share: the whole learning pass of a seat, which
  means the regrets *and* the strategy sums that pass writes. Everything else reads all 1,024 samples in the original
  order. After the last seat's pass, `rotate_samples(None)` puts the original tables back, and so does a stop
  mid-round. The full-sample state includes every accuracy check (`gaps_and_evs`), downloads (`sync_to_cpu`) and the
  host's refresh of learned flop values (Leafnet). Card test `checks_after_rotated_rounds_read_every_sample`: a check
  after rotated rounds equals a fresh full-sample engine's check on the same strategies, and is within 1e-4 of the CPU.
- **Where it is refused.** `learn_on_samples` returns `Err`, and the solve runs as before, for games with no sampled
  multiway pots, large-game mode, ICM, the trust dial (`rnr`), side pots, research experiments, or after the first
  round.

### Back to every sample when close, and the share following the check both ways

- **`ce56834e7`.** On a six-max 100 bb game without Leafnet, after 400 rounds, 64 rotating samples stood at a gap of
  0.0023 bb against 0.0005 bb with every sample. A share is noise that a nearly solved game cannot average away. (With
  Leafnet the gaps were 0.03 bb and up at such lengths, and the two were level.) The app therefore rotates only while
  the **last check's total gap** (sum over seats of `gaps_and_evs().0`) is at or above
  `ROTATE_ABOVE_GAP = 0.01` bb. A game whose last measured gap was already under that starts on every sample.
- **`9ce56a108`.** A Leafnet game can read low at its first check, before the first refresh of the flop values, and
  then jump. The rule now goes **both ways**: after every check, `share = total >= ROTATE_ABOVE_GAP`, and
  `set_rotating(share)` switches when the state differs. The rotated tables are kept for the whole solve.
  `set_rotating` re-captures the learning graphs, because they hold the batch count. Card test
  `switched_rounds_are_what_a_fresh_engine_does`: switched off, a round is exactly a fresh full-sample engine's round on
  the same state; switched back on, exactly a fresh rotating engine's. Card test
  `rotated_rounds_then_every_sample_converge_like_full_ones`: the rule ends within 4x + 0.0005 bb of a full-sample solve
  of the same length. Rotation alone would not: 0.005 bb against 0.0001 bb after 60 rounds.
- **Switches.** `GTOPEN_FULL_SAMPLES=1` turns it off for comparisons (the app's "test switch"). In the bench
  `large_game_bench`: `BENCH_LEARN_SAMPLES`, `BENCH_LEARN_SEED`, `BENCH_CHECK_EVERY`, `BENCH_SWITCH_GAP`,
  `BENCH_CPU_CHECK`, `BENCH_SAVE`. `preflop_compare` gives the reach-weighted distance of saved solves from a reference
  (`crates/solver/src/preflop/compare.rs`).

### Results GTOpen reports

All on an RTX 5090, six-max 100 bb with Leafnet:
- A round took 0.054 s instead of 0.205 s (3.7x cheaper).
- 200 rounds of learning took 19 s instead of 50 s, at the same distance from a 2,000-round reference solve round for
  round (`fc6c31c17`).
- CHANGELOG 1.45.0, after the switch-back: about **3x faster to a gap of 0.02 bb, 2x to 0.01 bb, 1.5x to 0.005 bb**.
  The gain is largest early.
- Solves are no longer bit-identical to 1.44.3; solving the same game twice still gives the same answer.

---

## 2. How it maps onto theta's Monte Carlo preflop engine

### What theta samples [T]

`crates/theta-preflop/src/mc.rs`, `McSolver` is HRC's MC-CFR, ported. Each iteration is **one dealt hand**:
- `McSolver::iterate` deals hole cards and a board (`McSolver::deal`, or `RangeDealer::deal` for a subtree).
- `walk_all` follows one sampled line, updating every decision on it. `walk_one` values the updating player's other
  actions, with pruned sampling by default.
- The regrets and strategy sums of the dealt classes / buckets are updated through `Decision::store.update`.
- Iterations are weighted linearly.

So there is no fixed sample table and nothing to rotate. Every update already sees a fresh deal. That is why the 12-16
review found the PR "does not apply".

The one piece of the engine with the same shape is theta's own **runouts per showdown**
(`crates/theta-preflop/src/mc/runouts.rs`, `McSolver::set_runouts`, default `DEFAULT_RUNOUTS = 8` in
`crates/theta-api/src/nash/montecarlo.rs`; always 1 in HRC mode and in calculations from a given board):
- A showdown reached after the last decision's street (a preflop all-in, a pot checked down) is valued at the mean over
  the dealt board and `runouts - 1` extra boards (`McSolver::showdown`).
- The extra boards come from a generator of their own: `runouts_for`, seeded from the main generator's state and
  `self.iterations` at the start of each `run` / `run_parallel` call.
- They are drawn once per deal and street (`Runouts::draw`), and strengths are evaluated lazily per player in the pot
  (`Runouts::strengths`).
- Measured in [results/mc_cache_2026-12-14.md](../../results/mc_cache_2026-12-14.md) §1:
  - per deal they cost +13-22 % on trees with postflop play, and up to 1.4-1.5x in push/fold, where every contested
    pot is a preflop all-in;
  - in exchange they need 1.45-3x fewer deals for the same distance to a reference.

The GTOpen analogue is this: the extra boards are the "samples" a showdown is priced on. The share is how many of the
`runouts - 1` extra boards a showdown uses while the solve is rough. The check that drives it is the convergence
indicator.

### The theta design (if gate 0 in §4 passes)

**Engine, `crates/theta-preflop/src/mc/runouts.rs`:**
- A new field on `McSolver`, `early_runouts: u32` (the share, in runouts, `1 <= early_runouts <= runouts`; equal to
  `runouts` means off), and a flag `full_runouts: bool` set between chunks. Setters `set_early_runouts(m)` and
  `set_full_runouts(bool)` are the counterpart of GTOpen's `set_rotating`.
- `Runouts` gets the count in force for the call (passed to `Runouts::new` from `runouts_for`, which already runs at the
  start of every `run` / `run_parallel` call, so workers never see it change mid-chunk).
- **Draw all, evaluate a prefix.** `Runouts::draw` keeps drawing all `runouts - 1` extra boards per street, so the
  runout generator's stream is the same whatever the share. `Runouts::strengths` evaluates, and `McSolver::showdown`
  averages, only the first `m - 1` of them (`m` = the count in force).
  - The boards used on the share are a prefix of the boards a full run uses on the same deal. That gives common random
    numbers between the share run and the full run, which makes the A/B's comparison far less noisy.
  - A switch never shifts the boards of later deals.
  - The cost saved is the 7-card evaluations, which is where runouts cost time. Drawing a board is a few generator
    calls. Variant to measure only if the profile shows drawing matters: draw `m - 1` boards.
- **Bias.** A mean over the dealt board and any fixed number of extra boards drawn from the remaining cards is an
  unbiased estimate of the same conditional expectation (the argument of `mc_cache_2026-12-14` §1). So any share is
  unbiased per deal; only the variance changes. No rotation is needed: the extra boards are fresh i.i.d. draws on every
  deal, which is the limit GTOpen's rotation approximates. "Every board used equally often" holds by construction.

**The check, `crates/theta-preflop/src/mc/progress.rs` (`McSolver::sample_until`) and `mc/convergence.rs`
(`Convergence`):**
- theta's existing check is HRC's convergence indicator `Convergence::update`. It is strategy movement of the watched
  preflop decisions, scaled to 1e8 updates per node, blended with earlier estimates (up to 75 % weight). It is not an
  exploitability in bb like GTOpen's gap: the MC engine computes no best response.
- Today it is built only when `target_ci` is given, and HRC's cadence is **clock-based** (every 15 s, or 50x the last
  estimate's time).
- With the schedule on, `sample_until` builds a `Convergence` whether or not there is a target. It chunks the run every
  `check_every` **deals**, never by the clock: the deal count is the only clock that keeps `threads: 1` + seed
  repeatable. After each chunk it sets `full_runouts = !(ci >= RUNOUT_SHARE_ABOVE_CI)`, both ways, as in `9ce56a108`.
  Before the first estimate, the run starts on the share.
- **A check must change nothing but the share.** `Convergence::new` / `update` call `Store::write_out`, which moves each
  node's array counter (`data[0]`) to the exact visit count. That value feeds the explore probability in
  `McSolver::sample`. HRC accepts this for its own target runs, which stay as they are. The schedule's checks run
  inside the counter save / restore of `mc::live::look` (`McSolver::counters` / `put_counters`), which is the analogue
  of GTOpen's "every check reads all samples in the original order".
- With both a `target_ci` and the schedule, one `Convergence` serves both, at the deal-count cadence.

**Determinism (principle 8):**
- `threads: 1` with a seed (or `rng_state`) stays repeatable. The schedule's decisions are made at fixed deal counts
  from a deterministic indicator. Workers read the count in force at chunk start.
- Caution [T]: `runouts_for` reseeds the runout generator from `self.iterations` at each `run` call. So chunking alone
  already changes which extra boards are drawn. With the schedule **off**, the code must therefore keep today's chunking
  exactly: no extra chunks and no extra snapshots. That is what makes off = the same bits.
- Multi-threaded runs (`run_parallel`, lock-free shared regrets, like HRC) are already not repeatable (`mc6` is not
  compared). With the schedule on, the switch deal can also differ between runs. Say so in the option's docs, as the
  threads option already does.
- **Live sessions** (theta-api `nash/live/mc.rs`): a hand kept in memory between calls follows GTOpen's `9ce56a108`
  rule. The session keeps the last indicator. A call starts on full runouts if that was under the level, otherwise on
  the share. A hand read from a file has no estimate and starts on the share.

**Where the knobs live:**
- These are not machine-dependent speed knobs, so they are not tuner knobs (principle 6 is about those). They change
  answers, like `runouts`. Add them to `theta_runtime::tuning::EXCLUDED` beside `"runouts"`.
- They are options of the `nash` operation, in `McOptions` (`crates/theta-api/src/nash/args.rs`) and
  `nash/schemas.rs`:
  - `early_runouts` (integer, `1..=runouts`; default = `runouts`, i.e. off, unless the A/B ships a default);
  - `full_runouts_below_ci` (the level);
  - `runout_check_every` (deals between checks).
- Their defaults are named constants beside `DEFAULT_RUNOUTS` (`montecarlo.rs`), chosen by the A/B and documented with
  the result that chose them, as `DEFAULT_RUNOUTS = 8` is. They are not literals buried in the engine.
- A comparison switch `THETA_FULL_RUNOUTS=1` (GTOpen's `GTOPEN_FULL_SAMPLES`) forces off.
- HRC mode and subtree calculations ignore all three, since `McSolver::runouts()` is already 1 there.
- Documentation in the same change: `docs/USAGE.md`, the schema text, `scripts/check-docs.sh`.

### What differs from GTOpen

| | GTOpen | theta |
|---|---|---|
| Learner | full-width DCFR, every class every pass, GPU (CUDA graphs) | MC-CFR on one dealt hand per iteration, CPU threads (no preflop GPU path; Metal is postflop only) |
| What is sampled | 1,024 fixed sample deals per multiway end | a fresh deal per iteration; 8 boards per showdown, fresh per deal |
| The share | 64 of 1,024 samples (1/16) | `m` of 8 boards (e.g. 2 or 4) |
| Rotation | needed (fixed set): SplitMix64 window per seed, round and seat | not needed: boards are i.i.d. per deal; use a prefix of the drawn boards |
| Check | best-response gap in bb, every 20 rounds | HRC's convergence indicator (strategy movement), every N deals |
| Level | total gap 0.01 bb | a CI level from the A/B (HRC suggests targets of 1-10) |
| Early error | mostly strategy error; sampling noise small next to it | board noise is the largest single noise term in every jam / call regret (`mc_cache_2026-12-14` §1) |
| Cost of a full pass | one multiway pass ≈ most of a round (0.205 s → 0.054 s) | 8 runouts cost +13-50 % per deal over 1 |

The last two rows are why the prediction is negative.

---

## 3. The accuracy argument and the bars it must meet

**Argument:**
- Every share is unbiased per deal (§2).
- The schedule only moves when the noise is paid. While the indicator is high, strategy movement dominates. Once it is
  low, every showdown uses all `runouts` boards: the last stretch is the default engine's.
- With linear iteration weights, deal `t` counts `t`, so the average strategy is dominated by the late, full-runout
  deals. That makes theta's case kinder than GTOpen's DCFR with discounting.
- The answer should therefore land within the default engine's Monte Carlo confidence interval.

**Bars, from ARCHITECTURE principle 8.** Monte Carlo and iterative solver, so the solution-quality bars apply, not
1e-9 / 1e-6:
- **Monte Carlo:** results within **3x the spread of two default runs** (two seeds, base code, same deals).
- **Reference:** base and new are both compared with a solve of the same spot at least **10x the deals** (base code,
  8 runouts). The new result must be **no further from it** than the base, in the distance metric of
  `mc_cache_2026-12-14` (visit-weighted, combo-weighted total-variation distance per class, in points) and in EVs.
- **Exploitability no worse:** the MC engine computes none. Where the spot allows, use the enumerated engine's exact
  answer as the reference: 6-max 10 bb push/fold, at most 3 per pot, the `mc_cache` small spot. Elsewhere the
  distance-to-reference bar stands in for it, and the note in `results/` says so.
- **EVs** move by less than the base's own distance from the reference, and never more than 1e-4 relative where the
  base's error is smaller than that.
- **Strategy differences** only at classes whose action EVs are within that error. Log the moved classes and their EV
  gaps in `results/`; a moved class with a clear EV gap fails.
- **Robustness:** at least two other perturbations (another seed, `threads: 1` vs all cores) land in the same band.
- **Deterministic:** `threads: 1` + seed gives the same bits twice; off gives today's bits.
- **Exact where promised:** HRC mode is untouched (`runouts() == 1`), and so are `.theta` / `.hrcv` saves (no new field
  in the file; the session's last indicator stays in memory).

**Risks:**
- **Bias from the share.** None per deal, as argued, but it must be shown, not assumed. Check that the share's mean
  showdown value over many deals matches the full one, within its standard error, on fixed hands.
- **Higher variance early can cost more deals than it saves.** This is the main risk, and theta's data already points
  this way (§4, gate 0). The measure is therefore **time to the same distance**, never time per deal.
- **Averaging weights.** Linear weights make early noise matter little to the average. However, regret-matching's
  *current* strategy on noisy early regrets steers which lines are sampled, and pruned sampling skips alternatives with
  probability 1/(2 + own decisions). A noisier start can delay finding thin lines. Watch rarely reached decisions
  (`rarely_reached`) in the reference comparison.
- **Oscillation of the share.** The indicator is blended (up to 75 % of the previous value), which damps it. It can
  still sit near the level and flip every check. Each flip only changes the count of boards evaluated (there are no
  graphs to re-capture as in GTOpen), so flipping is cheap. If the logs show flapping, add hysteresis: switch to full
  under `L`, back to the share only above `2L`.
- **The indicator is not exploitability.** A slow-moving but wrong strategy reads as "close". GTOpen's gap does not have
  this weakness. Mitigation: the share only ever applies *above* the level, and the last stretch is full, so a wrong
  "close" reading only costs speed.
- **Multi-threaded nondeterminism** now also includes the switch deal. Documented; not a contract change.

---

## 4. The A/B plan

**Gate 0, no code: can it pay at all?**
- The most the schedule can save is the runout cost during the share phase. That cost is bounded by
  `t(runouts 8) - t(runouts m)` at equal deals.
- Run the `mc6` spot with `"runouts": 1`, `2` and `8` under `scripts/bench.sh lock --quiet`: 6-max 25 bb, BB ante 1 bb
  posted first from the stack (`bb_ante_first`), ChipEV, tree 2.2bb / 3x / all-in, 20M deals, every core. `runouts` is
  already an option of `nash`.
- If `t(r2) / t(r8) > 0.8`, even a share for the whole solve cannot reach the ~20 % bar. Stop, and log the timings in
  `results/`.
- Even if the gate passes, the time-to-distance data in `mc_cache_2026-12-14` §1 predicts a loss [T, with an
  interpolation of mine (R)]:
  - At 1M deals, r8 stood at 3.15 (0.9 s) against r1 at 6.19 (0.6 s). r1 needed ~3M deals (1.8 s) to reach 3.84, still
    worse.
  - At 3M deals, r2 = 2.96 (2.2 s) and r4 = 2.39 (2.3 s). r8 reaches those distances at about 1.25M (~1.1 s) and 2.4M
    (~2.1 s) deals.
  - Fewer runouts lost per second at every length tested, early included.
- The schedule only adds something if the indicator-driven phase is where noise does not matter. The data says early
  MC-CFR is exactly where board noise matters most. Run the gate anyway: it is cheap, and `mc6` (25 bb, 3x and all-in,
  multiway, no postflop betting, so every pot that is not folded is valued over runouts) is the case most favourable to
  the idea.

**Step 1, the safety layer (principle 9), before any timing.** Tests in `crates/theta-preflop/tests/`, beside
`fixed_mc_runouts.rs` and `mc_threads.rs`:
- **Off is the reference.** `early_runouts == runouts` gives identical bits to today's code. Cover `threads: 1` with
  seed and `rng_state`, with and without `target_ci`, with `realize`, and in HRC mode. Fingerprint: `ev_sum` plus every
  decision's averages, as `mc_threads.rs::bits` does. Repeat for `mc6_det` through `scripts/bench.sh compare` (exact
  mode).
- **Checks change nothing.** A run with the schedule's checks on but the level set so it never switches gives identical
  bits to the same chunking without checks. This proves the counter restore.
- **Switch equals fresh.** After a switch to full, the next chunk equals a fresh `McSolver` with the same nodes, the same
  generator and the same `iterations`, using full runouts. Switched back, it equals one on the share. These are the
  counterparts of GTOpen's `switched_rounds_are_what_a_fresh_engine_does`.
- **Prefix property.** On random deals, the share's showdown value equals a safe reference: evaluate every drawn board,
  average the first `m`. The board list is unchanged by the share.
- **Unbiasedness.** On fixed hands and many draws, the share's mean is within 3 standard errors of the full mean.
- **Invariants checked where the data is built,** as `debug_assert!`s, which are on in `fast-test`:
  - `1 <= m <= runouts`;
  - `m == 1` outside the schedule in HRC mode and in subtree runs;
  - `strengths.len() == extra * players`.
- **Repeatable:** `threads: 1` + seed twice gives the same bits with the schedule on. One go equals the same deals in
  parts at the same chunk boundaries.

**Step 2, the measurement.**
- **Builds.** Base = the commit before. New = the schedule with its *candidate default on* (otherwise the bench cases
  exercise nothing). Build both under the lock:
  `scripts/bench.sh lock -- cargo build --release -p theta-cli -p theta-preflop ... --bin theta`, into separate target
  folders.
- **Timing and answers:** `scripts/bench.sh ab BASE_BIN NEW_BIN results/gtopen_sampling_<date>/ab --only
  mc6,mc6_det,nash6 --reps 5`. It alternates base and new under one lock and prints `compare --tol`.
  - Relevant cases from `scripts/bench.sh list`: **`mc6`** is the timing case (multi-threaded, fingerprint not compared).
    **`mc6_det`** is the repeatable answer case: one thread, seed 7, 2M deals.
  - `nash6`, the enumerated engine, must stay identical (a control: nothing else moved).
  - `mc6_det` **will** be flagged by `--tol`, whose preflop bars are 1e-9 / 1e-6 and meant for deterministic speed
    changes. That flag is expected and only tells us the sample changed. The accuracy verdict comes from the study
    below.
- **Accuracy study** (script and outputs in `results/gtopen_sampling_<date>/`, modelled on
  `results/mc_cache_2026-12-14/pf_study.py`):
  - Spots:
    - 6-max 10 bb push/fold (exact enumerated reference; ante 0.125 bb from every player, from the stack);
    - the `mc6` spot (reference: 200M deals, base code, 8 runouts);
    - the 8-max 20 bb Octopi tree if the machine allows (`results/octopi20_2026-12-14`).
  - Grid: deal counts × shares `m ∈ {2, 4}` × levels `L` (three candidates spanning where the indicator sits at the
    `mc6` length) × 4 seeds, plus base.
  - Report, per cell: distance to the reference, spread between seeds, wall and CPU, the deal at which the share ended,
    and the number of flips.
  - Verdict quantity: **wall time to reach base's distance at its default length.**
  - Every run under `scripts/bench.sh lock --quiet`, watched for a minute (`top -o cpu`, `sysctl vm.swapusage`).
- **Ship rule** (principle 8): only for **about 20 % or more less wall time to the same distance** on the affected
  solves (`mc6`-like multiway Monte Carlo preflop solves, and `target_ci` runs to a typical target), with every bar in §3
  met. Otherwise log the result and leave the default off. If even the best cell falls short, remove the code rather
  than keep an unused option.
- **Logging:**
  - `results/gtopen_sampling_<date>/README.md` holds the exact settings, the ante structure of every spot, the
    before / after medians, the moved classes and their EV gaps, and the verdict, with GTOpen credited (commits above).
  - If it ships: a `NOTICE` line is not needed (no code copied); add the docs (USAGE, schema), `tuning::EXCLUDED`, and
    a line in the solver-comparison page.

**Where the idea would fit better [R]:** a learner that prices multiway pots on a fixed sample set. That could be a
future enumerated or GPU preflop path for 4+-way pots, or training data for the multiway leaf net (roadmap step 3). There
GTOpen's design transfers almost as is: whole-batch windows, a SplitMix64 window per (seed, round, seat), checks on
every sample, and the share following the last check both ways.
