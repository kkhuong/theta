# GTO Wizard's size menu in flop reports; warm starts for best-size sweeps (2026-12-19, slot b, theta-report-sizes)

Kevin's direction (2026-12-18): "make sure flop reports converge well; people study from them". Two items:
1. a report tree with GTO Wizard's library size menu (results/settled_root_2026-12-18 left BTN's after-check split
   off because theta's report tree had only b20 / b33 / b75);
2. warm starts inside `postflop_best_size` (GTOpen 1.51's idea: each size starts from the nearest solved size).

**Ante structure** (every run here): GTO Wizard library spot MTTGeneral, 8-max, 40.125bb, **ante 0.125bb from every
player, from the stack** (1bb dead, already in the pot), BTN opens 2.3bb, BB calls; flop pot 6.1bb (610 chips,
1bb = 100), 37.7bb behind. Ranges: the six fixtures' flop-root ranges merged (`../settled_root_2026-12-18/spot.sn`).

## 1. The size menu: `sizes: "gtow"`

Read from the six library trees (`fixtures/gtow/postflop_lib_8max_40bb_btn_bb_*.json`, every flop the same):

| Node | GTO Wizard's actions | `sizes: "gtow"` |
|---|---|---|
| BB first (flop root) | X, R2 (33 %), all-in | bet 33, all-in |
| BTN after a check | X, R1.2 / R2 / R3.35 / R5.05 / R7.6 (20 / 33 / 55 / 83 / 125 %), all-in | 20, 33, 55, 83, 125, all-in |
| BB vs a c-bet (`X-R1.2`) | F, C, R4 / R5.9 (33 / 55 % of the pot after calling), all-in | raise 33, 55, all-in; re-raise all-in |
| BTN vs BB's lead | not in the fixtures | as BB's raises (33, 55, all-in; re-raise all-in) |
| Turn | BB X / 20 / 50 / all-in after calling; BTN 20 / 33 / 55 / 83 / 125 / 200 / all-in; raises 33 / 55 / all-in | **one size**: bet 75 or all-in, raises all-in, no leads into the flop's aggressor |
| River | sizes chosen per runout (BB 20 or 75, BTN 50 or 100, ...) | **one size**: as the turn |

Cap 3, GTO Wizard's all-in threshold (`allin_commit` 0.65 of the stack on the flop and turn). Why only the flop:
the flop is what a report shows (BB's first action, BTN's reply to a check), and GTO Wizard's whole turn and river
menus need about 14 GB even in compact storage (`../speed_pass_2026-12-17/compact/run_gtow_flop.md`), more than an
18 GB machine shared with other agents can give a report. The flop menu alone: 1.63 M nodes on Ks7d2c, f32 8.0 GB,
16-bit 4.2 GB, compact 1.25 GB (the old report tree: 0.57 M nodes, f32 2.9 GB without the lead raise).

Code: `postflop_report` takes `sizes` ("spot" default, "standard" = `standard_sizes`, "gtow";
`theta_study::postflop::gtow_sizes`, `apply_size_menu`), the result has `size_menu`; `postflop_best_size` takes
`size_menu`; the report queue's label says "GTO Wizard sizes"; the app's Flop report has a Tree select (GTO Wizard
sizes, the default; Standard report sizes; Setup form sizes; a new saved key `sizes`). The operation's own default
stays "spot", so every old report (and golden) is reproducible as it was: `sizes: "spot"` or `"standard"`.
Fixed on the way: `postflop_best_size` replaced the whole `bets[player]` object with the candidate (a spot with
per-player turn / river sizes lost them); now only the player's flop bet changes.

### Six flops: old tree vs GTO Wizard-sized tree vs GTO Wizard

Run: `six/req_gtow.json` (`postflop_report`, `sizes: "gtow"`, the report's own settled-root check and safety cap,
accuracy 1.5 %, 11 threads, `storage: "compact"`, memory_mb 4500), release build of this branch, `THETA_CACHE=off`,
00:41-03:09. Old: `../settled_root_2026-12-18/six/report_auto.json` (b20 / b33 / b75, the lead raise "55", f32, 11
threads, fast-test build). Table by `compare.sn` (`six/table.md`). theta's EV: the report's `oop.ev` / 610; GTO
Wizard's: its BB range EV / 6.1bb.

| Flop | BB check %: old | **gtow** | GTO Wizard | BB EV % pot: old | **gtow** | GTO Wizard | gtow: iterations, s, settled |
|---|---|---|---|---|---|---|---|
| Ks7d2c | 86.7 | **100.0** | 100.0 | 30.9 | **32.8** | 32.9 | 1883, 3073, yes |
| Ah9d4c | 99.8 | **100.0** | 100.0 | 22.8 | **23.5** | 23.6 | 333, 463, yes |
| Qs8s3s | 89.9 | **100.0** | 100.0 | 34.6 | **35.7** | 36.0 | 383, 217, yes |
| QsQd5c | 64.3 | **100.0** | 100.0 | 29.8 | **31.8** | 32.1 | 983, 1237, yes |
| Th9h6c | 95.9 | **100.0** | 99.6 | 36.9 | **37.7** | 37.9 | 3533, 3645, no (time cap; BTN still moving 12.6 pts) |
| 6d5c4h | 46.7 | **48.9** | 53.3 | 49.5 | **49.7** | 49.9 | 120, 256, yes |

BTN after BB checks (% of its range; old tree b20 / b33 / b75):

| Flop | old | gtow: check / b20 / b33 / b55 / b83 / b125 | GTO Wizard: check / b20 / b33 / b55 / b83 / b125 |
|---|---|---|---|
| Ks7d2c | 0.0 / 3.6 / 81.2 / b75 15.2 | 2.7 / 97.3 / 0 / 0 / 0 / 0 | 9.0 / 57.6 / 32.3 / 1.0 / 0.2 / 0 |
| Ah9d4c | 0.0 / 36.0 / 38.9 / b75 25.1 | 0 / 58.8 / 30.6 / 4.2 / 1.0 / 5.3 | 0 / 44.3 / 35.6 / 14.1 / 2.0 / 4.0 |
| Qs8s3s | 0.0 / 58.3 / 32.8 / b75 8.9 | 24.6 / 38.2 / 29.5 / 7.8 / 0 / 0 | 29.6 / 30.3 / 20.8 / 18.6 / 0.7 / 0 |
| QsQd5c | 0.0 / 0.1 / 88.7 / b75 11.1 | 0 / 100 / 0 / 0 / 0 / 0 | 0.2 / 77.9 / 21.2 / 0.7 / 0 / 0 |
| Th9h6c | 6.0 / 88.1 / 2.6 / b75 3.3 | 45.8 / 15.1 / 0 / 39.1 / 0 / 0 | 46.5 / 12.9 / 13.3 / 20.9 / 5.3 / 1.2 |
| 6d5c4h | 35.0 / 1.7 / 47.6 / b75 15.6 | 41.8 / 15.0 / 20.0 / 12.8 / 6.5 / 3.9 | 52.2 / 0.9 / 9.8 / 17.6 / 17.6 / 1.9 |

Reading:
- **BB's first action now matches GTO Wizard on all five flops where it checks 100 %** (old: 64-90 % on Ks7d2c,
  Qs8s3s, QsQd5c), and 6d5c4h leads 51 % against 47 %. The leads in the old tree were the tree's: once BTN has GTO
  Wizard's raise sizes and c-bet sizes, a lead no longer pays.
