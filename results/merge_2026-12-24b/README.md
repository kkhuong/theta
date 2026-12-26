# Merge of 2026-12-24, the second (landing notes)

Base: main as it landed that morning (mirror 7b93150d). Linux x86-64, 4 cores, `fast-test` profile unless said. No solver default was
changed by the merge itself; the defaults that change came with their branches (below).

## What merged, in order

| Branch | Commit | What it brings |
|---|---|---|
| `theta-3way-icm-baseline` | c3a4134f7 | 3-way solves with interchangeable suits: right strategies, and the true exploitability reported |
| `theta-dead-rivers-test-bars-1223` | e091e7a86 | river cards that no hand and no flush can tell apart are solved once, **on by default** on every device; compact storage right on boards with interchangeable suits |
| `theta-gpu-build-goldens-2` | e185742cc | preflop Monte Carlo on the GPU, new hands in every later Monte Carlo run, the device in the solve cache's key, goldens in GPU builds |
| `theta-fgs-auto-depth` | 29279339d | FGS depth **from the number of players** unless given (2 to 4: 3, 5 to 7: 2, more: 1) |
| `theta-continuation-seating` | 3597513b2 | FGS and `continuation` play the next hands from the real seats (`table_stacks`, `seats`) |
| `theta-cpu-micro` | 6cdb188fe | CPU micro-optimisations, same bits |
| `theta-postflop-mtt-icm` | 53636fa46 | tournament ICM over the whole field on 2-way postflop solves |
| `theta-why-fold-words` | f42d3c859 | WHY groups the opponent's hands by the board in play; its words |
| `theta-report-locked-gpu` | 42498824 | nodelocked flop reports shared between the CPU and the GPU |
| `theta-report-model-16bit` | 66222e1f | a report against a player model picks a storage that can hold it |
| `theta-play-true-exploitability` | d27ebf06 | Play reports the exploitability of the strategy it returns |
| `theta-no-deal` | ddc451b28 | a spot in which no hands can be dealt is refused before solving, with the reason; it used to end in NaN |
| `theta-bench-bash-time` | 3ed75c1b | `bench.sh` reads a wall time Git Bash writes as `2.:00` |

Reviewed in this merge, no findings: `theta-play-true-exploitability` (read once before, never run) and `theta-bench-bash-time`.

## Conflicts

- `scripts/gpu-cloud/runpod.sh`: both sides stay (the patch from a file and `--data-binary @<(..)` of main; `--bundle` and the key on curl's stdin of
  the branch).
- `theta-api/tests/exploit.rs`: both sides' tests stay.
- `theta-study/src/spots.rs`: dead-card rivers against locked reports. The settings of a spot's tree are now set in one function
  (`set_up_tree`), the dead-card rivers with them, for the solve, its time estimate and a report's memory plan alike.
