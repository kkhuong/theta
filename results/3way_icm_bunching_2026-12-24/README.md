# 3-way ICM, satellites, bounties and FGS with bunching on the GPU (2026-12-24)

Branch `theta-3way-icm-bunching`: `theta-3way-icm-gpu` (82733e9df) merged with `theta-bunching-default` (ed0105c9e). Git merges the
two almost without conflicts, and the result **solves 3-way tournament spots with bunching wrongly on the GPU, without an error**. Here is
the fix, in both kernels (Metal and CubeCL), and the tests that fail without it.

**Status.** Right on CubeCL over software Vulkan in f32, and the Metal shader is right when compiled as C++ (f32 and double-float).
**Not run on an NVIDIA card. The Metal kernel was never compiled or run by Apple's tools.** No default changed; `auto` keeps tournament payoffs on the CPU.

## The fault

`term` / `term2` / `term3` read the bunching weights; `pairs`, which adds what the order of the opponents' hands is worth when the
payoff is not chip EV, came from the other branch and did not:

1. **Weights left out.** It read the opponents' bare reaches, and added its sums without the traverser's own weight and the board's
   (`rho(B) q(h)`), which `term` has by then put on the row it adds to.
2. **CubeCL only: a wrong river.** With bunching `tctx` holds the river's number and, in its high 16 bits, the weights' block. `pairs` read the
   whole word as the river's number, past the end of the tables.

In the plain merge the terminals are off by 4.5e-2 of their largest value (turn, ICM, 4 folded) and 3.5e-3 (river, ICM, 2 folded); the bar is 3e-5.

## The fix

`pairs` reads every reach through the weights, on the terminal's own board, wherever a hand is counted or given back, and multiplies what it adds by
`rho(B) q(h)`: the CPU's `multiway::bunching::eval`. Without bunching the Metal shader is compiled without any of it (`MARG`).

A terminal of `pairs` always has both opponents in, or the traverser folded; terminals with one opponent left never go through it and keep `term`'s weights
(the rivers below check every terminal, theirs too).

Commits: the merge; **a refusal** in the plan ("bunching with ICM, bounties or FGS runs on the CPU"), so nothing wrong could merge meanwhile; the kernels; last, the refusal out, with the tests.

## Results

Every payoff on every board, 2, 4 and 6 folded players (`bunched_pairs`). **No ante; the pot is given.** Payouts $40 / 25 / 15 / 10 / 6 / 4 (ICM, and bounties with it: progressive, half
kept, $12 / 4 / 7 / 5 / 5 / 9), satellite three seats of $50; three more players hold 20, 45 and 110.

| spot | pot | stacks | menu |
|---|---|---|---|
| river Ks 8d 4c 7h 2s | 9 | 97.5 / 60 / 80 | 50 %, raise 100 %, all-in; cap 2 |
| turn Qh 9c 5d 2s | 12 | 40 / 55 / 30 | turn 66 %, river 75 %, all-in; cap 1 |
| turn Ks 8s 4d 7d, suits reduced | 10 | 50 / 50 / 50 | 50 %, all-in; cap 1 |

CubeCL, software Vulkan, compensated f32 (`raw/cubecl_lavapipe.txt`). "Away": the largest EV difference from the CPU, % of the pot's worth, after 2 iterations.

| spot | terminals off by (bar 3e-5) | GPU away | the CPU without bunching away |
|---|---|---|---|
| river, ICM, 2 folded | 3.5e-7 | 0.000036 | 0.834 |
| river, satellite, 4 | 3.7e-7 | 0.000052 | 0.713 |
| river, bounties, 6 | 5.1e-7 | 0.000010 | 0.872 |
| turn, ICM, 4 | 3.0e-7 | 0.000010 | 0.339 |
| turn, satellite, 6 | 3.7e-7 | 0.000004 | 1.391 |
| turn, bounties, 2 | 3.6e-7 | 0.000015 | 0.324 |
| reduced turn, ICM, 6 | 3.3e-7 | 0.000008 | 1.655 |
| reduced turn, satellite, 2 | 3.5e-7 | 0.000004 | 0.395 |
| reduced turn, bounties, 4 | 3.1e-7 | 0.000014 | 2.543 |

