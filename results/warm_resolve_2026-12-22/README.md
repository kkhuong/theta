# Head starts for re-solves after a nodelock or an edited spot (2026-12-22, branch theta-warm-resolve)

The owner approved testing GTOpen 1.62's "re-solves go on from the last answer" (PR #281, `crates/solver/src/warm.rs`,
`rnr.rs` `restart`, `tests/resolve_bench.rs`; read-only in vendor/GTOpen at origin/HEAD 5e39bbf2b). GTOpen reports about
2x after locks and about a third saved on near edits, and gives no head start for a much shallower stack. This note
measures the same recipe in Theta, cold start against head start, to the same accuracy target.

**Verdict**

- **Edited spots (stacks +-10 %, a bet size): it wins in chip EV, and it is implemented.** On 8 chip-EV turns the
  head start needs 0.58x the cold iterations (pooled median of 24 re-solves; 1.7x faster). The worst case is 0.88x, so
  it was never slower in iterations. Medians per edit: a size 0.65x, stack +10 % 0.57x, stack -10 % 0.48x.
  The answers agree with the cold re-solve within the target: game values within 0.027 % of the pot, against a target
  of 0.05 %.
- **Edited ICM spots: refused.** The median is 0.71-0.77x, but on 3 of 12 ICM edits it gained nothing (1.00x, 1.08x,
  0.96x). That breaks the rule "never more than 5 % slower than cold". GTOpen also refuses prizes.
- **Nodelocks: no change.** Theta already restarts after a lock: `restart_averaging(10)` clears the averages and moves
  the clock to 10. That is already 1.4x faster than a cold re-solve (median 0.72x of the cold iterations on chip EV,
  0.58x on ICM). GTOpen's 2x is measured against its own old path, which kept every old iteration in the average
  ("keepall" below). Theta has never had that path; here it is 2.4x *slower* than cold. GTOpen's new form (the old
  average kept as 20 iterations, clock 20) is no clear gain over Theta's current one: 0.94x the iterations in total,
  better on 6 of 12 spots and worse on 5, by up to 18 %. It is kept as `Game::restart_keeping` for the record and
  measurement. The lock path is not switched.
