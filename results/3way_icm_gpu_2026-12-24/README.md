# 3-way ICM, bounties and FGS on the GPU (2026-12-24)

Branch `theta-3way-icm-gpu`, from `theta-gpu-twins-1223` (b258df16f). Before it the 3-way GPU kernels refused every payoff that
is not chip EV and the CPU solved those spots. Now `device: gpu` runs every payoff the operation has: ICM, tournament ICM,
satellites, knockout and progressive bounties, FGS. `auto` still sends them to the CPU (a default, the owner's to change).

**Reviewed** independently on 2026-12-24 ("Review" at the end): no fault in the kernels or the plan; two gaps in the tests closed.
**It found a serious fault of the CPU engine that the GPU shares** ("Whole equities in f32"): with suits reduced, the default,
3-way tournament solves that start on the flop or turn end 5 to 8 % of the pot from equilibrium and report under 1 %.

**Status.** CubeCL on NVIDIA (CUDA, double-float): all tests pass, 5 to 9 times the pod's 7 CPU threads per iteration on turns and
flops, no faster on a small river. **Metal: never compiled or run by Apple's tools**; its shader was run as C++ (below).
Nothing here changes a default.

## Design

### What the payoff needs

For the traverser's hand h and opponents' hands b (first opponent j) and c (second, k), pairwise disjoint, a terminal's value is
the sum of rj(b) rk(c) u(order of h, b, c). Chip EV's u depends on b against h and c against h only: nine cells, the kernels
`term` / `term2` (`term3` on Metal). Under ICM, bounties or FGS u also depends on b against c, but only where h does not already
separate them: both weaker than h (LL), both stronger (WW), or h folded. As on the CPU (`semi`, `folded_showdown`),

    u(h, b, c) = U[class b][class c] + w0 [c < b < h] + w1 [c = b < h] + w2 [c < b] + w3 [c = b]

holds for **any** table u: U takes the payoff for b < c in the LL and WW cells, WW is written as every pair less LL less the cells
between (which U absorbs), and a folded traverser has a constant U and w0 = w1 = 0 (`gpu_multiway_plan::split_payoff`; checked
on all 125 orders, all folds that need it and 64 random tables). So a full general kernel costs no more than the
semi-separable one, and nothing is left out.

Four joint sums per hand h follow, all over disjoint b, c avoiding h: mass with c < b and with c = b, over every pair (ALL) and
over pairs below h (LL).

    ALL<(h) = sum_{b avoids h} rj(b) K<(b)  -  sum_{c touches h, c avoids b} rk(c) J>(c; h)

K<(b) is k's mass below b avoiding b's cards. J>(c; h) is j's mass above c avoiding c and h. LL is the same with b below h, so J
runs strictly between c and h. "=" likewise.

### How the kernel gets them

One threadgroup per terminal:

1. prefix sums of rj and rk by card, in strength order (as `term`'s);
2. per b: rj K< and rj K=; per c: J> and J= avoiding c, each O(1) from step 1;
3. prefix sums of rj K< and rj K= by card;
4. per h: the first sum is O(1) from step 3. The second runs over k's hands that hold a card of h: at most two per other card y,
   {y, h1} and {y, h2}. Each is O(1): the value stored for c, less j's hands holding h's other card.

**Card removal stays exact** between all three hands: every subtraction of hands holding two of the cards takes one hand out twice,
and that hand is given back by name (h itself, b or c itself, {y, h's other card}). Each such give-back has a planted-fault test.

### Cost

| | per terminal and traverser (n hands a player) |
|---|---|
| arithmetic | steps 1 and 3: 4 passes of 3 n entries; step 2: 2 n hands x 6 table reads; step 4: n x 52 cards x 2 hands at most. Measured: 0.4 to 0.75 of the time the other terminal kernels take |
| memory | 4 prefix tables (3 n entries each) + 4 values per hand = 16 n values of 8 bytes, only for the terminals in flight, in the terminals' own scratch buffer (at most 128 MB on CubeCL, 256 MB on Metal) |
| payoffs | 5 floats per (payoff, traverser) |

A 3 n x 3 n table of ordered pairs, the direct way, would have cost n^2 values a terminal.

### Which route each payoff takes

| terminal | chip EV | ICM, bounties, FGS |
|---|---|---|
| three hands live | `term` | `term` with U, then `pairs` |
| two live, the traverser one of them | `term2` | `term2` (b against h only: nothing to add) |
| two live, the traverser folded | `term2`, a constant | `term2` with the constant, then `pairs` with w2, w3 |
| one live | `term2`, a constant | `term2`, a constant |

A payoff table that happens to be separable (winner-take-all, say) takes the chip-EV route, as on the CPU.

**Chip EV cannot change**: `pairs` is a kernel of its own that adds to the value rows. A chip-EV game has no terminal for it, so
it launches the same kernels, on the same buffers, in the same order as before.

### Also changed

`gpu_multiway_plan::agree`, which refuses a GPU solve whose final gain the CPU cannot confirm, allowed 0.5 % of the pot **in
chips**. Under a tournament model gains are $, so with 1 $ at stake in a 9-chip pot it let nearly anything pass. It now
uses what the pot is worth in the payoff's unit (`stakes`). In chip EV without rake that is the pot, as before.

## Tests

The spots are in `crates/theta-postflop/src/gpu_multiway_pays.rs`. **No ante**: postflop spots, the dead money is in the pot.
Payouts: ICM and bounties 40/25/15/10/6/4 $ with stacks of 20, 45 and 110 out of the hand; progressive bounties 12/4/7/5/5/9 $,
half paid at once; tournament ICM 250/170/120/90/70/55/45/36/30/26/23/20/18/16/15 $ with 21 stacks of 15 to 210 chips at other
tables; `Any`, a random number of -20 to 20 for every distinct hand end, harsher than any real payoff.

| spot | board | pot; stacks | payoffs |
|---|---|---|---|
| river_icm, river_pko, river_any | Ks 8d 4c 7h 2s | 9; 97.5 / 60 / 80 | ICM; bounties (ranges growing by seat); random, 5 % rake |
| river_stress_any | Ah Td 6c 3s 2h | 10; 30 / 45 / 60 | random; a few heavy combos over near-zero ranges |
| river_ties, river_ties_pko | Ah Ad Kc Kd 7s | 9; 97.5 / 60 / 80 | random; bounties: most hands chop |
| river_all_tie | As Ks Qs Js Ts | 9; 97.5 / 60 / 80 | bounties: every hand ties |
| river_tiny | Ks 8d 4c 7h 2s | 9; 97.5 / 60 / 80 | random; compared with the plain sum over every pair of hands |
| turn_mtt | Qh 9c 5d 2s | 12; 40 / 55 / 30 | tournament ICM |
| turn_iso_icm | Ks 8s 4d 7d | 10; 50 / 35 / 60 | ICM, suits reduced (and on the full tree) |
| flop_pko | Jc 7c 6d | 10; 45 / 50 / 90 | bounties |

Side pots and unequal stacks are in every spot but none has equal ones; each has terminals with three live and with the
traverser folded, for every traverser (asserted).

### Results

"CUDA" is an RTX A5000 (Runpod, driver 595.112.13), double-float sums. "f32" is compensated f32 (`THETA_GPU3_DF=0`) on software Vulkan
(lavapipe) and the A5000's Vulkan, both of which the solver refuses otherwise. Raw: `nvidia_rtx_a5000/`, `raw/`.

| check | CUDA | f32 (bars 10 to 30 times looser) |
|---|---|---|
| every kind of terminal, 75 to 96 a spot, random reaches, against the CPU's f64 evaluator | 1.2e-7 of the terminal's largest value on real payoffs (bar 1e-6), 1.1e-6 on random ones (bar 3e-6) | 5.7e-7 and 6.0e-6 |
| river_tiny against the plain sum over every pair of hands | 8.0e-7 | 4.0e-6 |
| one iteration from the CPU's state, 17 points on 6 spots, f32, 16-bit and low-memory games: regrets | 5.6e-6 of the decision's largest at most, 1.4e-4 in 16 bits | 5.1e-5, 1.4e-4 |
| the same under theta-preflop's own ICM, bounties (progressive, knockout), satellite, tournament ICM, FGS and FGS with bounties (theta-api test) | 1.4e-6 of the tree's largest at most | 1.8e-6 |
| whole solves: river ICM, bounties, bounties with ties (300 iterations), turn tournament ICM and ICM with reduced suits (40), flop bounties (12): EV and gain gaps, % of the pot's worth; frequencies | 0.08 %, 0.05 %; 1.9 points (bar 0.2 %, 2 points); two runs give the same bits | 0.06 %, 0.07 %; 1.7 points; the flop solve was stopped after 16 minutes on lavapipe |
| suits reduced against the full tree, and suit twins | EV 0.067 %, gain 0.060 %; twins 1.8e-5 apart (bar 1e-4) | twins 1.7e-3 (chip EV in f32: 1.2e-2) |
| the device's own EVs and gains against the CPU's | pass (0.02 % of the pot's worth, 0.2 % in 16 bits) | pass |
| all 3-way CubeCL tests, chip EV's among them | 29 of 29 | not all run |

**Planted faults, all caught.** Seven in the host plan (in the test suite, every run; the smallest reads 2.6e-2 against a bar of 1e-6);
22 in the Metal shader (`metal_as_cpp/mutants.sh`; the smallest 1.8e-5 against a bar of 1e-6) and 7 in the CubeCL kernel (`cubecl_mutants.sh`, in f32; the
smallest 8.6e-5 against a bar of 3e-5).

**The Metal shader as C++** (`metal_as_cpp/run.sh`): the real `gpu_multiway.metal`, with a stand-in for Apple's header, compiled
by clang and run on the same terminals with 1 and with 7 threads and real barriers. The errors equal CUDA's to the printed digit.
This checks the shader's arithmetic, indices, barriers and table bounds. It says nothing about Apple's compiler, bindings,
threadgroup limits or speed. The host code type-checks for macOS, tests included (`cargo clippy --target aarch64-apple-darwin`).

### Chip EV: the same bits, the same speed

The bench on the engine before this work and on this branch, three rounds in turn on the A5000 (hash of every regret and strategy sum):

| tree | seconds per iteration before (median) | after | state hash |
|---|---|---|---|
| river, 65 decisions | 0.0025 | 0.0026 | equal |
| turn_mid, 3,468 | 0.0064 | 0.0063 | equal |
| turn, 10,410 | 0.0179 | 0.0178 | equal |
| label flop, 172,914 | 0.4874 | 0.4873 | equal |

(The engine "before" is the public mirror's 61deea219; its 3-way GPU files are those of b258df16f.) On lavapipe the hashes of
three more trees are equal too (`raw/chip_ev_bits_lavapipe.txt`).

### Speed against the CPU

RTX A5000 against the 7 threads the pod gave (Xeon Gold 6342, 2.8 GHz), seconds per iteration, one run each, spots of
`examples/gpu3_common` (no ante; payouts as above). `pairs` is its share of the profiled terminal time.

| tree (decisions) | ICM: GPU, CPU | | bounties | tournament ICM | `pairs` / other terminal kernels |
|---|---|---|---|---|---|
| river (65) | 0.0039, 0.0040 | 1.0x | 1.0x | 1.0x | 0.5 |
| river_big (687) | 0.0067, 0.0173 | 2.6x | 2.5x | 2.5x | 0.5 |
| turn_mid (3,468) | 0.0095, 0.0741 | 7.8x | 7.8x | 7.4x | 0.5 |
| turn (10,410) | 0.0259, 0.197 | 7.6x | 7.3x | 7.4x | 0.4 to 0.6 |
| flop (852,621, narrow ranges) | 0.490, 2.93 | 6.0x | 5.3x | 5.5x | 0.4 to 0.7 |
| label flop (172,914, wide) | 0.661, 6.14 | 9.3x | 7.8x | 8.4x | 0.5 to 0.7 |

Whole solves, ICM, 300 iterations with set-up and write-back: turn 6.3 s against 40.6 s (6.4x; EVs 17.5339 / 17.6124 / 17.6496 $
against 17.5339 / 17.6125 / 17.6496), river 1.17 s against 0.76 s (0.65x). An ICM iteration costs 1.4 to 1.6 times a chip-EV one on the GPU.

**`auto`** was left alone. These numbers would support the same 10,000 decisions as chip EV on CUDA; that is the owner's
decision, and a second card and a CPU with more cores should be measured first.

## Found on the way

- **ICM values are whole equities in f32**, on the CPU and the GPU, and that breaks solves with reduced suits: the next section.
- **Tournament solves need more iterations to compare.** At 60 iterations the CPU, its starting weights moved by a relative 1e-6,
  moves by up to 0.9 % of the pot in EV and 11 points in frequency on these rivers; at 300 by 0.07 % and 2.3 points. Hence the 300.
- With random payoffs a whole solve may end in another equilibrium than the CPU's with the same gain (river_ties in f32: EV 12 % of
  the pot away, gain 0.045 % on both). Those spots have the terminal and step checks only.
- `golden_cli` fails on this branch on `postflop_solve_json`: the base's golden is older than main's 1e1390af, whose text is byte
  for byte what this branch prints. The merge with main settles it.

## Whole equities in f32: a fault of the CPU engine (found here, measured by the review, not fixed here)

The operation takes no baseline off under tournament models, so a value is a player's full equity (about 15 $ here) where the pot is
worth about 2 $. Its f32 rounding splits hands that tie exactly, suit twins among them. That is harmless on a full tree. On a
tree with **reduced suits** it is not: the tree keeps one of two twin cards and reads the other's values with the suits swapped, which
is right only while twin hands play alike. Once rounding has set them apart, the solve converges on a game that is not poker.

True gain: the reduced answer written out on the full tree and measured there with the equity taken off. Stacks 50 / 35 / 60, pot 10,
no ante, 300 iterations in f32; gains in % of the pot's worth. "Net": each player's equity before the pot is paid taken off.
Boards Ks 8s 4d (7d); ICM as in the tests, the satellite with 4 seats of 100 $ for 6 players (stacks out of the hand 20, 45, 110).

| spot | as shipped, suits reduced: reported gain | **true gain** | EV off by | net, suits reduced: true | as shipped, `"isomorphism": false`: true |
|---|---|---|---|---|---|
| turn, ICM | 0.54 | **6.25** | 1.96 | 0.029 | 0.031 |
| turn, ICM, 1,000 iterations | 0.49 | **6.36** | 1.98 | 0.005 | 0.004 |
| turn, satellite | 0.61 | **4.83** | 2.67 | 0.029 | 0.035 |
| flop, ICM | 0.70 | **8.04** | 1.71 | 0.020 | 0.019 |
| turn, chip EV (always net) | 0.042 | 0.042 | 0 | 0.042 | 0.042 |

- **It misleads a player.** Suit twins end up to 100 points apart (278 of 712 hands at reached decisions by more than 10 points on the ICM turn), their
  hand EVs up to 39 % of the pot's worth apart, more iterations do not help, and the reported gain hides most of it. The GPU does
  the same (true gain 6.33 % on the ICM turn), so `agree` sees nothing.
- **Where:** 3-way spots under any tournament model that start on the flop or turn, on boards where two suits can be swapped (two-tone and
  monotone flops among them) with ranges that treat those suits alike. `isomorphism` is on by default.
- **Not** on rivers (nothing is reduced: twins stay together), on full trees, or in chip EV. There whole and net solves end with the same
  gain and with EVs within 0.1 % of the pot's worth, single near-indifferent hands aside (at 1,000 iterations), also with prizes in the millions. (Next to
  a locked satellite seat, a pot worth 1e-4 % of the equity or less, f32 holds nothing of it either way.)
- **Until it is fixed: `"isomorphism": false`** for these spots.
- **Smallest safe fix**, on a branch of its own: in theta-api's `postflop::multiway::parse`, give `PayoffModel::baseline` each player's equity
  before the pot is paid under tournament models too (it is already taken off in f64, before the f32 table), and add it back where
  EVs are reported (`ev`, `hand_evs`, the EVs of `nodes` and `lines`, and other readers of a solved or loaded game). Regrets are
  differences of values, so the solver, the kernels and old saves need nothing; but saves made with reduced suits hold the wrong
  strategies. Goldens of 3-way tournament spots move. Its test: the true gain above, on the full tree.

Program and output: `review/cpu_whole_equities.rs`, `review/cpu_whole_equities.txt`.

## Left out

Bunching, predictive CFR and MCCFR, 2 and 4 players, and (until `theta-3way-nodelocks` merges) nodelocks still go to the CPU,
with the reason, whatever the payoff.
Since then bunching runs too, with every payoff: `results/3way_icm_bunching_2026-12-24`.

## Not checked

- **Metal**, beyond the C++ run above. Owed on the Mac, from `theta/`:

      cargo test --release -p theta-postflop --features gpu --lib -- gpu3_ gpu_multiway --nocapture
      cargo test --release -p theta-api --features gpu --test gpu_multiway_payoffs --test gpu -- --nocapture
      cargo clippy -p theta-postflop --features gpu --all-targets
      for p in chips icm pko mtt; do for c in river turn label; do PAYS=$p PROFILE=1 cargo run --release -p theta-postflop --features gpu --example gpu3_bench -- $c; done; done

  The first must include the five `gpu3_pairs_*` tests, not skipped (`pairs` is in the shader every 3-way solve compiles: if
  Apple's compiler refuses it, chip EV on the GPU is gone too). Compare the chips timings with the same bench on the base.
- AMD, Intel and Windows; NVIDIA through Vulkan stays refused (it breaks double-float), only the f32 checks ran there.
- FGS and satellites in whole solves on turns and flops: single steps on a river, and the operation's river solves, only.
- CI: `gpu.yml` names its 3-way tests one by one and its software adapters fail the double-float probe, so it runs none of the
  `pairs` tests. Under `THETA_GPU3_DF=0` `gpu3_cubecl_pairs_terminals` and `_planted` take 10 s on lavapipe: worth a line there.
- Speed: one card, one run per cell; no CPU with more than 7 threads.
- The full workspace suite and public CI. Run here: theta-postflop's CPU suite, the 3-way, GPU and device tests and the 3-way
  goldens of theta-api, `golden_cli` (above), check-docs, check-arch, pre-ci, secret-scan, path-scan.

## Merging

By the review: merging main (a9b975ec) settles `golden_cli` (it fails on the branch alone, passes merged). After the nine branches HANDOFF
lists as ready, one conflict: `crates/theta-cli/tests/golden/ops_json.txt`, a single line that `theta-autosize-complete` changes too.
Record it again from the merged program (`GOLDEN_UPDATE=1 GOLDEN_FILTER=ops_json cargo test --release -p theta-cli --test golden_cli`).

Trial merges of this branch: main (0a6131af), `theta-3way-turn-accuracy-1223` (87bfeecf) and `theta-readme-cpu-only` (0ec8fa5f) without conflicts.
`theta-3way-nodelocks` (0807d55e): the kernels, the plan, the router and the checks merge by themselves; six files conflict in text only:

- `gpu_multiway.rs`, first comment: neither "ICM, bounties, FGS" nor "locks" belongs in the list of what the CPU does;
- `docs/design/gpu_multiway_2026-12-21.md`: keep both bullets; "Not built" is then "16-bit rows on the GPU";
- the `device` text in `postflop.rs` and `postflop/multiway.rs`: this branch's, without "locks" / "node locks" in the CPU's list and with
  "nodelocks and timed unlocks included"; then `theta ops --markdown > docs/operations.md` and the `ops_json` golden again.

The merge, resolved that way, was built and run on lavapipe in f32: both branches' step and terminal tests pass, and so does a check neither
branch can hold alone, nodelocked ICM and bounty rivers step by step with half the locks lifted on the way (2.5e-5 at most).

**The README's list of what runs only on the CPU** is on `theta-readme-cpu-only`, not on this base. After both merge, its row
"ICM and bounty payoffs; bunching | open" under "3 players to the flop" becomes two:

    | | ICM, satellite, bounty and FGS payoffs | built, passed on NVIDIA (CUDA); Metal check left; `auto` keeps them on the CPU |
    | | Bunching | open |

## Rented machines

| pod | machine | what | minutes | cost |
|---|---|---|---|---|
| xnaicvkdjv0h63 | RTX A5000, secure, 0.27 $/h | everything in `nvidia_rtx_a5000/` | 32 | 0.144 $ |
| d8yy19hnmwly3j | the same | `nvidia_rtx_a5000_operation/`: the CUDA tests again and the operation's | 11 | 0.050 $ |

0.194 $ of the 3 $ allowed (rate x minutes; rows in `results/gpu_cloud/ledger.tsv`), both terminated. In the first run the operation's test
failed on its own expectation: `auto` keeps a small tree on the CPU for its size and says that, not the payoff. Its GPU answers
for ICM had passed; the test was corrected, a turn of 10,410 decisions added, and the second run passes 3 of 3: every model's EVs as
the CPU's, `auto` sending the chip-EV turn to the GPU and keeping the ICM one on the CPU with the reason.

Both ran `scripts/gpu-cloud/gpu3_icm_tests.sh` (the second with `--quick`) on the public mirror's 61deea219 plus this branch's change to
theta-postflop, theta-api and the scripts, sent as a patch. The changes of `theta-gpu-twins-1223` were not in it (no 3-way file is among them).
Two launches before were refused by Runpod for the patch's size: no pod, no cost.

## Review (2026-12-24)

By a session that did not write the work, at f1b0f3c5: the sums derived again by hand and compared line by line with both kernels, the
plan and the host code; software Vulkan in f32 and the shader as C++ in double-float. No GPU was rented: no kernel changed.

**A sum from the rules alone** (`crates/theta-api/tests/gpu_multiway_brute.rs`, now a test): its own hand ranking, side pots, busts,
Malmuth-Harville equities and bounties over every triple of hands, on the operation's own arguments. ICM, progressive and plain
bounties, satellite and tournament ICM; five spots with unequal and equal stacks, two players busting at once (from the same stack
too), ties two and three ways, folded players' chips, uncalled bets, an odd chip, a turn with its rivers. Worst gap 6.5e-7 of a
terminal's largest value in f32, prizes 100,000 times as large included, and 2.8e-6 of the pot's worth. It sees faults the CPU and GPU share: a
bust credited to every later pot, or a lost odd chip, planted in `payoff.rs`, fail it. FGS is checked against the CPU only.

**Closed, each shown to fail on a planted fault:**

- No test had more pair terminals at a depth than tables in flight, as big trees do: a batch overlapping the next passed everything.
  Now `pair_terminals_are_added_once_and_in_order_in_any_batches` (no GPU) and `gpu3_cubecl_pairs_in_batches_give_the_same_bits`.
- The shader's C++ run used only the first table slot, so a wrong stride between slots was not seen. It now runs in the second,
  with everything around it guarded; nine more planted faults, all caught.
- The claim here that EVs and gains are fine with whole equities: wrong with reduced suits (the section above).

**Planted in the CubeCL kernel and the plan** (`review/cubecl_mutants.txt`, 19): the tests as they were caught 15. Missed: overlapping batches
(closed); a pass of `pairs` too early that is overwritten, which changes nothing; the snap 30 times as wide and its scale without the weights,
both under the f32 bar.

**The safety net's limit:** a `pairs` launch lost without an error would still pass `agree` where the order of the opponents' hands is
worth little (river_pko: 0.2 % of the pot's worth, the bar is 0.5 %). The EVs and gains reported are then still the CPU's true ones.

**Also run:** chip EV's state hashes against b258df16f on lavapipe (river, turn_mid: equal); near-locked satellites and large prizes through
the solve loop (no false alarm); clippy on Linux and for macOS, tests included (nothing in the branch's files); the
CPU engine's files are untouched. **Suites** (fast-test profile, 4 threads): theta-postflop's CPU tests 181 of 181; on lavapipe in f32 the pair tests but
`streets` (its flop alone takes over 16 minutes there) and the operation's; 20 test files of theta-api (devices, saves, cancelling,
goldens, every `multiway_*` but `mccfr` and `speed`). Of these, 13 cases of
`golden_api` fail here and on b258df16f: both are older than main's f472fa0a, which records those 13 again for the zero-reach fix;
main with b258df16f merged passes them. (Run them through `cargo test`: started directly, without `.cargo/config.toml`'s variables,
tests of `cancel` and `progress` fail for that reason alone.) `a_gpu_left_unused_is_loud` (`device`) fails in a `gpu-cubecl` build with
lavapipe, on main 4509a23b too. Merged with main and the nine ready branches: `golden_cli`,
`docs/operations.md`, the pair tests and the operation's pass.

**Not run:** Metal; CUDA for the three new tests; the full workspace suite and public CI (the merge's gates).
