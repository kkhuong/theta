# Settled-root check: reports and Play reviews (2026-12-18, slot b, branch theta-settled-root)

Kevin's task (approved 2026-12-18): quick flop reports and Play reviews keep solving until the root frequencies
settle, or flag them as unsettled; until now both stopped on the exploitability target (or a time limit) alone.
Evidence: `results/report_flops44_btn_bb_40bb_2026-12-18` (every flop stopped at 62-120 iterations, BB leading 52 %
where GTO Wizard leads 0 %) and Play reviews graded against a one-iteration solve.

**Ante structure.** Reports: GTO Wizard library spot MTTGeneral, 8-max, 40.125bb, **ante 0.125bb from every player,
from the stack** (1bb dead), BTN opens 2.3bb (the fixture's preflop line F-F-F-F-F-R2.3-F-C; the 44-flop README said 2bb), BB calls; flop pot 6.1bb (610 chips, 1bb = 100), 37.7bb behind. Play
replay: 40bb, **live ante: a 1bb big-blind ante posted after the blind, from the stack** (pot 2.5bb preflop).

Machine: M3 Pro, shared all afternoon with two or three other agents' test suites (load average 50-120); every wall
time here is under that load, so the cost is given in iterations too (those do not depend on the load).

## Update, evening: reports that converge (Kevin's decision 2026-12-18)

Kevin: "make sure things converge well in flop reports since people use it to study". Two changes to
`postflop_report`, and the six-flop comparison run again on a quiet machine (load 1-13, 11 threads, fast-test build):

1. **Adaptive cap.** With the check on (the report default) a flop now solves until its first decisions settle:
   `max_iterations` (default 6000; 3000 in the run below) and `time_limit` (default 3600 s a flop; 1800 below) are
   only a safety net, and every row has
   `iterations` and `seconds`. With `settle: false` the old 300 stays. The app's report form: Max iterations 0 = auto
   (the default; a new saved key, so the old saved 300 does not carry over).
2. **IP can raise a lead.** New report argument `lead_raise` (default "55"): where the spot's IP flop raises have no
   sized raise (only all-in, as in the 44-flop `req.js`, or none, as in the standard sizes), IP gets a raise of 55 %
   of the pot after calling against OOP's lead, later raises all-in (`"55,a | a"`). GTO Wizard's library tree for
   this spot raises 33 % or 55 % of the pot after calling plus all-in (the fixtures show it for BB's raise against a
   c-bet: `X-R1.2` -> R4 = 33 %, R5.9 = 55 %, all-in; the BTN-against-a-lead node is not in the fixtures). A spot
   whose IP raises have a size is left as it is; `lead_raise: ""` keeps the tree as given.

Run: `report.sh THETA auto 11` -> `six/report_auto.json` (`six/req_auto.json`; accuracy 1.5 %, the report's own
cap, the lead raise). Ante 0.125bb from every player, from the stack; BTN opens 2.3bb (the fixture's preflop line;
the 44-flop README said 2bb), pot 6.1bb, 37.7bb behind.

**BB's first action, check %:**

| Flop | old (jam-only tree, 1.5 %) | new rule, jam-only tree, cap 300 | **now: adaptive cap + lead raise** | GTO Wizard |
|---|---|---|---|---|
| Ks7d2c | 38.8 (120 it) | 37.4 (283, settled) | **86.7** (2483 it, settled) | 100 |
| Ah9d4c | 59.1 (62) | 71.4 (300, unsettled) | **99.8** (383, settled) | 100 |
| Qs8s3s | 46.9 (96) | 74.9 (300, unsettled) | **89.9** (683, settled) | 100 |
| QsQd5c | 45.2 (120) | 45.2 (300, unsettled) | **64.3** (1283, settled) | 100 |
| Th9h6c | 56.6 (62) | 82.2 (300, unsettled) | **95.9** (3000, cap: unsettled, BTN's split still moving 16.8 pts) | 99.6 |
| 6d5c4h | 36.9 (77) | 38.1 (300, unsettled) | **46.7** (1483, settled) | 53.3 |

**BTN after BB checks** (check / b20 / b33 / b75 %; GTO Wizard: check / b20 / b33 / b55 + b83 + b125):

| Flop | now | GTO Wizard |
|---|---|---|
| Ks7d2c | 0.0 / 3.6 / 81.2 / 15.2 | 9.0 / 57.6 / 32.3 / 1.2 |
| Ah9d4c | 0.0 / 36.0 / 38.9 / 25.1 | 0.0 / 44.3 / 35.6 / 20.1 |
| Qs8s3s | 0.0 / 58.3 / 32.8 / 8.9 | 29.6 / 30.3 / 20.8 / 19.3 |
| QsQd5c | 0.0 / 0.1 / 88.7 / 11.1 | 0.2 / 77.9 / 21.2 / 0.7 |
| Th9h6c | 6.0 / 88.1 / 2.6 / 3.3 | 46.5 / 12.9 / 13.3 / 27.4 |
| 6d5c4h | 35.0 / 1.7 / 47.6 / 15.6 | 52.2 / 0.9 / 9.8 / 37.1 |

**BB's EV at the root, % of the pot** (theta: reach x matchups, the report's `oop.ev` / 610; GTO Wizard: the
fixture's per-combo EVs weighted by BB's range, so the weighting differs slightly):

| Flop | old | now | GTO Wizard |
|---|---|---|---|
| Ks7d2c | 31.1 | 30.9 | 33.1 |
| Ah9d4c | 22.9 | 22.8 | 24.0 |
| Qs8s3s | 34.4 | 34.6 | 36.1 |
| QsQd5c | 30.0 | 29.8 | 32.3 |
| Th9h6c | 36.6 | 36.9 | 38.1 |
| 6d5c4h | 49.8 | 49.5 | 49.3 |

How close theta's reports now are:
- **BB's lead** is right on four of six flops (Ah9d4c 99.8 % check against 100; Th9h6c 96 against 99.6; Qs8s3s 90
  and Ks7d2c 87 against 100) and on 6d5c4h (47 against 53). QsQd5c still leads 36 % (GTO Wizard 0 %). Before: 41-63 %
  leads everywhere. The lead raise did most of it (a lead IP could only answer all-in was a free block bet); the
  adaptive cap let the flops get there (383-2483 iterations where the old rule stopped at 62-120).