The nearest is 13,000 times nearer than a solve without bunching; the test asks for 100.

- **Whole solves**: river satellite, 4 folded, 300 iterations: EVs within 0.028 % of the pot, gains 0.020 %. Turn bounties, 2 folded, 40 iterations: 0.017 and 0.013 %. Reduced turn ICM, 6 folded,
  40 iterations: 0.039 and 0.020 %, with payoffs net of the players' equities.
- **That last one fails with whole equities** (EVs 1.12 % apart). It is the known f32 fault of whole equities on reduced trees, not the weights (`raw/twin_control.txt`): without bunching the two
  are 0.46 % apart too, and net of the equities 0.23 % without and 0.04 % with bunching. `theta-3way-icm-baseline` fixes it, and there the plain ICM spot passes (below).
- **Step by step** (theta-api, `every_valuation_steps_as_on_the_cpu`): ICM, satellite, knockout and progressive bounties, tournament ICM, FGS and FGS with bounties, 3 folded: regrets after an iteration from the CPU's state at 0, 1, 10
  and 100 within 2.6e-6 (1.8e-6 without bunching).
- **Metal's shader as C++** (`../3way_icm_gpu_2026-12-24/metal_as_cpp/run.sh`, `raw/metal_as_cpp.txt`), 1 and 7 threads: 2.5e-7 in double-float (bar 1e-6), 4.3e-7 in f32; without bunching 1.4e-7 and 3.7e-7.
- Without bunching the pair terminals (10 spots) still pass: 6.1e-7 at most.

### Planted faults: all caught

- In the plan: the weights left out (1.07), used twice (0.17), another board's (1.02), one opponent's only (1.07), the board's own weight left out (0.059); sound 3.1e-7.
- In the CubeCL kernel: 14 of 14, 7 of them about bunching (`raw/cubecl_mutants.txt`). In the Metal shader: 29 of 29, 7 about bunching (`raw/metal_as_cpp_mutants.txt`).

All mutants but the last of each list ran before the yardstick below changed; it did not move the smallest catches (8.6e-5 and 9.8e-5 against 3e-5: payoffs with whole equities, where the two yardsticks are the same).

## `exact` and `separable` 3-way

Neither is refused, and neither is solved as asked: `postflop_solve_multiway` solves both with `marginal`, on the CPU and the GPU, and `bunching.method` in the answer says `marginal`. That was so before; it is now in
`docs/USAGE.md` and pinned by `other_bunching_methods_are_answered_with_the_marginal_one`. **Open question for the owner: refuse them instead?** It would change what a call that works today returns.

## With `theta-3way-icm-baseline` (8bfbfdce9)

**The kernels need nothing.** `split_payoff` takes any table, so it takes payoffs net of a baseline as they are. Tried: merged, built, and the pair, bunching and twin tests run in f32 (`raw/baseline_trial_merge.txt`).

Conflicts: `gpu_multiway.rs` (keep both; `pipes` gets seven entries, `&self.tie` last), `gpu_multiway_plan.rs` (keep both: `set_of.push(NONE)` beside the three-way `let`, the `tie` ranges before the `pair` ranges), the design note, and
the golden `postflop_multiway.json` (record it again). Then:

- the test `Dispatch` (`Calls`) needs `fn tie(&mut self, _: &Params) {}`;
- `gpu_multiway_check.rs`, `game_with`: make the payoff with `PayoffModel::new(value, seats, behind, pot, rake)`. **Without this the tests keep testing whole equities and pass all the same.** `Pays::IcmNet` and `MttNet` can then go, and `check_pair_bunching_solves` needs no exception for the reduced turn;
- `gpu_multiway_brute.rs` as in that branch's own notes (not tried here).

