# The whole test suite on the Mac (2026-12-22)

Goal: the full workspace suite (1,626 nextest tests + doctests) runs reliably on the M3 Pro (11 cores, 18 GB) in place
of a Runpod pod, and faster. Branch `theta-test-speed` (based on theta-batch-1222c).

## How it was measured

- Build profile `fast-test`, nextest profile `fast-test` (4 tests at once), `--workspace --no-fail-fast`, through the
  shared Mac's gate (GATE_SLOTS=5, GATE_PRIO unset).
- Each test process ran under `/usr/bin/time -l` (a cargo target runner wrapper) for peak RSS, wall, user and system
  seconds: `raw/before_rss.tsv` (binary, test, peak RSS bytes, wall s, user s, sys s, exit). The first ~175 tests only
  logged RSS and wall. `raw/before_times.tsv`: nextest's per-test times (from its JUnit report, every test).
- **The Mac was not quiet.** Other agents kept the load average at 50-130 the whole run (the memory guard held twice),
  so wall times are 3-25x the CPU a test needs: `resolve_gadget_protects_the_alternative` took 1,671 s of wall for
  65 s of CPU. CPU seconds are the load-independent figure.

## Before (theta-batch-1222c, 8e6f309)

nextest: 4,311 s (72 min) for the 1,427 tests that ran. All of them passed. The last ~200 tests (theta-preflop's unit
tests and a few small binaries) did not run: their binaries were deleted mid-run while the target folder was swept
to free disk for other agents. Those are the suite's fastest tests (well under a second each).
The CPU summed over the 1,451 tests that logged it was 7,296 s. On 11 cores that is an 11-minute floor for the whole
suite, so the wall time is set by the load and by the long tests at the end, not by the CPU the suite needs.

The 30 slowest by wall (s, under that load):

| s | binary | test |
|---:|---|---|
| 1671 | theta-play::play | resolve_gadget_protects_the_alternative |
| 1568 | theta-play::play | off_tree_sizes_get_safe_resolves |
| 958 | theta-api::practice | practice_replays_my_hands_decisions_as_graded |
| 953 | theta-api::my_hands | reviews_preflop_and_postflop_decisions |
| 722 | theta-api::import_antes | my_hands_flop_pot_with_a_big_blind_ante |
| 631 | theta-pio | session::tests::gen_pf_tables_writes_the_holdem_file |
| 467 | theta-play::play | reviews_are_graded_only_against_settled_solves |
| 396 | theta-postflop | realize::tests::neighbour_warm_start_keeps_the_stop_rule |
| 392 | theta-api::repeat_runs | damaged_cache_files |
| 388 | theta-api::nodelocks_in_rounds | nodelocked_round_files_are_read_back_only_by_the_same_nodelock |
| 379 | theta-api::golden_api | api_golden |
| 355 | theta-play::play | playing_thetas_main_action_costs_nothing |
| 335 | theta-api | nash::live::mc::tests::random_runs_equal_the_working_file |
| 302 | theta-api::multiway_correctness | evaluators_match_brute_force_on_tied_boards |
| 281 | theta-api::repeat_runs | side_by_side |
| 276 | theta-play::play | same_seed_same_game |
| 273 | theta-api::repeat_runs | after_a_cancelled_or_killed_run |
| 267 | theta-api::realize_cache | a_repeated_realization_solve_gives_the_same_answer_and_solves_no_flop_again |
| 264 | theta-postflop::invariants | suits_can_be_relabelled |
| 239 | theta-api::repeat_runs | cold_again_warm_and_in_a_new_process |
| 208 | theta-postflop::symmetry | a_reduced_tree_with_anything_attached_is_the_full_game |
| 208 | theta-play::play | tournament_levels_by_hands_and_antes_change |
| 176 | theta-api::repeat_runs | one_thread_or_many |
| 164 | theta-api::play_api | stateless_state_round_trips |
| 162 | theta-postflop | solver::fast::tests::compact_storage_follows_f32_last_iterate |
| 141 | theta-api | nash::selection::tests::monte_carlo_parts_equal_the_whole |
| 138 | theta-api::spike_guard | last_iterate_solves_never_end_mid_spike_unflagged |
| 122 | theta-api::play_api | operations_round_trip_and_history_reads_back |
| 121 | theta-api::golden_ranges | range_texts_parse_and_print_as_before |
| 121 | theta-postflop | solver::tests::expanding_a_last_iterate_game_keeps_its_answer |

By CPU, the biggest are theta-pio `gen_pf_tables_writes_the_holdem_file` at 1,619 s (22 % of the suite's CPU: it
counts every one of the 2,598,960 boards), theta-postflop `neighbour_warm_start_keeps_the_stop_rule` at 798 s,
`reviews_preflop_and_postflop_decisions` at 514 s, `practice_replays_my_hands_decisions_as_graded` at 494 s and
`fixed_enumerated equal_blinds_are_solved` at 343 s.

Peak RSS above 1.5 GB: `monte_carlo_parts_equal_the_whole` (3.7 GB), `random_runs_equal_the_working_file` (2.3 GB),
`runout_menus spr_rules_with_the_fixed_menu_solve_bit_for_bit` (2.5 GB), my_hands / practice (1.8 GB each), import_antes
`my_hands_flop_pot_with_a_big_blind_ante` (1.6 GB). Every other test peaked under 1.1 GB.