- **BTN's c-bet sizes** still differ: theta's tree has b20 / b33 / b75 (no b55, b83, b125), so mass that GTO Wizard
  puts in b55 / b83 lands in b33 / b75, and BTN almost never checks back (GTO Wizard checks 30-52 % on Qs8s3s, Th9h6c,
  6d5c4h). Expect this from the smaller menu; a report tree with GTO Wizard's sizes is the next step for that.
- **EVs** are within 1.1-2.5 % of the pot of GTO Wizard's (theta slightly lower for BB, again the smaller menu and
  the different weighting); 6d5c4h within 0.2.
- **Cost**: the six flops took 4,650 s (77 min; 2483 / 383 / 683 / 1283 / 3000 / 1483 iterations, 1537 / 239 / 123 /
  479 / 1364 / 909 s a flop) against 1,554 s for the old report under heavy load (537 iterations): about 17x the
  iterations; per flop 2-25 minutes on this Mac at 11 threads (fast-test build, not a timing run). Settling a flop's
  first decisions on this tree takes hundreds to thousands of iterations; a 44-flop report at these settings would
  take about 9-10 hours.
- Th9h6c ended unsettled at the run's 3000-iteration cap: BTN's b20 / b33 split after a check (near-equal values)
  wobbled at 800-1100 iterations and then drifted (b20 70 -> 90 % from 1,000 to 3,000). Its long solve
  (`traces_lead_Th9h6c.json`, the report tree with the lead raise, 6,000 iterations, 0.002 % of the pot) settles at
  **4,883 iterations**, 0.3 points from the 6,000-iteration answer; the capped report's answer (BB 95.9 % check, BTN
  6 / 88 / 3 / 3) was already within 2.6 points of it. So the safety cap is now **6,000 iterations and 3,600 s a
  flop** (about 2,200 s for Th9h6c at 11 threads here): all six flops settle under it. The converged Th9h6c: BB checks
  96.3 % (GTO Wizard 99.6), BTN 5.6 / 90.7 / 0.3 / 3.3.