**A bar that would have failed after that merge, fixed here.** The pair tests measured errors against the terminal's largest value. Net of the baseline that value nearly cancels where every hand ties (0.6 to 0.9 % of the pot's worth), and
`river_all_tie` read 4.4e-5 in f32 (bar 3e-5) and 9.8e-6 in double-float (bar 1e-6), so the NVIDIA and Mac runs would have failed too. The error itself is 2.6e-7 of the pot. The scale is now the larger of the largest value and the pot's worth times the
opponents' mass.

On the trial merge: terminals 7.5e-7 at most, with bunching 4.5e-7; the shader as C++ 2.4e-7 in double-float; the plan's planted faults all caught; the three bunching solves pass, the reduced turn under plain ICM at 0.047 % of the pot (1.12 % before). One test fails, that branch's known one
(`gpu3_cubecl_suit_twins_keep_one_strategy`, chip EV, low memory, f32 only: 0.92 % against 0.71).

## The brief's `needs_pairs` line

`Route::Semi { .. } | Route::Folded { .. } | Route::General` belongs to a merge with `theta-cpu-speed-1223`. In this one `Semi` has no fields and there is no `Folded`; `needs_pairs` is unchanged.

## Other checks

theta-postflop's suite without a GPU feature: 257 passed, 0 failed, 6 ignored. theta-api: the payoff and 3-way bunching tests, and every golden case (the 3-way ones among them). check-docs, check-arch --strict, pre-ci,
secret-scan and path-scan pass; clippy for Apple silicon and for CubeCL adds no warning in the 3-way files. `docs/operations.md` and the `ops_json` golden were made again.

## Not checked

- **NVIDIA (CUDA, double-float)**, from `theta/`:

      cargo test --release -p theta-postflop --features gpu-cubecl-cuda --lib -- gpu3_cubecl gpu_multiway --nocapture --test-threads 1
      cargo test --release -p theta-api --features gpu-cubecl-cuda --test gpu_multiway_payoffs --test multiway_bunching -- --nocapture

- **Metal**, on a Mac (type-checked for Apple silicon here; the shader itself only as C++):

      cargo test --release -p theta-postflop --features gpu --lib -- gpu3_ gpu_multiway --nocapture
      cargo test --release -p theta-api --features gpu --test gpu_multiway_payoffs --test multiway_bunching --test gpu -- --nocapture
      cargo clippy -p theta-postflop -p theta-api --features theta-postflop/gpu,theta-api/gpu --all-targets

  None may print "skipped" or "no GPU here". `gpu3_pairs_bunching_matches_the_cpu`, `gpu3_pairs_bunching_solves_match_the_cpu` and `gpu3_pairs_planted_faults_are_caught` are the ones to look for.
- **The whole operation with bunching on a GPU** (`the_operation_runs_tournament_payoffs_with_bunching_on_the_gpu`): software Vulkan fails the double-float check, so here it only confirmed the CPU fallback. The commands above run it.
- Public CI. No machine was rented. (Flops, 16 bits, low memory, speed and the workspace suite: the review below.)

## Independent review (the same day, branch `theta-3way-icm-bunching-review`)

**The kernels are right. Land this only together with `theta-3way-icm-baseline`:** with whole equities, bunching makes EVs and strategies wrong on the CPU and the GPU alike (next section).
Software Vulkan in f32 unless said. `theta-bunching-default`'s later commits (ca68c95e) are merged in.

### Whole equities with bunching are a little wrong, on both engines

The marginal weights of the cards to come do not add up exactly to the weight before them (they leave out how the live hands block each other). A payoff net of a baseline hardly notices.
A whole equity carries the missing share of everything the player owns: about $15 here, with a pot worth about $1. ICM, spots of `gpu_multiway_check`, the CPU's EVs with whole equities against net ones, % of the pot's worth, largest of three players
(before the first iteration, every strategy uniform; `river_growing`, `turn_small`, `turn_iso` with its own stacks of 50 / 50 / 50, `flop_label_small`):