## What changed

Speed, with no coverage lost:
- `random_runs_equal_the_working_file`: four tests of 6 hands (`_0`..`_3`; shard 0 is the old seed's first 6 hands).
- `monte_carlo_parts_equal_the_whole`: one test per hand (`_0`..`_2`).
- `golden_api`: four shards of consecutive cases (`api_golden_0`..`_3`), plus `every_operation_has_a_golden_case`
  (read from the case files) and `the_shards_hold_every_case_once`. Under `cargo test` the shards take turns. Sharding
  exposed one case that depended on the cases before it: `postflop_upi`'s kept UPI session got the process's next
  automatic handle (`pf3` only because two earlier cases had made `pf1` and `pf2`). That handle is now masked in the
  case, and only that case was re-recorded.
- `golden_ranges`: the 5,763 texts on every core. The compat mode is set once per phase before the threads start, so
  the output and the golden file are unchanged.
- `multiway_correctness::check_evaluators` (7 tests): the reaches are drawn in the same order as before, then the ends
  are checked on every core.
- theta-play `off_tree_sizes_get_safe_resolves`: one test per re-solve mode.
- theta-pio `gen_pf_tables`: the argument and error checks stay in every run. The full enumeration is now
  `nightly_gen_pf_tables_writes_the_holdem_file` (`#[ignore]`). ci.yml has a new step, "Nightly-only tests" (schedule
  and workflow_dispatch, Linux x86_64 and macOS arm64), that runs the ignored tests whose names start with `nightly_`.

Memory: nextest test group `mem-heavy` (max 2 at once, in every profile) for the tests above 1.5 GB.

`scripts/test-mac.sh`: nextest profile `mac` (8 tests at once), then the doctests, then the build, nextest, doctest
and total times and the 15 slowest tests.

## Flakes

- **theta-pio original_pio goldens "under load"**: not a race. The two EVs reported (EV OOP 25.888 vs 43.041) are
  exactly that golden's first `calc_results` before and after 1cae36a ("original_pio starts every decision at 1/n").
  1cae36a changed the walk and re-recorded the goldens. The failing run used a test program built from the old code
  against the newly recorded files, which the test read from the checkout at run time. Fix: the expected replies are
  now built into the test program (`include_str!`), so a program is always compared with the replies recorded for its
  own code. I could not reproduce the failure in 38 runs under load average 80-120: 20 runs as separate processes
  4 at a time, 18 with both tests in one process 3 at a time.
- **repeat_runs side_by_side null under load**: the cache temporary-file race fix (4e77c05 on theta-defaults-1222) is
  already on theta-batch-1222c as 8e6f309. Both give every temporary name the process id and a per-process counter.
  side_by_side passed in both full runs here under load average 50-130, and its failure message names each
  failing step's error, so a remaining null would show its cause. The base has since also dropped `run.head_start` from the compared answer (43fd404), which a cache hit or a still-open spot changes.

## After (branch theta-test-speed, `scripts/test-mac.sh`, 2026-12-22 19:56-21:15)

`THETA_TEST_THREADS=5 scripts/test-mac.sh` through the gate: **1,638 tests, all passed** (34 skipped, 39 slow), then
the doctests (all passed).
- Build: 441 s. nextest: 4,330 s. Doctests: 10 s. Total: 4,784 s.
- Per-test times: `raw/after_times.tsv`.
- The Mac was as loaded as for the baseline (load average 50-130; the gate was held 2 h by the memory guard before the
  run started). Wall times cannot be compared one to one: the baseline's nextest (4,311 s) ran 211 fewer tests (the
  sweep), and the same tests took 13,742 s summed before and 16,634 s after, so this run had more competition.

Where the splitting paid, as summed seconds before → summed after (longest single part):

| test | before | after |
|---|---:|---:|
| golden_ranges range_texts_parse_and_print_as_before | 121 | 57 |
| multiway_correctness evaluators (7 tests) | 303 | 39 |
| golden_api api_golden (now 4 shards) | 379 | 546 (214) |
| play off_tree_sizes_get_safe_resolves (now 3) | 1,568 | 1,680 (771) |
| live mc random_runs_equal_the_working_file (now 4) | 335 | 804 (613) |
| gen_pf_tables_writes_the_holdem_file | 631 | 0 (nightly) |

The splits shorten the longest single test, which is what keeps the run's tail short when the Mac is otherwise idle.
Under load the parts compete with each other, so their sum grows. The long tail is still the theta-play game tests
(`resolve_gadget_protects_the_alternative` 1,331 s, `reviews_are_graded_only_against_settled_solves`, `same_seed_same_game`)
and theta-api's my_hands / practice / import_antes (~1,000 s each). Those spend most of their wall time waiting for
cores: `resolve_gadget` used 65 s of CPU for 1,671 s of wall in the baseline. They are the next things to shrink.

Rough projection for a quiet Mac: the suite needs about 7,300 CPU-s minus gen_pf_tables' 1,600, so about 5,700 CPU-s.
On 11 cores that is about 9-12 minutes of nextest plus a cached build, the same as the 16-vCPU pod's 15 minutes or
better. This is not measured: the Mac was never quiet today.