- Not run: the 44-flop report at these settings (about 9-10 hours on this Mac; a night's run when the machine is
  free: `report.sh`-style request with `"flops": "flops44"`, no `max_iterations`).

## What was built

- **theta-postflop `settle`** (new file, safe code): `Settle` records, at every exploitability check, the *tracked
  decisions'* range-weighted action frequencies (each action's share of the acting player's range: the root, and
  the in-position player's first decision after a check, `r:0:c`, the two a flop report shows) and says whether the
  solve is **settled**:
  - at least `min_iterations` (100) iterations, and
  - over the **last half of the solve** (`span` 0.5: every check from the latest one at or before half the
    iterations so far, at least `checks` = 3 checks) every tracked action's frequency stayed within **`band_pp` = 5
    percentage points** (largest minus smallest), and
  - the spike guard did not call the latest check a spike (`convergence`; a spiking check is also left out of later
    windows).
  - Last-iterate modes (low_memory, compact): each check's frequencies are first the mean of the last `smooth` = 3
    checks (the last iterate oscillates from check to check).
  - `Settle::due` lets a loop that checks more often (Play: every 10 iterations) take its snapshots on theta's
    default spacing (a quarter of the iterations so far, 10 to 50), so the window means the same there.
- **theta-study** (`settle.rs`, `spots.rs`): `postflop_solve` takes `settle` (true / false / thresholds object;
  **default false**). With it the loop stops at its target only when also settled, else goes on to `max_iterations` /
  `time_limit`; a solve that stops there unsettled carries `settle_warning` (top level and `run`: kind, movement_pp,
  band_pp, span, iterations, limit) and a text line; `run.settle` has the verdict, thresholds, tracked decisions,
  `target_iteration` and every check's frequencies (`history`); the job progress adds `settle`. Every storage (f32,
  16-bit, low_memory, compact) and the GPU (it reads the strategy the GPU writes back after each chunk), Pio's
  algorithms too (UPI readers). Re-solves of an open spot (locks, play as model, trust) keep the spot's `settle`.
  Off, the solve is bit for bit what it was (no new keys; golden `postflop_report_settle_off` below).
- **postflop_report** (and `report_queue`, `postflop_best_size`, the app's Flop report, which call it): `settle`
  **default true** in the report's spot. Each row adds `settled` and `root_movement_pp` (and `settle_warning` when
  unsettled; with a villain model its solve again must have settled too); the report adds `unsettled_flops` and a
  text line. `"settle": false` in the spot gives the old report exactly.
- **Play** (theta-play `exact.rs`, `flop.rs`, `session.rs`): every postflop solve (flop depth-limited, safe re-solve,
  turn and river exact) runs the check (default thresholds) inside its existing cap (theta's thinking time, 85 % of
  `time_ms`, or fixed `iterations`); each solve's recipe stores `settled` / `movement_pp` (a rebuild from the recipe
  stops at the same iteration). A review against an unsettled solve is `settled: false`, `verdict: "unsettled"`,
  EV loss and counted loss 0 (frequencies and EVs still shown); `stats.unsettled_decisions` counts them; they are
  out of the EV loss and the biggest mistakes. Preflop (blueprint) decisions are always graded; old sessions keep
  their grades (`settled` defaults to true).
- **App**: an amber **Unsettled** badge with the numbers in its tooltip (no prose): on a report's flop ("Moved 8.9
  pts · Band 5 pts · 300 it") and "N unsettled" next to the "Every flop" heading; on a Play review decision instead
  of its verdict ("Moved 50.6 pts · Not graded") and an "Unsettled" count in Session; after the accuracy line of a
  postflop solve run with `settle`.