- `theta-postflop/src/gpu_cubecl.rs`: the device code had moved to `theta-runtime/src/cubecl_device.rs`; `host_memory` (a GPU whose buffers are in the
  host's memory) went there.
- Golden `ops_json.txt` nearly every time: recorded again after each merge.

## Goldens

Every one that differs from main has a branch that claims it. **No EV, frequency or exploitability moved.**

- `postflop_multiway`: memory and file sizes only (`theta-3way-icm-baseline` keeps the list of suit twins in the tree).
- `postflop_report`, `postflop_report_queue`, `postflop_report_settle_off`: new fields `storage`, `flops_by_storage`, `solved_again` (the report branches);
  nodes and memory smaller in `postflop_report`, and in `postflop_turn_cards` (dead-card rivers).
- `postflop_exploit_trust_why`: words, and "raise" where the text said "bet" (`theta-why-fold-words`).
- `ops_json`, `ops_list`, `help_nash`, `help_postflop_solve`: descriptions; the FGS depth's default of 1 is gone (`theta-fgs-auto-depth`); `table_stacks`, `seats`, `ante_type`,
  `moving_button`, `blinds` are new (`theta-continuation-seating`).

## Two features, each right alone

Git sees no conflict where one branch adds a feature and another a case that feature does not know. Read for each pair, then tested with both on.

**One fault found, fixed here.** A flop report against a player model chose its storage, and counted the model's nodelocks, on the tree with its
dead-card rivers merged. The model builds them out again, so the solve took more than was counted. Now such a report is counted built out
(`theta-study/src/spots/setup.rs`; test `a_solve_that_a_model_builds_out_is_counted_built_out`). Read by a second session, no findings.

**Tests written.**

- `theta-postflop/src/gpu_feature_pairs_tests.rs`, every GPU kernel against the CPU: chips, tournament ICM (120 left, 18 paid) and a satellite (two big stacks almost sure of a
  seat), each with dead-card rivers, reduced suits and nodelocks, in f32, 16-bit, low memory and compact. Spot: Ks7s2s4d, pot 44, 30 behind, no ante, QQ+ AK A5s against
  QQ+ AK, one bet of 66 % and all-in.
- `theta-api/tests/feature_pairs.rs`: flop reports under FGS with the real seats and the automatic depth, with and without a player model, on cpu, gpu and both; 3-way nodelocks under
  six payoffs against the same game without the bet; the automatic FGS depth in a reduced 3-way solve, its reported gain against the true one.
- `theta-api/tests/preflop_mc_gpu.rs`: FGS at the automatic depth on the Monte Carlo device.

Measured on software Vulkan (lavapipe), in shares of what the pot is worth to the player:

| After | Storage | EV gap to the CPU, worst cell | Bar |
|---|---|---|---|
| 3 iterations | f32 | 1.2e-7 | 1e-5 |
| 3 iterations | 16-bit | 8.4e-7 | 2e-5 |
| 3 iterations | low memory | 8.9e-5 (9.4e-8 but for the satellite) | 5e-4 with plain f32 sums, else 1e-5 |
| 3 iterations | compact | 1.8e-4 | 1e-3 |

Two planted errors are seen by the 3-iteration bar: chips paid for prizes (1.2e-3) and every dead-card river read through another (1.1e-2). In every cell the reported exploitability is the
one measured on the full tree. After 200 iterations a satellite's EVs are up to 2.3 % of the pot's worth from the CPU's in the last-iterate storages: that is rounding, not the GPU. The CPU
moves by up to 3.8 % when one player's weights change by one to four bits, and prizes 2^20 times larger give the same bits on both, so no fixed
threshold is involved. The 200-iteration bar is therefore twice the CPU's own spread plus 0.3 %.

The low-memory satellite's 8.9e-5 after 3 iterations comes with the plain f32 sums a kernel falls back to where the device's compiler breaks double-float
arithmetic: a hand facing no compatible reach keeps a residue where the exact sum is 0 (the reason is in `gpu_check::Bar::F32Sums`; not separately
proven for this cell).

**Not covered by a test with both on:** 2-way bunching with these features beyond the branches' own tests; 3-way tournament payoffs or nodelocks on the GPU (the 3-way
kernel still refuses both, so the CPU solves them); native Metal and CUDA, below.

## Gates

| Gate | Result |
|---|---|
| CPU suite, whole workspace (nextest) | 1,985 of 1,985, 41 skipped, at 26c881cb6: the final tree but for these notes (1,968 of 1,968 before `theta-no-deal` and the tests written here) |
| Doctests | exit 0, but the workspace has none that runs (one, ignored) |
| theta-check river_polar, river_srp, turn_srp | pass |
| check-docs, check-arch --strict, check_unsafe | pass (the merges took `spots.rs` to 3,022 lines, limit 3,000: `set_up_tree` moved to `spots/setup.rs`) |
| pre-ci with clippy | pass after three `is_multiple_of` lines in the tests of `theta-play-true-exploitability` |
| secret-scan, path-scan on the range | clean |
| theta-postflop, `gpu-cubecl` on lavapipe | 2-way kernels, nodelocks, storages, dead rivers and the pairs 47; 3-way and the reference solver 13; suit twins 1 |
| theta-preflop, `gpu-cubecl` on lavapipe | 39 |
| theta-api, `gpu-cubecl` on lavapipe | 52 (`golden_api`, reports on every device, device and cache tests), `feature_pairs` 4, `preflop_mc_gpu` 12 |
| Type-check, all targets | macOS arm64 (default; `gpu`; `gpu` and `gpu-cubecl-metal`), Windows gnu (default; `gpu-cubecl`): no error, no warning. The macOS ones with a stand-in for the C compiler: Rust only |
| App smoke | the gate's pages pass (home 27, tourney 19), and report, hands, my hands, preflop, postflop form. Five other pages fail checks (exploit 5, postflop 5, sims 2, simspre 2, sims-reports 1): the same ones with main's web app on the same server; their scripts look for older words |

The lavapipe rows are from b9c986d5c. On the final tree again: bunching, 3-way, the reference solver and the pairs (33), `golden_api`, `feature_pairs`, `no_deal`, `report_model_device`,
`report_model_storage`, `device`, `gpu` and `preflop_mc_gpu` (58), all passed; and the type-checks but macOS with `gpu` alone.

Known: a flop report stops at a flop that cannot be dealt and names the reason; skipping such flops is not built.

**Not run here:** Metal, CUDA, Miri, AddressSanitizer, Kani, timings.
