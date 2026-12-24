# The dead-river GPU test on f32 terminal sums (2026-12-23)

Branch `theta-dead-rivers-test-bars-1223`, on `theta-cloud-dead-rivers-default-1223`. Tests only; no engine code. No ante (postflop spots).

`gpu_dead_rivers_tests` failed on Vulkan (an A40 and lavapipe): CubeCL's strategy was about 5 frequency points from the CPU's.

- **Not the merge**: merged and unmerged solves print the same digits.
- **Not random f32 drift either**: turn Ks7d2c4h, 60 iterations, gap to the CPU:

| run | frequency gap (points) |
|---|---|
| CPU, range weights nudged by 2^-20 to 2^-23 | 0.004 to 0.09 |
| CPU f64 reference walk | 0.10 |
| CubeCL on lavapipe | 5.42 |
| CPU with its showdown sums rounded to f32 | 5.92 |

- **Cause**: where the device's compiler breaks double-float arithmetic (`df_refusal`), CubeCL falls back to f32 terminal sums. From
  iteration 2, QQ on some rivers has regrets of about 1e-6 where the CPU has exactly 0, regret matching makes a pure
  strategy of it, and the solve settles on another equilibrium of the same quality (2,000 iterations: exploitability
  0.0255 on both, frequencies 6.4 points apart). The A40 fails the same probe, so the same cause is likely there; not run.

## The change