- Docs: USAGE §9 "Settled-root check", the report bullet, §18 Play; GUI.md; reference/play.md; ROADMAP;
  `docs/operations.md` regenerated.

## The metric and the thresholds, from data

`trace.sh` solves one flop of the report spot (`spot.sn`: the report tree of the 44-flop folder's `req.js`, ranges of
the six GTO Wizard fixtures merged so every flop has the whole preflop range) far past the report's target with the
check recording only (band 100), so every check's first-decision frequencies are in `traces/*.json`. `analyze.sn`
replays any rule over them (the same window as the code) and says where a 1.5 % report would have stopped and how far
its frequencies then were from the long solve's last ones (`err`, percentage points, worst action of the two
decisions).

| Flop | long solve | old rule: stops at | err there | first iteration with err ≤ 5 / 3 / 2 pp for good |
|---|---|---|---|---|
| Ks7d2c | 983 it, 0.019 % | 120 | 6.6 | 187 / 283 / 333 |
| Ah9d4c | 600 it, 0.060 % | 62 | 20.4 | 383 / 483 / 483 |
| Qs8s3s | 600 it, 0.079 % | 96 | 34.0 | 333 / 383 / 433 |
| Th9h6c | 600 it, 0.132 % | 62 | 33.6 | 533 / 583 / 583 |
| QsQd5c | 600 it, 0.061 % | 120 | 21.1 (BTN's b20 41 -> 19 %) | 383 / 483 / 533 |
| 6d5c4h | 600 it, 0.038 % | 77 | 19.1 (BTN's b20 26 -> 10 %) | 433 / 483 / 533 |
| AcTd6h | 333 it, 0.120 % | 120 | 5.9 | 150 / 187 / 233 |

What the traces show:
- **The old stops were far from theta's own answer**: 6-34 points on the first decisions (Th9h6c: BB checks 57 % at
  62 iterations, 90 % at 600; Qs8s3s: 47 % -> 81 %).
- **DCFR's average drifts slowly and steadily**, roughly linearly in log-iterations: Ah9d4c's BB check went 59 -> 64 ->
  71 -> 80 % at 62 / 120 / 283 / 600 iterations. Consecutive checks move by under a point late in a solve, so a rule
  on consecutive checks (or on a fixed number of checks, which late in a solve are 50 iterations apart) passes a steady
  drift. A window in
  log-iterations measures the drift's rate: what moved by B points over the last half of the solve is, on a log
  scale, still moving at about B / ln 2 points per e-fold. Hence `span` 0.5.
- **The band**: on the flop that settles inside a report's 300 iterations (Ks7d2c) band 5 stops at 283 iterations
  with the frequencies 2.5 points from the 983-iteration answer; band 4: 333 it, 1.9 points; band 3: 483 it, 0.8;
  band 2: 683 it, 0.2. Every old stop moved 10-50 points over its last half (caught by any band up to 10). 5 points
  is the loosest band that keeps the settled answer within about 3 points of where it is heading, at the lowest cost;
  stricter bands roughly double the iterations per point.
- **The floor**: 100 iterations (the 44-flop report stopped at 62-120); the window itself already needs a check at or
  before half the iterations, so the floor matters only for small, fast trees (the turn toy of the tests settles at
  its floor, 120 iterations, target met at 30).
- **Smoothing (last-iterate modes)**: the toy turn in low_memory / compact moves 1.7-1.8 points over its window with
  3-check smoothing at 120 iterations (f32: 0.95; `tests/settled_root_gpu.txt`); without smoothing its last iterate
  swings by several points from check to check.
- Same rule on the GPU: the GPU writes its strategy sums (or parked regrets) back into the game after each chunk; the
  test `on_the_gpu` (CPU vs GPU, f32 / low_memory / compact) settles both, final frequencies within 2 points.

## Six GTO Wizard library flops: old rule vs new rule vs GTO Wizard

`report.sh` (`postflop_report`, flops Ks7d2c, Ah9d4c, Qs8s3s, QsQd5c, Th9h6c, 6d5c4h; accuracy 1.5 %, max_iterations
300, threads 4-5): `six/report_old.json` (`settle: false`) and `six/report_new.json` (default). The "long" column is
the trace above (600-983 iterations). GTO Wizard's numbers are its library's (`fixtures/gtow/`); its tree differs
(BTN has b20 / b33 / b55 / b83 / b125 after a check, and raise sizes over a lead), so judge direction and magnitude.

**BB's first action, check %** (lead = 100 - check; the lead is b33 in both trees):

| Flop | old (iterations) | new (iterations, settled?) | long | GTO Wizard |
|---|---|---|---|---|
| Ks7d2c | 38.8 (120) | 37.4 (283, settled) | 34.8 (983) | 100 |
| Ah9d4c | 59.1 (62) | 71.4 (300, unsettled, 5.7 pts) | 79.5 (600) | 100 |
| Qs8s3s | 46.9 (96) | 74.9 (300, unsettled, 14.8) | 80.9 (600) | 100 |
| QsQd5c | 45.2 (120) | 45.2 (300, unsettled, 10.9) | 41.7 (600) | 100 |
| Th9h6c | 56.6 (62) | 82.2 (300, unsettled, 11.6) | 90.2 (600) | 99.6 |
| 6d5c4h | 36.9 (77) | 38.1 (300, unsettled, 5.5) | 38.7 (600) | 53.3 |

**BTN after BB checks** (check / b20 / b33 / b75 %; GTO Wizard: check / b20 / b33 / b55 + b83 + b125):

| Flop | old | new | GTO Wizard |
|---|---|---|---|
| Ks7d2c | 1.2 / 32.1 / 50.9 / 15.8 | 0.2 / 29.2 / 55.5 / 15.1 | 9.0 / 57.6 / 32.3 / 1.2 |
| Ah9d4c | 0.5 / 38.5 / 39.6 / 21.0 | 0.2 / 33.4 / 41.5 / 25.0 | 0.0 / 44.3 / 35.6 / 20.1 |
| Qs8s3s | 1.9 / 51.2 / 38.2 / 8.6 | 0.2 / 61.7 / 26.5 / 11.6 | 29.6 / 30.3 / 20.8 / 19.3 |
| QsQd5c | 0.9 / 40.0 / 51.5 / 7.5 | 0.1 / 27.1 / 61.6 / 11.3 | 0.2 / 77.9 / 21.2 / 0.7 |
| Th9h6c | 10.2 / 53.0 / 28.4 / 8.1 | 11.6 / 64.0 / 14.9 / 9.5 | 46.5 / 12.9 / 13.3 / 27.4 |
| 6d5c4h | 29.8 / 26.4 / 30.2 / 11.8 | 29.4 / 18.5 / 41.4 / 9.7 | 52.2 / 0.9 / 9.8 / 37.1 |

Reading:
- On **Ah9d4c, Qs8s3s and Th9h6c** the old report's big BB leads (41-53 %) were unconverged: theta's own answer
  heads to GTO Wizard's (check 80-90 % at 600 iterations and still rising). The new rule solves on (to 300) and flags
  them unsettled: direction right, magnitude still short at the cap, and the report says so.
- On **Ks7d2c and QsQd5c** (and 6d5c4h, where GTO Wizard leads 47 % and theta 61 %) the lead is theta's converged answer in this tree (Ks7d2c: 61 % at 120 iterations,
  65 % at 983, 0.019 % of the pot), not a convergence artefact. Likely cause, the tree: after BB's lead the report
  tree lets BTN raise only all-in (37.7bb into 8.1bb), so a small lead cannot be punished; GTO Wizard's tree gives
  BTN raise sizes. `traces_ipraise_Ks7d2c.json` (`trace.sh ... Ks7d2c 0.02 400 6 _ipraise bets=...`: BTN may raise 50 % or all-in over the lead, everything else the same; 3.4 GB tree): BB checks 57 % at 62 iterations, 68 % at 120, 81 % at 283, **84 % at 400** (0.15 % of the pot) and still rising, against 35 % converged in the jam-only tree. The tree, not the stopping rule, makes the Ks7d2c lead.
  So the 44-flop report's "BB leads 52 %" was two problems: unconverged flops (now flagged or solved on) and a tree
  that cannot answer a lead.