- **Not merged** (owner's instruction). Branch `theta-warm-resolve`.

## Why Theta's 2026-12-18 warm start measured no gain, and this does

`results/warm_start_2026-12-18` was a different use: a **coarse** tree of the same spot (one size per menu) solved
first, then mapped onto the full tree. Its default carried the regrets scaled by 0.3, no sums, with the clock at 0.3 x
the coarse iterations. Every new size started as a copy of another size's subtree, priced for the wrong bet: the start
was 24-30 % of the pot exploitable. Result: 0.72-1.26x the cold time (median 1.03x). GTOpen found the same for "a tree
with many sizes started from a small one" (no gain at 1.1M nodes).

GTOpen's re-solve recipe differs in four ways, all used here (`warm::carry`):

| | 2026-12-18 (coarse -> fine) | GTOpen 1.62 / `warm::carry` (edit) |
|---|---|---|
| source | a different, coarser tree | the solve the edit replaces: the same menus where nothing changed |
| regrets | x 0.3 | x 1, scaled by new pot / old pot (regrets are in chips) |
| new sizes | copy (or split all numbers) of the nearest size | share only the nearest size's *positive* regret (negatives kept whole); nothing below is scaled |
| average | none | none |
| DCFR clock | 0.3 x coarse iterations (often 50-150) | fixed at 20: old regrets stay meaningful, and the discounts still forget quickly |
| refusals | none | same board and ranges; old spot solved for at least 20 iterations; no nodelock on the old spot; SPR within 2/3x to 2x of the old one; chips only |

The decisive difference is the source. In an edit, most of the tree did not change, so most regrets are already right.
In coarse-to-fine, every new size's subtree was wrong.

For locks, GTOpen keeps a share of the old average and Theta clears it. Both restart the clock low (20 and 10), and
both are about as fast. Neither keeps the old average at full weight.

## Setup

- Engine example `crates/theta-postflop/examples/resolve_bench.rs`.
  - Each spot is solved to the target first.
  - Then each re-solve runs to the same target with no other stop: cold, then head starts, back to back in one
    process.
  - Exploitability is checked every 10 iterations (so the counts move in steps of 10), with a cap of 20,000 that was
    never reached.
  - Threads: 4. f32 storage, suit-isomorphic tree, Theta's default DCFR.
  - `run.sh` runs the sweep, `analyze.sn` builds `summary.md`, and the raw rows are in `data/*.jsonl` (every check is
    in `checks`).
- **Target: 0.05 % of the pot** (ICM: 0.05 % of the pot's $ value). Exploitability here is the mean of the two
  players' best-response gains, as in every Theta solve.
- **Spots: turns, not flops.** The flop tree with the 40bb ranges needed 4.5 GB and more than 18 CPU-minutes before
  its first solve finished. Light flops still took 0.8-2.3 s per iteration at the night's load average (40-90 on 11
  cores, other agents' tests). Eleven solves per spot at 0.05 % were out of reach, so the 12 spots are turns. GTOpen's
  own CPU bench also uses turns (Ks7h2d5c, 9h8h6d2c). Flop confirmation: see "Flops" below.
- **Tree:** OOP checks. IP bets 33 / 75 % on the turn. The river bet is 75 %. All-in everywhere, raises all-in only,
  cap 2.
- **Edits:**
  - (a) Nodelock IP's turn decision after OOP's check: the solved strategy, with half of every hand's checks moved to
    the 33 % bet.
  - (b) The stacks edited by +10 % and by -10 % (ICM: the payout stacks too).
  - (c) IP's 75 % bet changed to 100 %.
- **Chip EV, 8 turns** (2 players to the flop: BTN vs BB from 8-max) Ks7d2c4h, Qs8s3s2d, Th9h6c2d, Ah9d4cJs, 8c7c2dKh, Jd5s5h3c, AsKd3h7c, 6h5h4cQd.
  - Ranges: GTO Wizard MTTGeneral 40bb BTN vs BB (results/compact_accuracy_2026-12-18), used as the turn ranges
    (an approximation of the flop-checked line).
  - **Ante:** 8-max, ante 0.125bb from every player, taken from the stack (not on top). BTN opens 2.3bb, BB calls.
    The pot is 6.1bb = 610 chips (1bb = 100), with 37.7bb behind. No ante is posted postflop.
- **ICM, 4 turns** (2 players to the flop from a 6-max final table) Kh7d2c5s, Qs8s3s2d, Th9h6c2d, Ah9d4cJs.
  - exp_bench's 6-max final table: payouts 40/25/15/10/6/4. BTN 25bb opens 2.5bb, SB folds, BB 20bb calls.
  - **Ante:** a BB ante of 1bb, posted on top of the blind from the BB's own stack. The pot is 6.5bb = 65 chips
    (1 chip = 0.1bb). BB has 16.5bb behind, BTN 22.5bb, the others 30 / 14.5 / 40 / 12bb.
  - Ranges: exp_bench's BB defend / BTN open.
- **3-way:** not measured. Theta's 3-way solver (`multiway::Game`) has locks without any restart, and no edit path.
  A 3-way flop or turn at 0.05 % did not fit tonight's machine. It is the next step if edits matter there.
- Iteration counts are deterministic: the same bits on any thread count or load. They are the measure here. Wall
  times in `data/` were taken at a load average of 36-98 (`load.log`). They are paired (cold and head start back to
  back) but noisy: one ICM pair with equal iterations shows 1.84x. A subset re-timed under `scripts/bench.sh lock
  --quiet` is in `timed/`.

## Results (iterations to 0.05 % of the pot; ratio = head start / cold)

| case | head start | chip EV: median (min-max), 8 turns | ICM: median (min-max), 4 turns |
|---|---|---|---|
| bet size 75 -> 100 % | carry, clock 20 | **0.65x** (0.59-0.77) | 0.72x (0.64-0.92) |
| stacks +10 % | carry, clock 20 | **0.57x** (0.50-0.88) | 0.77x (0.58-**1.00**) |
| stacks -10 % | carry, clock 20 | **0.48x** (0.42-0.72) | 0.71x (0.50-**1.08**) |
| nodelock | Theta today (sums cleared, clock 10) | 0.72x (0.59-1.04) | 0.58x (0.53-0.62) |
| nodelock | GTOpen 1.62 (old average as 20 its, clock 20) | 0.63x (0.48-0.88) | 0.54x (0.50-0.72) |
| nodelock | keep everything (GTOpen before 1.62) | 2.44x (1.63-3.69) | 2.07x (1.25-2.33) |

Answers:
- Chip EV: every re-solve's game value is within **0.027 %** of the pot of the cold re-solve's (all methods). That is
  inside the 0.05 % target, as it must be in a zero-sum game, where the values of two ε-equilibria differ by at most
  their exploitabilities.
- Edits in chip EV: within 0.010 %.
- ICM is not zero-sum, so two solves that both meet the target can still differ more. The cold and head-start values
  there differ by up to 0.10 % (edits) and 0.17 % (locks, every method including Theta's current one). This is the
  spread between different ε-equilibria, not an error of the head start.
- `summary.md` has every spot. `first_gap_pct` is the exploitability right after the change:
  - locks: 0.7-8.7 % of the pot. No lock left the old answer within the target, so GTOpen's "no restart when the
    target still holds" never applied.
  - edits: about 100 %, because the average starts empty, so the first check reads a uniform strategy.

## What was built (branch theta-warm-resolve)

- **`theta-postflop` `warm::carry(old, new, clock)`** (`EDIT_CLOCK = 20`): GTOpen's edit head start in Theta's
  design.
  - It reuses `transfer`'s walk, which matches the two trees by action: fold, check and call alike, all-in with
    all-in, a bet with the nearest size on a log scale.
  - A new mode `pos_share`: new sizes that start from one old size share only its positive regret.
  - Regrets are scaled by the pot ratio, no sums are carried, and the clock is set.
  - It refuses another board, other ranges, a used new game, or an unsolved old one.
- **`warm::edit_refusal(old, new)`** (`EDIT_DEPTH_REACH = 2/3..=2`): the refusal rules. It returns None only where
  this note measured a gain. Refused:
  - an old spot with fewer than 20 iterations; a new game that has already iterated;
  - another board or other ranges;
  - a nodelock or a trusted read on the old spot;
  - payoffs (ICM) or bunching on either spot;
  - 16-bit or compact storage; a kernel other than the default DCFR;
  - a stack-to-pot ratio outside 2/3 to 2 times the old one.
- **`theta-study`**: a `postflop_solve` under the handle of an open, solved spot calls `spots::head_start` before the
  run.
  - CPU only, Theta's kernel; not after UPI changes or for a spilled spot.
  - It answers with `run.head_start` (what was carried, or `refused` and why). `THETA_HEAD_START=0` turns it off.
  - The old spot is already in memory at that point, so the head start costs no extra memory. `carry` walks the two
    trees once, in parallel at the top levels.
- **GPU path:** not enabled. A GPU solve (Metal / CubeCL) starts from the game's regrets and its clock
  (`gpu::GpuSolver::new` reads the game), so `carry` before a GPU solve should work as on the CPU. It was not
  measured, and the GPU agreement tests have not been run on a carried game. `head_start` refuses device gpu / both
  until a GPU agreement test (carried game: CPU and GPU within the usual tolerance after N iterations) and a timing
  exist.
- **`Game::restart_keeping(clock, keep)`** (solver.rs, additive): GTOpen's lock restart (the sums times `keep`, the
  clock moved back, and the pending restart replaced). Only the bench uses it. `settle` still calls
  `restart_averaging(10)`.
- Tests:
  - `crates/theta-postflop/tests/warm_resolve.rs`:
    - restart_keeping keeps the average and moves the clock, and it replaces a lock's pending restart;
    - carry into the same tree copies the regrets only;
    - new sizes share positive regret, and the pot scale is applied;
    - refusals;
    - the refusal rules;
    - a differential test: a turn with the stack +10 %, head start against cold, both at 0.2 %, values within the
      bound.
  - `crates/theta-api/tests/head_start.rs`: the API carries under the same handle, agrees with a cold solve, and
    refuses SPR 4 -> 12.
- Docs: `docs/USAGE.md` (mode section: "Edited spots start from the last answer").

## Flops

One flop, Ks7d2c, finished before the coordinator paused the sweep at 05:20 to free the machine for merge builds. Th9h6c
was stopped midway; it is the next run after 07:30 (`flops.sh`).
- Ranges: narrow (exp_bench's BB defend / BTN open, `THETA_RESOLVE_RANGES=narrow`).
- Pot and stacks: the 40bb chip-EV ones (ante 0.125bb from every player, from the stack).
- The light tree; 2 players to the flop (BTN vs BB from 8-max).

| spot | case | cold its | head start | its | its ratio | time ratio | gap after edit/lock % | dEV vs cold % pot (OOP, IP) | freq diff | final gap % |
|---|---|---|---|---|---|---|---|---|---|---|
| chip:Ks7d2c | base | 400 | | | | | | | | 0.0490 |
| chip:Ks7d2c | lock | 340 | theta10 | 0 | 0.00x | 0.00x | 0.0438 | 0.0051, 0.0051 | 0.001 | 0.0438 |
| chip:Ks7d2c | lock | 340 | gtopen20 | 0 | 0.00x | 0.00x | 0.0438 | 0.0051, 0.0051 | 0.001 | 0.0438 |
| chip:Ks7d2c | size | 360 | carry20 | 230 | 0.64x | 0.44x | 112.4644 | 0.0048, 0.0048 | 0.004 | 0.0467 |
| chip:Ks7d2c | stack+ | 450 | carry20 | 240 | 0.53x | 1.02x | 122.1991 | 0.0036, 0.0036 | 0.007 | 0.0485 |
| chip:Ks7d2c | stack- | 350 | carry20 | 190 | 0.54x | 0.38x | 101.0332 | 0.0069, 0.0069 | 0.003 | 0.0481 |

- Edits on the flop: 0.53x, 0.54x and 0.64x the cold iterations, the same as on the turns.
- The lock left the old answer at 0.044 % of the pot, inside the 0.05 % target, so neither restart needed an iteration.
  This is GTOpen's "no restart when the target still holds". Theta's `postflop_lock` always runs at least one chunk,
  and that chunk's `settle` clears the averages. The re-solve then costs about as much as Theta's restart elsewhere
  (0.6-0.8x of cold), where it could cost nothing.
  **Recommended follow-up (not built; study's lock.rs is being changed on theta-nodelock-parity):** measure the gap
  after the lock before the first chunk, and accept the lock (clear `restart_pending`) when the gap meets the target.
- Flop wall times are not usable: the load was 57-85 and the same solve ran at 0.4-0.8 s per iteration.

## Timing on a quiet machine

`timed.sh` ran under `scripts/bench.sh lock --quiet`, 4 chip turns at 10 threads (`timed/`).
- The machine never became quiet: load 29-47 after the 30-minute wait, so bench.sh marked the run noisy
  (`timed/run.log`, `timed/load.txt`).
- Iterations were identical to the 4-thread sweep, which confirms the counts are deterministic.
- Per-iteration cost, head start against cold: median 1.01x over the 36 edit pairs of the sweep (range 0.62-2.02x,
  which is noise). The head start's extra work is the `carry` walk, 0.003-0.3 s in `secs_prep`. So the iteration
  ratio is the time ratio.
- A quiet re-timing is still owed (coordinator: after 07:30).

## Files

- `README.md` (this file), `summary.md` (all rows), `data/*.jsonl` (raw), `load.log` (the load during the sweep),
  `timed/` (the bench-lock subset), `run.sh`, `timed.sh`, `analyze.sn`, `tests.log`.
- Code: `crates/theta-postflop/src/warm.rs` (`carry`, `edit_refusal`), `src/solver.rs` (`restart_keeping`),
  `examples/resolve_bench.rs`, `tests/warm_resolve.rs`; `crates/theta-study/src/spots.rs` (`head_start`),
  `spots/engine.rs` (`head_start_from`); `crates/theta-api/tests/head_start.rs`.
- Credit: GTOpen (Apache-2.0, github.com/MatthewPDingle/GTOpen) 1.62, PR #281: the recipe (by-action matching,
  positive-regret sharing, pot scaling, clock 20, no sums, the SPR gate). Re-implemented in Theta's `warm.rs`; no code
  was copied.
