# The b200 flop stall (2026-12-23): a solver bug, fixed

Reported by the quality-suite work (results/tree_study_2026-12-22, "Found: b200 stalls the solve"): on
`3bp100_co_btn_t84r` (3-bet pot, BTN 3-bets CO and CO calls, 100bb, CO out of position, board Ts8c4d, pot 17.5bb,
92bb behind; no ante, chip EV, 1bb = 10 chips) with the 3-bettor's flop bets b20 b25 b33 b50 b70 b75 b80 b100 b150
plus b200, the solve stalled at about 5 % of the pot: IP's best-response gain stayed at about 17 chips from iteration
50 to 1,500, while b200 alone and every menu without b200 converged normally.

**Cause: the CFR walks stopped updating a player's own decisions below nodes the opponent no longer reached.** Not the
tree, not the best response, not a genuinely slow spot.

## What was wrong

`fast::walk` (the default DCFR kernel), the CFR variants' walk (`walk_k`: DCFR+, linear, predictive ...), the f64
reference walk (`cfr` in solver.rs), the Restricted Nash Response walks and every GPU twin (Metal level kernel,
Metal subtree kernel, CubeCL kernel, the CPU+GPU split's top walk) returned at any node that is not the traverser's own
decision when no opponent hand reaches it. For the values that is right (they are 0). But it also skipped every
decision of the traverser further down that subtree. Vanilla CFR, and DCFR on top of it, update every decision of the
traverser on every iteration: its regrets are discounted, and its strategy sums get its own reach times its current
strategy, whatever the opponent's reach. Skipping them left their strategy sums at 0 (the average strategy then reads
as uniform) or stale (frozen at whatever was averaged before the opponent stopped taking the action). The other
player's best response steers straight into those lines, so the exploitability cannot fall.

Where it bites: player A stops taking action X (regret matching gives exact zeros, so this happens all the time).
B's decision right after X is still walked in B's passes (it is B's own node), but each of B's answers Y leads to a
node of A (or a deal) that A no longer reaches, and B's decisions below that were frozen.

On the stalling tree (smallest reproduction: IP's flop menu b80 + b200 only; 0.21 GB):

- IP never bets b350 (b200) on the flop; OOP's answer to it is fold 79 %, call 4 %, raise to 875 17 %.
- After IP b350, OOP raise to 875 (45 chips left behind) and IP call, the turn is walked by OOP's passes only through an
  IP node IP no longer reaches, so OOP's turn and river decisions there never got strategy sums: their average
  strategy was exactly uniform. OOP "folded" half its range to a 45-chip all-in into a 1925-chip pot, and checked half
  the time with everything.
- IP's best response exploits it: bet b350 as a bluff, call the raise, shove the 45 chips on the turn. Values from the
  run (`vals=`): at IP's flop decision the average strategies give IP 117.6 chips per hand, the best response 141.1;
  b350 is worth 91.7 under the averages and 140.6 under the best response; at the call of the raise, -185.7 against
  +153.9.
- DCFR's regrets did not see it: IP's current strategy faced OOP's *current* turn strategy there (the regret match,
  sensible: call 100 % facing the shove), not the uniform average. So IP never started betting b350, OOP's sums below
  never filled, and the best response kept the 23-chip gain.

Why only the combination stalled: whether such a dead line exists and whether the best response wants it depends on
the exact menu (b80+b200 and b25+b33+b200 stall; b33+b200 and b75+b80+b200 do not). DCFR+ happened to escape on this
tree (its IP answer to the raise differed), linear CFR stalled at 19.7 chips like DCFR. Not a b200 or tree problem:
the menus and pots at every node were checked (`dump=`; e.g. `r:0:c` -> c b140 b350 b920, `r:0:c:b350` -> f c b875,
`r:0:c:b350:b875` -> f c b920, turn after the call: c b920 with 45 behind).

Who else it hit (before the fix):

- Any solve where a decision of one player sits two plies below an action the other player no longer takes: the
  average strategy shown there was uniform or stale. Most of the time the best response does not go there, so
  exploitability looked fine and only those rarely-reached lines were wrong; on some trees (this one) it stalls.
- **Nodelocks**: a lock set mid-solve restarts the averages; lock away an action (e.g. "IP never bets 75 %") and the
  other player's decisions two plies below it stayed exactly uniform for the rest of the solve (the test below).
- The f64 reference walk had the same rule, which is why "CPU reference vs fast kernel" could not catch it.

## The fix

A node that is not the traverser's decision and that the opponent does not reach is now still walked while the
traverser reaches it: values stay 0, the opponent's decisions there pass the zero reach down without their regret
match, terminals return 0 without a sweep, and the traverser's decisions below get their DCFR update (regret discount,
own reach into the strategy sums). The subtree is skipped only when neither player reaches it (then nothing below
changes what any reader sees: the regret discounts leave each regret match as it is and the strategy-sum discount
scales each row). Same rule in every walk:

