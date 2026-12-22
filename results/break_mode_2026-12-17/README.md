> **Renamed Default mode (2026-12-17).** Home mode is now **Default mode** (`mode: "default"`, `accuracy.default_from_cache`; no `home` alias); the old names below stay as they were.

> **Renamed Fast mode (2026-12-17, after the merge).** Break mode is now **Fast mode**: `mode: "fast"` (CLI `--mode fast`),
> fast packs (`fast_pack`, `theta fast-pack`; the `mtt-40bb` pack keeps its name), `FAST_*` constants, the app text
> (Settings → Study mode, the postflop switch, the Packs dialog), `crates/theta-api/tests/fast_mode.rs` and
> `fast_pack.rs`. There is no `break` alias (theta is unreleased); a browser that stored the setting "break" reads it as
> "fast". Below, and in the scripts and `measure.json` of this folder, the old names stay as they were when it was
> measured (`measure.sn` passes `mode: "break"`: use `"fast"` to rerun it; the folder keeps its name).

# Break mode / Home mode and break packs (2026-12-17, slot a, branch theta-break-mode)

The spec (2026-12-17, docs/ROADMAP.md "Study speed"): on a tournament break fast answers (a few minutes at most),
at home exact ones. Built: the study mode (`mode: "break" | "home"` on `postflop_solve` and `nash`, CLI `--mode`,
app setting), Exact, and break packs (`break_pack`, `theta break-pack`). How to use it: docs/USAGE.md §15 "Break mode
and Home mode" and "Break packs"; code `crates/theta-study/src/mode.rs`, `packs.rs`, `spots.rs`
(`break_tree`, `continue_break`), `crates/theta-api/src/mode.rs`, `cache.rs` (pinned entries).

Files: [measure.sn](measure.sn) (the runs), [measure.json](measure.json) (every result: settings, both sides,
the node read), [measure.log](measure.log), [table.sn](table.sn) -> [tables.md](tables.md), [make_pack.sn](make_pack.sn)
(builds the built-in pack `crates/theta-study/data/packs/mtt-40bb.json`).

## Settings

- **Machine:** M3 Pro (5 P + 6 E cores), 18 GB, macOS 26.5.1; release build (fat LTO) of this branch (`new`) and of
  main 34fba2a before the change (`base`); every core; `THETA_CACHE=off`; run under `scripts/bench.sh lock --quiet`
  (load 2.2 at the start). One run per side. A `cargo check` ran for about 30 s during the first spot's Home run
  (srp_k72r home 53.9 s vs base 49.0 s with the same iterations): that one timing is a little high.
