# 3-way ICM, bounties and FGS on the GPU (2026-12-24)

Branch `theta-3way-icm-gpu`, from `theta-gpu-twins-1223` (b258df16f). Before it the 3-way GPU kernels refused every payoff that
is not chip EV and the CPU solved those spots. Now `device: gpu` runs every payoff the operation has: ICM, tournament ICM,
satellites, knockout and progressive bounties, FGS. `auto` still sends them to the CPU (a default, the owner's to change).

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
13 in the Metal shader (`metal_as_cpp/mutants.sh`, 1.6e-3 and up) and 7 in the CubeCL kernel (`cubecl_mutants.sh`, in f32; the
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

- **ICM values are whole equities in f32.** The operation takes no baseline off under tournament models, so a value is a
  player's full equity (about 15 $ here) where the pot is worth about 1 $. Its rounding splits hands that tie exactly: on
  turn_iso_icm the **CPU's own** suit twins end 0.71 apart in strategy after 40 iterations; with the equity before the pot taken
  off they end 1.6e-6 apart. EVs and gains are fine either way. Not changed: it would move the CPU's answers. Worth a branch of
  its own (subtract while solving, add back when reporting).
- **Tournament solves need more iterations to compare.** At 60 iterations the CPU, its starting weights moved by a relative 1e-6,
  moves by up to 0.9 % of the pot in EV and 11 points in frequency on these rivers; at 300 by 0.07 % and 2.3 points. Hence the 300.
- With random payoffs a whole solve may end in another equilibrium than the CPU's with the same gain (river_ties in f32: EV 12 % of
  the pot away, gain 0.045 % on both). Those spots have the terminal and step checks only.
- `golden_cli` fails on this branch on `postflop_solve_json`: the base's golden is older than main's 1e1390af, whose text is byte
  for byte what this branch prints. The merge with main settles it.

## Left out

Bunching, predictive CFR and MCCFR, 2 and 4 players, and (until `theta-3way-nodelocks` merges) nodelocks still go to the CPU,
with the reason, whatever the payoff.

## Not checked

- **Metal**, beyond the C++ run above. Owed on the Mac, from `theta/`:

      cargo test --release -p theta-postflop --features gpu --lib -- gpu3_ gpu_multiway --nocapture
      cargo test --release -p theta-api --features gpu --test gpu_multiway_payoffs --test gpu -- --nocapture
      cargo clippy -p theta-postflop --features gpu --all-targets
      for p in chips icm pko mtt; do for c in river turn label; do PAYS=$p PROFILE=1 cargo run --release -p theta-postflop --features gpu --example gpu3_bench -- $c; done; done

  The first must include the five `gpu3_pairs_*` tests, not skipped. Compare the chips timings with the same bench on the base.
- AMD, Intel and Windows; NVIDIA through Vulkan stays refused (it breaks double-float), only the f32 checks ran there.
- FGS and satellites in whole solves on turns and flops: single steps on a river, and the operation's river solves, only.
- CI: `gpu.yml` names its 3-way tests one by one and its software adapters fail the double-float probe, so it runs none of the
  `pairs` tests. Under `THETA_GPU3_DF=0` `gpu3_cubecl_pairs_terminals` and `_planted` take 10 s on lavapipe: worth a line there.
- Speed: one card, one run per cell; no CPU with more than 7 threads.
- The full workspace suite and public CI. Run here: theta-postflop's CPU suite, the 3-way, GPU and device tests and the 3-way
  goldens of theta-api, `golden_cli` (above), check-docs, check-arch, pre-ci, secret-scan, path-scan.

## Merging

Trial merges of this branch: main (0a6131af), `theta-3way-turn-accuracy-1223` (87bfeecf) and `theta-readme-cpu-only` (0ec8fa5f) without conflicts.
`theta-3way-nodelocks` (0807d55e): the kernels, the plan, the router and the checks merge by themselves; six files conflict in text only:

- `gpu_multiway.rs`, first comment: neither "ICM, bounties, FGS" nor "locks" belongs in the list of what the CPU does;
- `docs/design/gpu_multiway_2026-12-21.md`: keep both bullets; "Not built" is then "16-bit rows on the GPU";
- the `device` text in `postflop.rs` and `postflop/multiway.rs`: this branch's, without "locks" / "node locks" in the CPU's list and with
  "nodelocks and timed unlocks included"; then `theta ops --markdown > docs/operations.md` and the `ops_json` golden again.

The merge, resolved that way, was built and run on lavapipe in f32: both branches' step and terminal tests pass, and so does a check neither
branch can hold alone, nodelocked ICM and bounty rivers step by step with half the locks lifted on the way (2.5e-5 at most).

**The README's list of what runs only on the CPU** is on `theta-readme-cpu-only`, not on this base. After both merge, its row
"ICM and bounty payoffs; bunching | open" becomes "Bunching | open", and ICM, bounties and FGS move to "built, passed on NVIDIA
(CUDA); Metal check left; `auto` keeps them on the CPU".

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