- Kernels with split sums (Metal, CUDA) keep the strict 1.0-point bar.
- Kernels on f32 sums are held to exploitability and EVs at 60 iterations (0.2 % of the pot) and at 400 (exploitability at most 1.5x the
  CPU's + 0.005 % of the pot, EVs within 0.005 %).
- The last-iterate check averages exploitability over stops at 280 to 320 iterations on every kernel: one stop swings with one
  bit of rounding (290 iterations: the CPU 4.80, the CPU nudged by 2^-22 11.51).

## Checks

- lavapipe: passes on the turn and the flop (558 s on 4 shared cores; `raw/lavapipe_run.txt`). The flop would also pass the strict bar (0.656).
- Owed: independent review; one CUDA and one NVIDIA Vulkan run; Metal on the Mac, where the strict bar must hold:
  `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- gpu_dead_rivers_tests`

## After the independent review (2026-12-23)

- The review rounded the CPU's showdown sums to f32 itself and got the same effect (3.37 points at 60 and at 400 iterations), and three
  planted defects (wrong suit swap, hands shifted by one, wrong mirrors) all fail the f32-sums bar.
- The averaged last-iterate bar is too wide to see one wrong mirror. The first-iterations test (1e-6 of the pot) now runs the last iterate
  too, which has its own shader on Metal. One bar differed: the last iterate's exploitability after 2 iterations, 2e-4 of the pot (removed 2026-12-24).
  Measured on lavapipe (`raw/first_iterations_rounding_and_defects.txt`, shares of the pot; the nudge multiplies IP's weights on the
  unmerged tree, so it is rounding alone; the CPU's merged and unmerged solves are identical):

  | last iterate | exploitability, 1 it | EV, 1 it | exploitability, 2 its | EV, 2 its |
  |---|---|---|---|---|
  | merged vs unmerged | 2.7e-9 | 8.8e-9 | 2.5e-5 | 3.5e-9 |
  | unmerged, nudged 2^-22 to 2^-20 | up to 6.3e-8 | up to 1.1e-7 | 2.7e-5 to 1.5e-4 | up to 1.5e-7 |
  | planted: wrong mirrors | 1.6e-4 | 2.1e-4 | 3.3e-4 | 4.5e-5 |
  | planted: hands shifted by one | 5.3e-3 | 7.9e-3 | 3.3e-3 | 2.1e-2 |

  Both defects fail the 1-iteration bars and the 2-iteration EV bar. (Corrected 2026-12-24, next section: the 2-iteration exploitability bar
  was inside rounding and is gone, and exactly one wrong mirror is not caught. How many mirrors the "wrong mirrors" run changed is not known, its
  code was not kept.)
- The f32-sums bar never applies on CUDA: f32 sums there fail the test.
- `.github/workflows/gpu.yml` now runs `gpu_dead_rivers_tests` on lavapipe; its name filter had left them out.
- The nudged-CPU, f64-walk and f32-rounded rows of the cause table came from temporary code that was not kept.

## Second independent review and its fixes (2026-12-24)

Reviewed: d1d94636c. No wrong solved answer. Every finding was reproduced first and all were right. Engine code changed this time (`problem.rs`, `warm.rs`,
one shared helper in `fast.rs`); no kernel changed.

| # | finding | fix |
|---|---|---|
| 1 | `Game::attach_from` with a merged source and an unmerged receiver compared nothing below the river deal: other river sizes, no river all-in, even another turn card were accepted | the whole tree is compared (board, hands, pots, menus, cards, mirrors) before anything is copied, whichever side is merged; a left-out card is compared through its mirror. Other hand lists were accepted in every pair, now refused. A full receiver now also takes a suit-isomorphic source |
| 2 | a nodelock on the receiver's river stayed when the source's rivers were merged | the receiver ends with the source's attachments and nothing else |
| 3 | `warm::carry` / `transfer` found cards only among the built ones: rivers merged in the old tree alone started cold | a left-out card is read through its mirror with that mirror's hands (`fast::twin_child`, also used by `expand_isomorphic`), so the old tree is no longer expanded first. Same regrets, bit for bit, as from the expanded old tree |
| 4 | the last iterate's 2-iteration exploitability bar (2e-4 of the pot) was inside rounding: weights nudged by 2^-22 give 2.81e-4, 2^-19 2.20e-4 | no exploitability bar there; the EV bar decides (1e-6; worst nudge 1.5e-7, planted defect 4.5e-5) |
| 4 | "one wrong mirror" was said to be caught | corrected: with exactly one wrong mirror in the flop tree the EVs move by 8e-8 of the pot and the test passes. Every mirror wrong: 1.3e-3 after 2 iterations, caught |
| 5 | the nodelock test passed with every mirror at the wrong river | it also compares after 5 iterations, within 1e-5 of the pot (table below); with the defect planted it now fails |
| 6 | the Windows WARP job (`small`: rivers only) would have run turns and a flop | the three tests skip under `small`; under `medium` (lavapipe) the solved flop, the slowest, is left out |
| 7 | `isomorphic: true` on rainbow boards was not documented | `docs/USAGE.md`, the `postflop_solve` schema and the generated `docs/operations.md`, `docs/reference/solver.md` |
| 8 | fmt diffs added by the branch; "off by default" wording | formatted (only the branch's own lines); the older pages say when the default changed |

The nodelock test on lavapipe, merged vs unmerged, shares of the pot (nudges: either player's weights times 1 +- 2^-19 to 2^-23, on the unmerged tree):

| iterations | merged: exploitability, EV | worst nudge | planted: every mirror at the wrong river |
|---|---|---|---|
| 2 | 0, 0 | 1.5e-8, 2.5e-8 | 2.3e-4, 2.8e-3 |
| 5 (bar 1e-5) | 0, 0 | 3.0e-8, 2.5e-8 | 2.6e-3, 2.0e-3 |
| 20 | 0, 0 | 1.2e-7, 6.1e-8 | 1.5e-3, 5.3e-4 |
| 60 (bar 2e-3) | 0, 0 | 6.2e-6, 4.9e-6 | 1.2e-3, 2.0e-4 |

Checks (4 shared cores, `fast-test`, feature `gpu-cubecl`):

- The three new tests in `tests/dead_rivers.rs` (`attach_from_refuses_another_tree_merged_or_not`, `attach_from_drops_the_receivers_own_attachments`,
  `head_starts_read_a_reduced_tree_through_its_mirrors`) fail with the old `problem.rs` and `warm.rs` and pass now. Whole files pass: `dead_rivers`,
  `dead_rivers_default`, `iso_paired`, `runout_menus`, `symmetry`, `warm_start`, `warm_resolve`; theta-api `exploit`, `head_start`, `golden_api`;
  theta-cli `golden_cli` (its `ops_json` re-recorded: the one new `isomorphic` description).
- lavapipe: `gpu_dead_rivers_tests` passes with every spot (with the `plan_bounds` and `subtree_plan` tests 707 s); 190 s under `medium`; all three skip under
  `small`. The nodelock test with every mirror planted wrong fails, as it should.
- Type check for macOS with `gpu,gpu-cubecl,gpu-cubecl-metal` (tests too): no errors. `scripts/check-docs.sh`: passes.
- Not run: the full workspace suite, CUDA, NVIDIA Vulkan, WARP, Metal. Owed on the Mac, now with the early nodelock bar:
  `THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- gpu_dead_rivers_tests`.
- Another independent review of these fixes is owed.

## Third review: independent, of the fixes above (2026-12-24)

Reviewed: 4d31d283c, by a session that wrote none of it. **The merge of rivers is exact, and all eight fixes hold.** No wrong answer from a merged
river was found. One older bug outside the merge was found and fixed (compact storage), two gaps in the tests were closed, and one CI
failure was removed. No ante in any spot (postflop). Runpod: $0.079.

**Exactness.** Two rivers share a solution when they have the same rank, no hand of either range holds either card, and neither suit can
make a flush (at most one card of it on the turn board). Then no hand is blocked by either card and every pair of hands compares alike. What could
still tell them apart is handled: runout menus and the compact storage never merge, bunching, a river nodelock, incentives and player
models build the rivers first; rake, ICM and nodelocks above the river do not depend on the river card.

| check | result |
|---|---|
| every merged pair against the definition, with a hand evaluator written for the test | all alike |
| 222 random spots (rainbow, two-tone, monotone, paired, trips; turns and flops; rake, ICM, a nodelock; 133 with merged rivers), the answer written out on the full tree by path, reported against true exploitability and EVs | f32, 16-bit, low memory: at most 5.9e-7 of the pot apart |
| of these, 32 turns of 4,000 iterations | at most 1.5e-7 |
| node views, best responses, WHY at every river card, merged against expanded | the same |
| 1,263 API calls with the merge on and off (node, study, exploit, WHY, turn cards, locks and undo, trust; `.theta` and `.cfr` saves opened under the other setting) | no difference |

**Found and fixed**

1. **Compact storage reported too little exploitability on boards with interchangeable suits** (not the merge: compact never merges rivers; the
   bug is older than this branch). The 8-bit rows' rounding set suit twins apart. Ks7s2c4c, JTs,T9s,AA against QQ+,AK,A5s, 200 iterations: 0.664 %
   of the pot reported, 2.282 % true; now 0.398 % both. `auto` picks compact for trees that fit no other storage. All 53 compact spots of the draw
   are now within 5e-8 of the pot (`raw/review3_compact_before.txt`, `raw/review3_true_gain.txt`). `Game::tie_suit_twins`,
   `tests/compact_twins.rs`; 0.2165 s an iteration with and without it (wide flop, 4 cores).
2. **Exactly one wrong mirror is now caught** on every GPU kernel: the regrets above the rivers after 1 iteration are not diluted by how rarely a
   line is reached. Right tree 1.1e-7 to 1.6e-7, one misplaced mirror of 18,325: 2.2e-4 to 2.1e-3, bar 1e-6; 35 s on lavapipe. The test plants
   three itself.
3. **New `tests/dead_rivers_true_gain.rs`** (8 s). Five defects planted in the source: one mirror wrong, all wrong, flush suits merged, only one
   player's cards looked at, warm starts reading the wrong river. All are caught; the fourth only by this file.
4. `solver.rs` was over the 3,000-line limit, which fails `check-arch.sh --strict` in CI: two functions moved to `symmetry.rs`, unchanged.

**CUDA and NVIDIA Vulkan** (A40, `results/gpu_twins_cloud_2026-12-24_nvidia_a40`): 19 of 19 tests on each runtime, nothing refused on CUDA. The code was the
public commit 61deea219 plus this branch's `theta-postflop/src` as of 4b06b18b0 (`machine.txt` names the public commit only). On Vulkan the 3-way tests are
skipped as before (the device's compiler breaks double-float sums) and the 2-player ones use the f32-sums bar.

**Speed and memory** (4 cores, `--release`, to 0.05 %; time on / off, `raw/review3_speed_*.jsonl`): 4-bet pot K72r 0.49 to 0.79 (5 runs), tight 3-bet pot
A94r 0.67 to 0.72 (5 runs), the same iterations, exploitability and EVs to every digit. Library 3-bet pot A94r, where nothing merges: the same tree and
bits, 0.96, 0.97 and 1.19 (3 runs; noise). Never slower beyond noise.

**The switch**: `THETA_DEAD_RIVERS=0` is read at every build and estimate; through the program the answer is the same to the last bit
(2,085 nodes off, 1,053 on). Documented in `docs/USAGE.md` and `docs/reference/solver.md`.

**Suites** (`fast-test`, Linux, 4 cores):
- The whole workspace, 220 test binaries, `golden_cli` and `golden_api` among them (with `sqlite3`), no golden changed: all pass but
  `os::tests::a_signal_reaches_the_handler`, which fails when started from a background shell (SIGINT ignored) and passes in the foreground. The
  function move (4) came after: the dead-river, compact, warm-start, symmetry, golden and exploit tests were run again and pass. The doctests build.
- lavapipe, `THETA_GPU_TEST_SPOTS=medium`, the CubeCL filters of `gpu.yml`'s first test step: 36 pass, 1 ignored (compact on the GPU against the CPU among them).
- Type check for aarch64 macOS with `gpu,gpu-cubecl,gpu-cubecl-metal`, all targets: no errors. `pre-ci.sh` (check-arch strict, path-scan, secret-scan,
  ops, clippy): passes, with its two advisory warnings (rustfmt on files that were not clean before; Pio goldens, which pass). `check-docs.sh`: passes.
- Not run: Metal, WARP, public CI, the whole suite on a merge with another branch.

**Trial merges**: `main` and the other READY branches merge cleanly. By hand:
- `theta-cpu-speed-1223`: `solver.rs`, two neighbouring `use` lines, keep both. On that merge `dead_rivers`, `dead_rivers_true_gain`, `dead_rivers_default`,
  `compact_twins`, `warm_start`, `warm_resolve`, `symmetry`, `iso_paired` and `runout_menus` pass.
- `theta-autosize-complete`, `theta-bunching-default`, `theta-why-hands-check`, `theta-report-locked-gpu`: the golden `ops_json.txt`, record it again.
- `theta-why-hands-check`: `tests/exploit.rs`, two new tests at one place, keep both.
- `theta-report-locked-gpu`: `spots.rs`: its `set_up_tree` must also call `e.set_dead_rivers(a.dead_rivers)`, or a save opens into the wrong tree, and
  the second place keeps `set_unmerged_estimate`.
- `theta-bunching-default`, `theta-gpu-speed-1224`: `gpu_subtree.rs`'s `#define` line needs `PERM_ROWS` and the other branch's name with their
  arguments in the same order; `gpu/bounds.rs`, `gpu_cubecl.rs`, `subtree_plan/bounds.rs`: keep both sides. Any new permutation lookup must use 7 rows, not 6. Run
  `gpu_dead_rivers_tests` after either merge. Neither merge was built here.

**Verdict.** Safe and correct as the default on the CPU and on CubeCL (CUDA, Vulkan). Before it is the default on Metal, this must pass on the
Mac, with no test skipped and the strict 1-point bar (split sums) in use:
`THETA_GPU_TEST=1 cargo test --profile fast-test -p theta-postflop --features gpu,gpu-cubecl,gpu-cubecl-metal --lib -- gpu_dead_rivers_tests --nocapture`.
It covers the breadth-first, subtree and last-iterate shaders, each with one planted wrong mirror. The merge is one switch for all devices: merged before that run,
Metal solves narrow ranges with it too.

## Fourth review: independent, of the third review's own changes, and Metal off by default (2026-12-24)

Read: 037129e1e, 4b06b18b0, b7dbafeab, acf3c9082 and the `runpod.sh` part, by a session that wrote none of them. No ante in any spot (postflop: the
pot is the dead money). No rented machine.

### 1. The compact storage's suit twins (037129e1e)

**Reproduced on main 41ec93013 without this branch, and the cause is as described.** On a board where two suits are interchangeable the tree holds one of
two twin cards and reads the other through it with the hands' suits swapped. That is right only while a hand and its suit twin play alike before the
card. Compact rounds its 8-bit river regrets at random by hand index, so twins get different noise, and the solve feeds on the difference.

**The strategy was worse too, not only the number.** `tests/suit_twins_2way.rs` solves random spots on the reduced tree, writes the answer out on the full
tree decision by decision and measures it there; the same solve on the full tree is the yardstick. 400 cases, 300 iterations: 8 turns (two-tone,
monotone, paired, two suit pairs), 0.5 to 9 pots behind, chip EV, rake, ICM, bunching (2 folded players), a nodelock at the root; raw files
`raw/review4_twins_main.tsv` and `raw/review4_twins_fixed.tsv`. Shares of the pot in %, of the prize pool under ICM. "Too low": reported at least 0.01
under the true figure. "Worse": true figure over 1.5 times the full tree's (+ 0.01).

| storage (CPU) | cases | main: largest gap | main: too low | main: worse | fixed: largest gap | fixed: worse |
|---|---|---|---|---|---|---|
| f32 | 40 | 4e-6 | 0 | 0 | 3e-6 | 0 |
| low_memory | 40 | 2e-6 | 0 | 0 | 2e-6 | 0 |
| 16-bit, regrets rounded at random (not the default) | 39 | 0.27 | 10 | 10 | 2e-6 | 0 |
| compact, dcfr+, all four lever sets | 160 | 0.88 | 34 | 38 | 3e-6 | 18 (the full tree worse in 10) |
| compact, pcfr+ | 40 | 0.47 | 7 | 7 | 2e-6 | 0 |
| compact, iro-prm+ | 40 | 0.60 | 7 | 7 | 2e-6 | 2 |
| compact_avg | 40 | 0.41 | 9 | 10 | 2e-6 | 1 |

- **Tournament payoffs were hit hardest**: 51 of the 56 compact ICM cases were too low by 0.01 or more, against 6 of the 224 others. Worst: Ks7s2s4s, 4 pots
  behind, ICM: 0.017 reported, 0.901 true, 0.014 after the fix and on the full tree. Every board and every stack depth has bad cases.
- What is left under "worse" after the fix is the last iterate's own noise (it goes both ways).
- Two realistic flops, chip EV (wide big blind against button ranges, one bet size a street, 3.3 pots behind; true figure in % of the pot). The reported
  number was right on main (within 0.0004); the solve was worse on one flop and not on the other, inside the last iterate's noise:

  | flop | iterations | main | fixed | full tree |
  |---|---|---|---|---|
  | Ks7s2c | 150 | 13.903 | 0.464 | 0.443 |
  | Ks7s2c | 500 | 0.070 | 0.054 | 0.053 |
  | Ts8s5s | 400 | 0.104 | 0.121 | 0.097 |

**Does `auto` pick compact in real solves? Yes.** From the estimate, wide big blind against button ranges, 5.5bb pot, 97.5bb behind, 2 sizes on the flop and 3 on
the turn and river, one raise size, memory limit 70 % of the RAM: compact on 8 and 16 GB for Ks7s2c and QsQd4c, on 8 GB for Ts8s5s. With one size on
the turn and river, or 18bb behind, f32 fits.

**What 037129e1e missed, fixed here**

1. It tied twins in `Game::iterate` only. `iterate_with`, and so `solve_with` / `solve_guarded`, still ran untied: 6s5s2d2c, ICM, 0.012 reported, 0.241 true.
   (theta-api solves through `iterate`; the library calls, examples and theta-check use the others.) The tie now sits at the end of both kernels' step.
2. "16-bit regrets of twins stay equal by themselves" holds for the default rounding only. With `THETA_STOCHASTIC_ROUNDING=1` they part (0.003 reported,
   0.066 true). Tied now, on the codes.
3. A full tree walked with `set_fast_isomorphism` skips the same cards. Tied too.

**Elsewhere**

| path | finding |
|---|---|
| CPU f32, low_memory, default 16-bit | not affected: at most 3e-5 of a percent after 1,000 iterations |
| CubeCL (lavapipe), every storage | not affected: it gives twins one value before each update; now tested the same way (`gpu_turns_report_what_their_answer_gives_up`) |
| Metal breadth-first and subtree (read) | the same orbit table at every decision; the CPU+GPU split solves the full tree |
| trust the read | refuses compact and 16-bit |
| readers, node EVs, saves | they read the stored rows: right once the rows are. A compact save from before keeps its too low number |
| 3-way | its own case, on `theta-3way-icm-baseline` |

**Two fixes for this bug; keep this one.** `theta-reference-fuzz` 202dd0b8 found the same bug and makes equal regrets round alike (random bits from the value,
not the hand's index). On the same 400 cases it cures compact as well as the tie does: no gap, no more worse answers than the tie beyond noise. The tie is
kept because it makes twins equal instead of likely equal (values that straddle the key's 10 dropped bits still part), covers the 16-bit case, where 202dd0b8 leaves the
gap of 0.27, and changes no GPU shader, so no Metal or CUDA run is owed for it. The tie alone passes that branch's own test
(`a_reduced_compact_solve_reports_its_true_exploitability`, which fails with neither). When `theta-reference-fuzz` merges: leave out the `src` part of
202dd0b8 and keep its test; take this branch's side in `set_bunching`; and give `Game::with_dead_rivers` the same `check_deal` as `with_options`: the
program builds through it now, and the refusal of ranges without a deal would be skipped.

Longer solves separate the two fixes (compact, all variants; true figure in %, medians, and the geometric mean of the ratio to the tie;
`raw/review4_fix_comparison.tsv`):

| | tie (kept) | 202dd0b8 | both |
|---|---|---|---|
| 8 turns, 56 cases, 3,000 iterations | 0.051 | 0.077 (1.36 times the tie) | 0.077 (1.36 times) |
| 4 flops, 16 cases, 250 iterations | 0.123 | 0.171 (1.15 times) | 0.171 (1.15 times) |
| 16-bit with random regrets: largest gap | 0.0000 | 0.32 | 0.0000 |

The value's random bits stay unbiased over iterations (the row's seed changes with its scale and end values), but hands with equal regrets then share one
rounding error, where the tie averages theirs. Merging both is harmless and gives up that gain.

**The related branches: one amplifier, three sources, and the fixes fit together.** A reduced tree turns any difference between twins into a wrong game.
Compact's rounding is one source (here); bunching weights that differ between twins with more than three folded players are another
(`theta-bunching-suit-twins`); 3-way whole equities in f32 the third (`theta-3way-icm-baseline`). None replaces another. With 5 folded players, 300
iterations: this branch alone f32 0.0483 reported, 0.0715 true and compact up to 0.0013 apart; merged with `theta-bunching-suit-twins` every storage is
within 2e-6. Each merges onto this one without a conflict; the two of them meet in the golden `postflop_multiway.json` (record it again).

### 2. The other commits

They do what they say. `acf3c9082` moves two functions unchanged. The launcher part keeps the key off the command line and is the text of
`theta-gpu-twins-1223`. Twelve defects planted here, one at a time:

| planted | caught by |
|---|---|
| no tie in `iterate_with`; one swap of an orbit only; turns skipped | `suit_twins_2way` |
| hands tied that the dealt card tells apart; 16-bit not tied | at first by nothing (a worse answer, honestly reported): the flop test now also holds the answer to 2 times the full tree's figure |
| flush suits merged; one player's cards looked at | `dead_rivers_true_gain` |
| a warm start reading a mirror unswapped | `dead_rivers` |
| nodelocks copied from a reduced tree without swapping the suits | at first by nothing: new test in `dead_rivers` |
| Metal given a merged tree | `dead_rivers::tests` |
| predictions of `pcfr+` not tied; sums not tied | nothing: no effect to see. The predictions' tie was dropped; the sums' line stays |

**This branch did not have main's zero-reach fix.** On Ks7d2c4h (31 against 27 hands) its CPU solves stopped improving at 0.05 to 0.15 % of the pot, merged or not,
where main goes on to 0.001 %. Merging main cured it, bit for bit main's numbers. The third review's checks and the A40 run judged the merge without that
fix, so they were repeated on the merged code (below); the A40 run was not.

### 3. Metal: off until checked, checked, now on

This review first made the default depend on the device. `src/dead_rivers.rs` holds the rule and one constant, `METAL_SOLVES_DEAD_RIVERS`. While it is false,
`postflop_solve` (`auto`, `gpu`, `gpu_only`, `both`) and the flop solves of realization and labels build and count the unmerged tree where a solve may run
on native Metal; `cpu`, and every device elsewhere, keep the merge. Whatever reaches Metal another way (a save from another machine, a spot moved to the
GPU) is unmerged by `GpuRun::start` with its numbers kept. The split always solves the full tree, 3-way trees have no such merge.
`THETA_DEAD_RIVERS=0` / `1` decides by hand. Tried with a temporary build in which lavapipe counted as Metal, through the API (cache off; Ks7d2c4h, 200
iterations): 2,085 nodes for `gpu`, `auto` and `both`, 1,053 for `cpu` and for `THETA_DEAD_RIVERS=1`, the same exploitability and EVs to every digit; a merged
save opened there after 100 iterations started unmerged and ended on the digits of the solve that never left, and the other way round.

Then the Mac ran it (M3 Pro, 2026-12-24, branch `theta-mac-checks-1224`), and **the constant is true: on by default on every device**, as the owner decided on
2026-12-23 ("once we know it is safe and it is correct"):

| on the Mac | commit | result |
|---|---|---|
| kernels, older code | 0de6855f1 | 3 of 3 pass |
| kernels with main's zero-reach change | 4157a6712 | 5 of 5: with sums at most 0.226 points from the CPU (bar 1), regrets above the rivers merged against not at most 2.9e-7, all planted wrong mirrors seen (2.2e-4 and up) |
| through the program, merged and not | 4157a6712 | 1,053 and 2,085 nodes, 233 iterations each, 0.0156 % and 0.0129 %, EVs 0.00003 apart |
| the GPU memory estimate on merged trees | 62c872eed (its test is not on this branch) | holds |

The switch stays: `false` takes native Metal out again.

### 4. Checks (4 cores, `fast-test`)

On this branch with main 5b176dfe8 merged in (the zero-reach fix among it):

- The whole workspace under nextest, started in the background: 1,770 of 1,770 pass, `golden_api` and `golden_cli` among them, no golden changed (33 ignored).
  Doctests pass.
- lavapipe, `THETA_GPU_TEST_SPOTS=medium`, `gpu.yml`'s first filter set and `dead_rivers::tests`: 37 pass, 1 ignored (`raw/review4_lavapipe_suite.txt`). The new
  CubeCL twins test: reported and true at most 2e-6 % of the pot apart over f32, low_memory and compact with and without trim
  (`raw/review4_lavapipe_twins.txt`).
- Type check for aarch64 macOS with `gpu,gpu-cubecl,gpu-cubecl-metal`, all targets of theta-postflop and theta-study: no errors.
- `pre-ci.sh` (check-arch strict, both scans, ops, clippy) and `check-docs.sh`: pass.
- Trial merge with the eleven branches of the 2026-12-24 train and `theta-bunching-suit-twins`: two `use` lines in `solver.rs` (keep both) and the golden `ops_json.txt`
  (record it again). `suit_twins_2way`, `compact_twins`, `dead_rivers`, `dead_rivers_true_gain`, `dead_rivers_default`, `warm_start`, `warm_resolve`,
  `symmetry`, `iso_paired`, `runout_menus` and `nodelock_best_response` pass there, with the new river walk on.

Not checked: Metal with the constant on (the kernels it turns on are the ones that passed), CUDA and NVIDIA Vulkan on the merged code (the A40 run had neither the zero-reach fix nor main's later kernel changes), WARP,
public CI.