| walk | file |
|---|---|
| fast DCFR kernel (`Game::iterate`) | `fast.rs` (`zero_opponent`, chance-level check) |
| CFR variants (`iterate_with`, DCFR+, linear, predictive, last iterate) | `variants.rs` (`walk_k`) |
| f64 reference (`iterate_reference`) | `solver.rs` (`cfr`) |
| Restricted Nash Response (hero and free villain) | `rnr_walk.rs` |
| Metal level kernel (`gpu.rs`, `down`: a node is "alive" when either player reaches it) | `gpu.rs` |
| Metal subtree kernel (`visit`, the unit cut) | `gpu_subtree.rs` |
| CubeCL subtree kernel (`visit`, the unit cut) | `gpu_cubecl.rs` |
| CPU+GPU split top walk (`Top::pruned`) | `gpu_split.rs` |

Not changed (follow-up): the 3-way solver (`multiway/solver.rs` `cfr` returns when *any* opponent has no reach, even
at the traverser's own decisions; `gpu_multiway.metal` mirrors it). Same class of bug; it needs its own tests.

## Results

Exploitability in % of the pot (both players' best-response gains in chips), `examples/b200_stall.rs`, DCFR, f32,
isomorphic, 4 threads, fast-test profile:

| tree | 50 it | 100 it | 150 it | 200 it | 300 it |
|---|---|---|---|---|---|
| b80+b200, before | 8.00 % (4.18 / 23.82) | 6.99 % (0.90 / 23.57) | | 6.77 % (0.21 / 23.49) | 6.74 % (0.10 / 23.49) |
| b80+b200, fixed | 2.03 % (4.10 / 3.00) | 0.475 % (0.89 / 0.78) | 0.200 % | 0.114 % (0.21 / 0.19) | 0.051 % |
| b80+b200, f64 reference walk, before | 7.70 % | 6.68 % (0.89 / 22.50) | | | |
| b80+b200, f64 reference walk, fixed | 2.03 % | 0.477 % (0.89 / 0.78) | | | |
| full menu b20..b150+b200, before (quality suite) | 6.54 % | 5.40 % | 5.10 % | | 4.92 % (IP 17 chips) |
| full menu b20..b150+b200, fixed (1.17 GB) | 2.68 % (5.58 / 3.79) | 0.882 % | 0.427 % | 0.247 % | 0.119 % (0.17 / 0.24) |

Other stalling menus before the fix (100 iterations): b20 b25 b33 b200 4.64 % (IP 15.0 chips, flat), b50 b70 b75 b80
b200 5.11 % (IP 16.2), b25 b33 b200 7.17 % (IP 23.9). Converging ones: b200, b150 b200, b20 b200, b33 b200, b75 b80
b200, b100 b150 b200, b20 b25 b33 b150. Turn and river subgames (board Ts8c4d2h, Ts8c4d2h7s, same menus) never
stalled.

CFR variants on b80+b200 before the fix (400 iterations): DCFR 6.73 % (IP 23.48), linear 5.71 % (IP 19.71), DCFR+
0.064 % (converged).

Cost (noisy: load 15-18, timings under `nice -n 19` beside a merge train; 4 threads, fast-test profile, b80+b200,
same binary build apart from the fix, runs interleaved): 100 iterations old 11 s and 12 s, fixed 13 s and 12 s; 200
iterations old 23 s and 20 s, fixed 25 s and 21 s. About 5-10 % more time per iteration (the traverser's decisions in
subtrees the opponent left are updated again; terminals there are still skipped). Per accuracy it is a large win
wherever the old rule stalled (old 6.77 % at 200 iterations, fixed 0.114 %).

GPU: the Metal level kernel (`gpu.rs`), the Metal subtree kernel (`gpu_subtree.rs`) and the CPU+GPU split
(`gpu_split.rs`) were changed to the same rule and pass their agreement tests against the CPU kernel (below). The
CubeCL kernel (`gpu_cubecl.rs`) was changed the same way and compile-checked (`--features gpu-cubecl`; no new
warnings), but its tests were not run tonight.

## Tests

- `tests/zero_opponent_reach.rs`
  - `decisions_below_an_untaken_opponent_action_keep_averaging`: a turn toy (Kh7h2h5d, pot 100, 150 behind, 75 % and
    all-in, cap 2); 50 free iterations, then IP's turn decision after a check is nodelocked to check every hand, 30
    more. OOP's river decision after calling the bet (the Qs) keeps its regrets (no opponent reach), so its average must
    equal its regret match. Fast kernel, DCFR+ and linear walks. **Fails on the old code**: average 0.5 away (uniform)
    from the regret match.
  - `fast_walk_matches_the_reference_walk`: fast and f64 reference walks on the free toy, exploitability and EVs within
    0.2 % of the pot after 200 iterations.
- Reproduction: `examples/b200_stall.rs` (`b200_stall 80,200 300 fast every=50`; `ref` for the f64 walk; `var=dcfr+`;
  `dump=PATH;PATH` menus; `show=PATH;..` average and current strategies; `vals=PATH` each child's value under the
  averages and the best response).

Run on 2026-12-23 (Mac, fast-test profile, `nice -n 19` through gate.sh, 4 test threads):

- `cargo test -p theta-postflop --tests --no-fail-fast` (default features: lib 179 passed, 3 ignored; every
  integration test file, including convergence_histories, warm_start, warm_resolve, nodelock_best_response, oracle,
  invariants, spike_guard, zero_opponent_reach): 0 failed.
- `cargo test -p theta-postflop --features gpu --lib -- gpu rnr fast:: solver:: variants` (Metal on the M3 Pro):
  153 passed, 0 failed, 13 ignored (measurements and experiments). Includes gpu (27), gpu_subtree (14), gpu_split (4),
  gpu_lock_tests (10), gpu_check (5), gpu_kernel (3), gpu_multiway* (24), realize's GPU-vs-CPU flop solve.
- `cargo check -p theta-postflop --features gpu-cubecl --lib`: compiles; warnings only on older lines.
- `scripts/pre-ci.sh --ref theta-b200-stall --no-ops`: goldens ok; fmt warnings only on files changed on the base
  branch; clippy clean after merging the base branch's tree_study fix.

## Not done

- The 3-way solver's walk (`multiway/solver.rs` `cfr`, and `gpu_multiway.metal`'s `alive`) skips any node where some
  opponent has no reach, the traverser's own decisions included: the same class of bug. Not changed tonight (needs its
  own reproduction and its GPU twin changed with it).
- CubeCL kernel tests (`--features gpu-cubecl`) not run.
- tree_study's reference tree can take b200 back (`RICH_FLOP`), and the quality suite can get a stall spot
  (b80+b200 on 3bp100_co_btn_t84r: 0.114 % at 200 iterations now, 6.77 % before): left to the quality-suite work.