- **Postflop spots** (chip EV, no rake). **Ante:** the 40bb spots use GTO Wizard's library structure, 0.125bb from
  every player out of a 40.125bb stack (1bb in all, dead in the pot); the big-menu spot has no ante (pot 6bb).
  - `srp_k72r`: Ks7d2c, pot 6.1, 37.7 behind; BB (OOP) calls vs BTN (IP) 2.3bb open, ranges from GTO Wizard's 40bb
    library (`fixtures/gtow/preflop_lib_8max_40bb_regular_ante.json`, per hand class); flop 33 (raise all-in), turn 66
    (raise all-in), river 75 or all-in (raise all-in), cap 2 (the app's "Single-raised pot" preset). Node read: BTN
    after BB checks.
  - `3bp_a94r`: Ah9d4c, pot 19.9, 30.8 behind; BB 3-bets to 9.2 and BTN calls (same library); flop 25, turn 50,
    river all-in, raises all-in, cap 2 (the app's "3-bet pot"). Node read: BB's c-bet (root).
  - `turn_k72r4`: Ks7d2c4h, pot 10.1, 35.7 behind (after a flop b33 call; the flop ranges carried, an approximation
    for timing); turn 66, river 75 or all-in, raises all-in, cap 2. Node read: BB's turn decision (root).
  - `srp_big_menu`: Kh7d2c, pot 6, 97 behind (100bb, no ante), the app's default ranges; two sizes on every street:
    flop 33, 75; turn 33, 75; river 33, 75, all-in; raises all-in; cap 2. Node read: IP after a check.
  - Home = the call without a mode (accuracy 0.5 % of the pot, at most 1000 iterations). Break = `mode: "break"`
    (1.5 % of the pot or 60 s, simpler tree when the estimate says the full one would not make it).
- **Preflop spot** `mtt_icm_8max`: `nash`, enumerated, 8 players, stacks 30/25/20/40/15/35/22/18bb (BB 100 chips),
  SB 50, **BB ante 1bb posted after the blind, from the stack** (`bb_blind_first`), tree 2.2bb open or all-in
  (`simple`), MTT ICM (`mtt_icm`, 22 players at other tables with 26bb each, 17 paid: 22.5, 15, 10.5, 8, 6.5, 5.4, 4.5,
  3.8, 3.3, 3.0, 2.8, 2.7, 2.6, 2.5, 2.4, 2.3, 2.2 % of the pool). Home 300 iterations, Break 150.

## Break vs Home

| spot | mode | wall s | iterations | exploitable (% pot) | tree | BB / BTN value (bb) |
|---|---|---|---|---|---|---|
| SRP K72r flop 40bb | Home | 53.9 (base 49.0) | 150 | 0.48 | 2.5 GB | 1.910 / 4.190 |
| | Break | **31.1** | 77 | **1.32** | same tree | 1.915 / 4.185 |
| 3BP A94r flop 40bb | Home | 6.3 | 62 | 0.31 | 0.5 GB | 12.208 / 7.692 |
| | Break | **4.5** | 40 | **0.84** | same tree | 12.209 / 7.691 |
| SRP K72r turn 40bb | Home | 0.22 | 77 | 0.44 | 16 MB | 3.873 / 6.227 |
| | Break | **0.16** | 50 | **1.03** | same tree | 3.872 / 6.228 |
| SRP K72r flop 100bb, 2 sizes every street | Home | 169.3 | 433 | 0.46 | 3.3 GB | 3.355 / 2.645 (OOP / IP) |
| | Break | **29.1** | 150 | **1.28** | **simplified**: turn bet 33 (was 33,75), river 33, all-in (was 33,75,all-in) | 3.308 / 2.692 |
| 8-max MTT ICM preflop | Home | 3.8 | 300 | 0.33 | - | (EVs below) |
| | Break | **1.9** | 150 | **1.59** | - | |

(The SRP K72r 40bb Break run above reported `simplified: "the same sizes"`: every level left this already small tree
as it was. That flag was a bug, fixed after the run: such a level is no simplification, so the solve stays
continuable by Exact. The numbers are the same: the tree solved was the call's own.)

Main actions, Break minus Home (frequency in percentage points, EV of the action for the player to act, bb):

| spot | node | action | Home | Break | diff | Home EV | Break EV | diff |
|---|---|---|---|---|---|---|---|---|
| SRP K72r flop | BTN after check | check | 0.7 % | 2.4 % | +1.7 | 5.634 | 5.491 | -0.144 |
| | | b33 | 99.3 % | 97.6 % | -1.7 | 5.453 | 5.479 | +0.026 |
| 3BP A94r flop | BB c-bet | check | 1.5 % | 5.1 % | +3.7 | 11.282 | 11.463 | +0.180 |
| | | b25 | 98.5 % | 94.7 % | -3.8 | 12.354 | 12.385 | +0.031 |
| SRP K72r turn | BB | check | 87.3 % | 85.2 % | -2.1 | 3.524 | 3.511 | -0.013 |
| | | b66 | 12.7 % | 14.8 % | +2.1 | 6.271 | 5.951 | -0.321 |
| big menu flop 100bb | IP after check | check | 20.5 % | 26.1 % | +5.6 | 2.830 | 3.009 | +0.179 |
| | | b33 | 72.4 % | 54.2 % | -18.2 | 3.833 | 4.059 | +0.226 |
| | | b75 | 7.1 % | 19.7 % | +12.6 | 4.356 | 4.401 | +0.046 |
| MTT ICM preflop | UTG (30bb) | fold / open 2.2bb | 81.7 / 18.3 % | 82.3 / 17.7 % | ±0.6 | seat EVs within 0.002 % of the pool | | |

Actions played 0.0-0.1 % of the time (the all-in overbets) have EVs that move by 0.6-4.7bb between the two: an EV
nobody reaches is not converged at either accuracy. Every table with all actions: [tables.md](tables.md).

What it says:

- **Break saves 30-45 % on trees that are already study-sized** (the app's presets: 31 s vs 49-54 s on a 40bb SRP
  flop, 4.5 vs 6.3 s on a 3-bet-pot flop) at 0.8-1.3 % of the pot: frequencies within 2-4 points, range values within
  0.005bb. The big win is on **big trees**: 29 s instead of 169 s (5.8x) for two sizes on every street, because Break
  dropped the turn's and river's second size. That is a different tree, and its flop strategy moves accordingly (b33
  72 -> 54 %, b75 7 -> 20 %: the flop shifts toward the big size when the turn can no longer bet big): Break says
  so in the answer ("simpler tree: ..."), and Exact gives the full tree's answer.
- **Preflop:** 150 iterations halve the time at 1.6 % of the pot on this MTT spot (EVs within 0.002 % of the prize
  pool, opens within 0.6 points). Fictitious play is uneven: 100 iterations gave 3.4 %, 120 gave 2.6 %, 200 gave 1.0 %;
  on 6-max 25bb chip EV (bench `nash6`) 100 gave 2.5 %, 150 0.45 %, 200 0.09 %. 150 is the smallest count inside the spec's
  1-2 % on both.
- **Instant answers come from break packs,** not from Break mode: a spot solved overnight is answered from the cache in
  well under a second (the reopen of a 40bb SRP flop's 16-bit tree takes about 4 s in the app), at Home accuracy.

## Accuracy contract (principle 8): Home is unchanged

- **Home answers are identical to main's:** every spot above solved by this branch's Home and by main 34fba2a gives
  the same JSON answer, every number (`table.sn`: game values, exploitability, best responses, iterations, the root
  node with every action and hand class, the node read; and for `nash` EVs, exploitability and every node): 5 of 5
  identical. `crates/theta-api/tests/break_mode.rs` checks the same in the suite (a call with `mode: "home"` and one
  without give the same answer), and the golden tests' recorded outputs of every existing case are unchanged (only the
  operation list / schemas, which gained `mode`, `time_limit`, `save_precision` and the `break_pack` operation, were
  re-recorded, plus the new cases `study_modes`, `help_break-pack`, `break_pack_list`).
- **Exact = Home, bit for bit:** Home on a Break solve's handle continues it with the same chunks and checks a Home
  solve from scratch goes through; the test compares the whole answer with a fresh Home solve (equal JSON).
- **Break reports its real exploitability:** the `accuracy` block is the solve's own measured best-response gain
  (postflop: `exploitability_pct`; preflop: the largest player's gain over the blinds and antes, under ICM valued at
  the table's average value of a chip).

## Break packs

- Built-in `mtt-40bb` (26 spots): SRP and 3-bet pot on theta's 12-flop subset each, plus 8-max push/fold at 10 and
  15bb (chip EV, 1bb BB ante blind first).
- **Disk:** an exact `.theta` save of a 40bb SRP flop with these ranges is 1.8 GB; pack entries are kept with 16-bit
  strategies (`save_precision: strategy16`): 485 MB. Reopened, the BTN's c-bet node agreed with the exact tree to
  3e-7 in frequency and 4e-5bb in EV (the 0.008 % all-in: 0.014bb); a lock on the reopened spot solves. A 25-flop
  pack would have been about 14 GB; 12 flops keep the default at 4.3 GB.
- Pinned entries are never evicted by the cache's 2 GB limit and do not count toward it; they are removed by
  `break_pack clear` or `theta cache clear`, and are misses after theta is rebuilt (every cache entry is).

### Pack run (`theta break-pack run mtt-40bb`, this branch with the fix, every core, a fresh cache folder)

- 26 of 26 spots solved in **481 s (8 min)**, none failed; **4.3 GB** pinned (`du` of the cache folder: 4.1 GiB).
- SRP flops 17-76 s each (median about 33 s; 0.37-0.48 % of the pot), 3-bet-pot flops 2-6 s (0.32-0.47 %), the two
  push/fold spots about 2 s.
- Then a Break question about the first spot (`theta call postflop_solve` with the pack spot's arguments and
  `mode: "break"`, a new process): **3.4 s** in all, the answer "Break mode: answered by the exact (home) solve from
  the cache, accurate to 0.48 % of the pot" (most of it is reopening the 16-bit tree; the Break solve of the same
  spot would take about 30 s, the Home solve about 50 s).

## Defaults chosen here (the owner's call; listed in the report as questions)

1. Break's postflop target **1.5 % of the pot** (spec: "about 1-2 %"); the solve stops at the first check at or
   below it (measured 0.8-1.3 %).
2. **60 s time limit** per Break postflop solve; when it is hit the answer says "time limit reached before the target"
   with the accuracy it got. Simplify the tree when theta's estimate to the target is over **20 s** (a third of the
   limit; the estimate was about 2x optimistic at 1.5 %: 6.4 s estimated, 14 s real on the app's SRP preset at 100bb).
3. Simplification order: at most 2 bet sizes everywhere, 1 raise size, cap 3; then 1 size on the turn and river;
   then 1 everywhere (the middle size; all-in kept). The flop keeps its sizes longest.
4. Preflop Break: **150 iterations** (enumerated), **250,000 deals** (Monte Carlo); FGS depth and every equity model
   unchanged (Break never changes the question).
5. Built-in pack: 40bb BTN vs BB with GTO Wizard's library ranges (chip EV), 12 flops per pot type, the app's preset
   sizes. A pack answers only the same board text (no suit-equivalent lookup yet).

## App check

The web app on this branch (fast-test `theta-server`, headless Chrome driven over CDP, 1500x1000, light theme): with
Settings → Study mode = Break, the default postflop spot (Kh7d2c, 100bb, "Single-raised pot") solved with the line
"Break · accurate to 1.0 % of the pot" and an Exact button under Solve; Exact turned it into "Home · accurate to 0.47 %
of the pot". Packs… listed `mtt-40bb` (0 of 26 ready in a fresh cache) with Run pack, Clear and an Open per spot.
