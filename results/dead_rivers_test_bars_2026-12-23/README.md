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