| | no bunching | 2 folded | 6 folded |
|---|---|---|---|
| river | 0.0001 | 0.0001 | 0.0001 |
| turn | 0.0000 | 0.0080 | 0.035 |
| turn, suits reduced | 0.0001 | 0.014 | 0.045 |
| flop | 0.0001 | 0.097 | 0.53 |

It reaches the strategies: the turn with 6 folded, 1,500 iterations with whole equities, reports a gain of 0.0015 %; the same strategies gain 0.024 % on net payoffs. It grows with the player's equity over the pot's worth.
`theta-3way-icm-baseline` takes the equity off every terminal, and with it the fault.

### Terminals against the folded hands dealt out

`gpu_multiway_brute.rs`: every disjoint deal of the folded hands is counted, and each value summed over every triple of hands from the rules alone (own hand ranks, side pots, ICM). 1, 2, 3, 4 and 6 folded;
ICM, progressive and fixed bounties, satellite, tournament ICM; rivers, a turn, a flop; side pots, ties, two players out at once; 827 live hands the folds leave no room for, 17 boards that cannot come.
Worst 8.2e-7 of a terminal's largest value. Up to three folded the kernels read the engine's own weights, which this count checks too.

- **Folds that hold a whole rank** (two players with AA) made every weight 0 / 0 and the solve an error ("gain is NaN"). ca68c95e fixes it; `cards_the_folded_players_must_hold_are_out_of_the_game` holds a 3-way turn and flop to it.

### What the author had not checked

- **Low memory, 16 bits, flops** (`gpu3_cubecl_pairs_bunching_steps_match_the_cpu`): one iteration from the CPU's state within 7.1e-5 of a decision's largest regret, two flops among them. A 16-bit game comes back as the f32 solve, rounded (1.54e-5).
  Below a river a 16-bit step cannot be held to the CPU's, bunching or not: the CPU rounds between the players' turns.
- **Speed**: on software Vulkan an iteration with bunching costs what one without does, within the spread of the runs (river, turn, flop). Not a GPU's number.
- **Without bunching**: the same bits as 82733e9d on eight spots (4 iterations; rivers, turns, a flop; chip EV and tournament payoffs).
- **At most 1,226 boards** come below a flop, so the 16 bits of the packed context hold; past 65,535 the solver refuses. `ptab` with the weights stays under 5 million floats, far inside 32 bits.
- Fixed: under chip EV the weights were uploaded a second time for a kernel that never runs, and `bytes()` did not count the copy (up to 20 MB on a flop with full ranges).
- **The whole workspace suite**, default features: 1,774 passed, 34 ignored, 1 failed only because the run was started with `nohup` (`a_signal_reaches_the_handler` sends itself the signal that ignores; it passes in a normal shell).

### Planted faults