- **BB's EV is within 0.1-0.3 % of the pot of GTO Wizard's on every flop** (old: 0.4-2.3).
- **BTN's checks**: Qs8s3s 25 % (GTO Wizard 30), Th9h6c 46 % (47), 6d5c4h 42 % (52); the old tree checked 0-35 %.
  Its sizes: right in direction (small on dry boards, b55+ on Th9h6c and 6d5c4h), but where two sizes are nearly
  equal in value theta settles on one (Ks7d2c and QsQd5c: all b20 where GTO Wizard splits b20 / b33). Those splits
  are near-indifferent and differ also because the turn and river menus differ (one size here); a per-hand look
  would say more than a range total.
- **Th9h6c** stopped at the 3,600 s safety cap unsettled (BTN's b20 / b55 split still moving 12.6 points); the last
  hour ran under other agents' test suites (load 45-55), so it got fewer iterations than a quiet machine would. The
  answer it gives is already 0.7 points from GTO Wizard's BB check and 0.7 from its BTN check.
- **Cost**: 8,891 s for six flops (7,235 iterations; 120-3,533 a flop; 0.6-2.1 s an iteration in compact, the tree build and node reads included): 217 s to
  61 min a flop. Not a timing run: the first 80 minutes shared the machine with this work's own 2-thread warm-start
  runs (nice 19), the last hour with other agents' suites (load 45-55). The old tree took 4,650 s for 9,315
  iterations (fast-test build, f32, load 1-13). Per iteration the GTO Wizard tree costs about 3x the old one; it
  settles in fewer iterations on four flops (the old Ks7d2c needed 2,483). A 44-flop report at this tree: about
  15-18 hours on this Mac; a quick 13-flop report about 5.
- **Storage**: compact (last iterate, 8-bit river regrets) because the 16-bit run (4.2 GB) was stopped twice by the
  no-swap watchdog (`six/report_gtow_16bit_killed.log`; swap grew 1 GB in 4-8 minutes while other programs held the
  rest). Compact's accuracy against f32 at equal exploitability: `../compact_accuracy_2026-12-18`. A report spot
  without `storage` takes the auto choice within `memory_mb`.

## 2. Warm starts in `postflop_best_size`: measured, not kept

Built (`best_size_warm_start.patch`, `git apply` from the monorepo root restores it): `postflop_best_size`'s
`warm_start`: flop by flop, sizes ascending, each size's solve starts from the solved tree of the size before it
when that is at most twice as small (GTOpen's 2x range limit), regrets mapped by theta-postflop's `warm::transfer`
(the warm start's defaults: weight 0.3, no strategy sums; the source freed once mapped; cold when both trees do not
fit the memory limit; the storage chosen as a cold solve would). Each solve still stops at its own target and
settled-root check on its own tree. A theta-api test checked every EV against the cold sweep within the two solves'
exploitability.

Measurement (`warm/`): OOP's flop bet over 25 / 33 / 50 / 75 / 125 % on Ks7d2c, the 40bb spot with a small tree
(IP b33, turn and river b75, no raises, cap 2, the lead raise "55"), 16-bit, accuracy 1.5 %, 2 threads at nice 19
beside the six-flop report. **Iteration counts are the same bits on any thread count and load**, so they decide; the
times are under load.

| Sweep | iterations (5 solves) | time | best size, tie band | every EV within the solves' exploitability of cold's |
|---|---|---|---|---|
| cold, report default (settled-root check) | **1,519** (333 / 383 / 333 / 283 / 187) | 1,705 s | 33, all five | - |
| warm, weight 0.3 (the default) | 2,734 (333 / 883 / 648 / 577 / 293) | 2,323 s | 33, all five | yes (largest gap 0.25 chips, band 2.8) |
| warm, weight 1 with sums | 3,504 (333 / 453 / 573 / 806 / 1,339) | 1,701 s | 50, all five | yes (each stopped near the 9.15-chip target) |
| cold, `settle: false` (accuracy alone) | **230** (50 / 50 / 40 / 50 / 40) | 256 s | 33, all five | - |
| warm 0.3, `settle: false` | 320 (50 / 77 / 63 / 69 / 61) | 277 s | 33, all five | yes |

(Warm iterations exclude the DCFR clock the transfer starts at, 0.3 x the source's iterations.)

**Verdict: slower in every form, so not kept (Kevin's rule).** With the report's settled-root check the warm sweep
needs 1.8x the iterations (weight 1: 2.3x): the mapped start prices the new size's responses with the old size's
subtree, and the root frequencies move while that is unlearned, so the "settled over the last half" window takes
longer, not shorter. Without the check a cold flop solve reaches 1.5 % in 40-50 iterations, little for a warm start to
save, and the warm one needs 1.4x. This matches `../warm_start_2026-12-18` (0.72-1.26x, median 1.03x) and its "edit
the tree" test (a size added to a solved turn: 200 more iterations against 240 cold). GTOpen's 17-41 % was on its own
solver and stopping rule; theta's DCFR averages plus the settled-root check do not get it. Timed medians under the
bench lock were not run: the deterministic iteration counts already lose in both regimes, so a timing run could not
turn the verdict.

## Goldens (key by key: `goldens/ops_json.diff.txt`)

- theta-cli `ops_json`: added `postflop_report.sizes` and `postflop_best_size.size_menu`; changed the
  `standard_sizes` description and `report_queue.args` description. No other golden changed (golden_api all pass as
  recorded: the operation's default menu is unchanged).

## Files

- `compare.sn` (the tables), `six/` (request, report, table, the stopped 16-bit run's log, `run_watch.sh`: the
  report with a no-swap watchdog).
- `warm/` (requests, the five sweeps' answers and logs, `variants.sh` / `variants2.sh`: they ran
  `THETA_WARM_WEIGHT` / `THETA_WARM_SUMS`, knobs of the patch only), `best_size_warm_start.patch`.

## Not done

- GTO Wizard's turn and river menus in the report tree (memory: about 14 GB compact).
- Timed medians of the warm start (see the verdict) and a quiet-machine time per flop for the new tree.
- The 44-flop report on the new tree (15-18 hours here).
- `../poker-coach/player/sims.md` (outside theta's paths in this change).