- BTN's c-bet sizes: theta's tree has no b55 / b83 / b125, and with BB leading its strong hands the checking range
  differs; no conclusion beyond direction (more checks on Th9h6c and 6d5c4h, as in GTO Wizard).

**Cost of the check** (report at 1.5 %, cap 300): old 537 iterations in all (62-120 per flop), 1,554 s; new 1,783
iterations (283 on the settled flop, the cap of 300 on the five unsettled ones), 3,282 s: **3.3x the iterations,
2.1x the wall time** (each flop also builds its tree and reads its nodes; the two runs had different loads). A flop
that settles costs about 2.4x its old stop here (Ks7d2c 120 -> 283). Five of six flops hit the 300-iteration cap
unsettled: on this tree the first decisions are still moving 5-15 points over the last half at 300 iterations.
`max_iterations` 600-1000 would settle more of them (Qs8s3s's move over its last half: 14.8 points at 300, 8 at 600).

**Should every solve check? No, not by default.** At `postflop_solve`'s default target (0.5 % of the pot) the traces
reach the target at 150-187 iterations; with the check Ks7d2c stops at 283 (+51 %) and the other three run to their
cap (600 here, 1000 by default: 3-6x). At 0.3 % three of four flops are still 7-11 points from where their first
decisions are heading. So the check is a real cost for an answer a user asked for at a given accuracy, and it stays
an option (`settle: true`), default on where the frequencies are the product (reports, Play reviews). A candidate
for later: on in Fast mode (1.5 % or 60 s, the report's regime), measured first.

## Play: the unconverged review replayed

`play_replay/replay.sh` with the example `replay_review` (`cargo run --profile fast-test -p theta-play --example
replay_review -- '<settings>' SEED HAND MOVES`): hand 10 of session p44af7ff43200 (2026-12-18 03:46; 40bb, live
ante, seed 20261218, theta's thinking 1 s): theta (button, 6s5d) limps, the human (big blind, 7c3s) checks, checks the
flop 9h3d3c (trips), theta bets, the human folds. The stored review: the flop solve ran **1 iteration** (4.1 s, the
equity matrix took the budget; 141 % of the pot), uniform 25 % frequencies, the check "in mix" with 9.9 bb EV loss and
the fold "in mix" with **19.7 bb** EV loss (the all-in "best" at +19.7 bb in a 4bb pot).

| Replay | flop solve | flop check | flop fold vs bet |
|---|---|---|---|
| stored (before) | 1 it, 141 % | in mix, 9.9 bb lost, freqs 25/25/25/25 | in mix, 19.7 bb lost, 25/25/25/25 |
| `iterations: 1` | 1 it, 141 % | **unsettled**, not graded | **unsettled**, not graded |
| `time_ms: 1000` (as stored) | 1 it, 141 % (2.4 s: the equity matrix alone outlasts the budget) | **unsettled**, not graded | **unsettled**, not graded |
| `time_ms: 10000` (default) | 10 it, 11.9 % (9.2 s, load ~100) | **unsettled**, not graded | **unsettled**, not graded |
| `iterations: 1500` | **240 it, 0.16 %, settled** (moved 4.2 pts over its last half) | in mix (check 66 %, bet 2.2bb 34 %), 0.03 bb | **mistake, 4.80 bb** (theta raises trips 99.8 %; its bet was 2.2bb here) |

Session stats in the three short replays: 2 unsettled decisions, EV loss 0 (was 29.6 bb); with room to solve, 0 unsettled and 4.8 bb (the fold of trips). On this machine under load even the default 10 s gave the flop solve only 10 iterations, so the review is flagged, not graded: the check does what it should, and a quieter machine (about 19 ms an iteration, `results/play_2026-12-14.md`) settles within the budget. Files:
`play_replay/out/*.json` (decisions, solves, stats).

## Goldens (key by key: `goldens/*.diff.txt`, from `golden_diff.sn` OLD NEW)

Answers of solves without the check are unchanged: every `postflop_solve`, locks, UPI, multiway, saves and study
golden passes as it was. Re-recorded (Kevin's OK in the task: reports and reviews change by design):
- `postflop_report` (28 added, 549 changed): the case's spot (accuracy 5 %, max_iterations 25) now runs every flop to
  its cap of 25 (was 10-20) and flags it; added `settled`, `root_movement_pp`, `settle_warning`, `unsettled_flops`,
  `spot.settle`; changed: iterations, frequencies, EVs and `in_short` from the longer solves.
- `postflop_report_queue` (10 added, 224 changed): the same report through the queue.
- New case `postflop_report_settle_off`: the first step with `"settle": false`: identical to the old golden but for
  the added `spot.settle: false` (`goldens/postflop_report_settle_off_vs_old.diff.txt`: 1 added, 0 changed).
- `spot_fingerprint` (7 changed): a report's spot now includes `settle: true`, so its fingerprint changed.
- `play_session` (19 added, 48 changed): theta's play is identical (no table, log or strategy changed); the three
  postflop decisions (fixed 30 iterations: under the floor) are now `unsettled` with no EV loss (was best / mistake
  3.69 bb / mistake 1.40 bb); totals and biggest mistakes lose those; added `settled`, `movement_pp`,
  `unsettled_decisions`.
- `play_stateless_rules`, `play_tournament` (5 / 10 added): `unsettled_decisions` only.
- theta-cli: `ops_json` (the `settle` property in postflop_solve's schema, report schema text), `play_quit`
  (`unsettled_decisions`).

## Tests

- theta-postflop `settle` (10 unit tests: settles, floor, drift caught by the last-half window, smoothing and
  spikes, two decisions and shapes, snapshot spacing, range frequencies, validation); theta-study `settle` (2).
- theta-api `tests/settled_root.rs`: a spot that settles (past its target, same checks up to the old stop, off =
  unchanged), one that does not (flagged at the iteration cap, at a band nothing holds, at a time limit), every
  storage (f32, 16bit, low_memory, compact), reports (flagged rows, settled rows, `settle: false` = old), and
  `on_the_gpu` (`--features gpu`; output `tests/settled_root_gpu.txt`).
- theta-play `reviews_are_graded_only_against_settled_solves`: 20bb, 3 hands; fixed 30 iterations: every postflop
  review unsettled, no EV loss, counted in stats; at most 1500: graded (3 of 3; 25 s under load).
- `scripts/test-affected.sh main` in the slot: all pass but 11 theta-api / theta-website tests that refused a tree
  over "half the memory available" (89-385 MB available while this work's 3 GB solves and other agents' suites ran);
  every one of them a Monte Carlo or postflop tree refused by that limit, none touching the check; the merge gates run the whole suite again.

## Not done

- (Superseded by the evening update above: reports now solve until settled under a 6,000-iteration / 3,600 s safety
  cap, and the app's form defaults to auto.)
- Timings with `scripts/bench.sh` (night window only); the costs above are iteration counts plus wall time under load.
- Fast mode with the check on by default: not measured, not changed.
- Multiway (`postflop_solve_multiway`) has no settled-root check (reports and Play are heads-up).
- Deeper Play decisions (facing a bet, later on the street) are judged by their solve's two first decisions.
- The 44-flop report was not re-run (5,400 s at the old rule under load; the six flops show the behaviour).