Mine, in the CubeCL kernel, judged by the count above: 7 of 8 caught (a block one float short, another player's weights in two places, the own weight twice, a table offset, a weight left out, only 256 boards told apart).
The last passed until the count started from a flop's last boards. Not caught: the zeroing tolerance left unscaled, which moves a value by under 2e-7 of the terminal's scale.

### Trial merges

- **`theta-merge-train-20261224` (6b9cdc1f), this branch, then `theta-3way-icm-baseline` (8bfbfdce):** conflicts as in the section above, and three more. `theta-postflop/src/bunching.rs`: keep both tests. `scripts/gpu-cloud/runpod.sh`: not judged here.
  `needs_pairs` must match `Route::Semi { .. } | Route::Folded { .. } | Route::General`. `gpu_multiway_brute.rs`: compare with `x[trav] - g.ctx.add_back[trav]`, on a scale of at least `mass * whole * worth`.
  With them the pair, bunching and twin tests, the count and the payoff tests pass; one fails, the low-memory twins in f32 (0.92 % against 0.71), as that branch says.
- **Then `theta-3way-nodelocks`:** two traps git does not show.
  - `multiway/solver.rs`, `both_own`: the locked hands' best response must go in there. Without it the gain of a player locked everywhere read $2.04 instead of $0.002.
  - `lock_some` (`gpu_multiway_check.rs`) locks suit twins differently on a reduced tree; the baseline's `tie` then copies one over the other on the GPU, and "reduced turn" fails. Lock by hand class. (The operation turns suit reduction off with locks, so no call gets there.)
- **ICM, six folded, a nodelock and reduced suits together** on that tree: steps within 7.5e-7 of the CPU's, after 100 iterations EVs 0.021 % of the pot apart and gains 0.007 %; without the lock the CPU's EVs move 4.2 %, with two folded instead of six 1.2 %.
- The goldens were not recorded again.

### On cards

ba9718ab1 passes on an RTX 4090 (CUDA, double-float: theta-postflop 36 passed, theta-api 7; `theta-gpu-speed-1224`, `results/gpu_speed_2026-12-24/raw/pod6_review_rtx4090/out/icm`) and on an M3 Pro (Metal: 36 and 20; `theta-mac-checks-1224`).
None failed or was skipped. The one test ignored on CUDA is `gpu3_dump_for_the_metal_twin`, a tool that writes a file, not a check. This review changed no kernel; its new tests (the count, the bunching steps, 16 bits) have run on software Vulkan only.
The shader as C++ passes (2.5e-7 in double-float, 4.3e-7 in f32). Public CI has not run.

### With `theta-gpu-speed-1224`: what its plan proof must add

`gpu_multiway_cubecl/bounds.rs` (297a005a2) refuses a plan with an index out of range. It does not know `pairs` or the weights, and nothing fails without them: the merged tree would launch `pairs` unproved. From reading, not built:

- **The lists.** Every range of `p.pair` (traverser by depth) has entries of its own in `list`, which the loop over `term` and `fused` does not see: each a `TERM` node, `tctx < nctx`, `(tpay * 3 + 3) * PAIR_WORDS <= ptab.len()`.
- **The table.** `tab >= pair_slots * pairs::slot_values(tabg, maxn) * words()`, that is `4 * (tabg + 53) + 4 * maxn` values a slot, and `tab` under 2^32. `Own` gets the buffer's real length (`tab_floats`, the larger of the two kernels' needs), not `slots * table_floats`.
- **The weights**, when `mq` is not empty: `mq.len()` a multiple of `mq_block()` (hands of all three + 1); `tbd.len() >= list.len()`; `tbd < mq.len() / mq_block()` for every entry of `term`, `fused` **and** `pair`; blocks and `nctx` at most 65,535 (both go into one word);
  `utab.len() + mq.len()` and `ptab.len() + mq.len()` under 2^32; and `utab` not empty (`mq0 != 0` is what turns the weights on). `tctx` is checked before it is packed.
- **Already proved for `term` and enough for `pairs`:** strengths, groups, hands, card segments, rank rows (it reads them for hands of either opponent, and they are sized for any player's group), combos and their cards.
- **By the constants alone:** `ab` 212 totals and `cs` 2 x 32 chunks, two floats each (424 and 128); a launch has at most `pair_slots` cubes; a hand of NO16 is never read.

`gpu_multiway_plan.rs` merges without a conflict, and rightly: with all terminals valued at once (`fused`) `pairs` still runs after them and before its depth's `up`, on rows of their own.
`gpu3_cubecl_fused_terminals_keep_the_bits` has chip EV only: add a tournament payoff with bunching. In `gpu_multiway_cubecl.rs` both sides stay (`tctx`'s packing and `wide`; `pair_slots` and `wide`).
