# 2-way postflop with bunching: wrong answers, the two causes and the fixes (2026-12-24)

Branches `theta-2way-bunching-baseline`, on theta-merge-train-20261224b (b9c986d5c), and `theta-2way-bunching-twins` on top.

**What was wrong**, on main too: 2-way flop and turn solves with `bunching` under ICM, satellite or bounty payoffs. With
separable weights (main's default method) some boards ended up to 42 % of the pot's worth from equilibrium with 3.5 % reported,
others near right. With exact weights EVs were off by up to 0.8 %, and the true gain was up to 0.24 % over the reported one.

Long runs with separable weights were wrong under chip EV too, by far less: 0.005 % reported, 0.025 % true.

**The second cause (suit twins) is older than bunching and can strike without it**, rarely (found by the review): two very narrow
ranges, AA,AKs on both sides of AsTs6d3d, 10 pots deep, chip EV, no bunching, the last iterate (`low_memory`) after 2,000
iterations: 2.3 % of the pot reported, 26.7 % true. Plain DCFR in f32 too: AA,AKs,AQs on both sides, 5 pots deep, chip EV, cap 2,
raises 100 % (OOP 75 % on the turn, 75 % and all-in on the river; IP 150 %, 150 % and all-in), reported / true: 0.0064 / 0.0079
after 1,000 iterations, 0.118 / 3.08 after 2,000, 0.077 / 5.48 after 3,000; tied 0.0055, 0.0016, 0.0006 for both. Every solve that
copies suits is tied now.

**Fixed.** The reported gain is the true one in every row measured.

## Which solves are affected

- `postflop_solve` from the flop or turn, over the API, CLI or MCP, with a `bunching` argument **and** `equity` other than
  chip EV. On main bunching happens only when asked for; the method is separable unless `"method": "exact"` is given.
  **Solve these again.**
- Chip EV with separable weights: only solves run far past the default stops (0.05 % of the pot on a flop, 0.5 % on a turn),
  on a board with interchangeable suits, in f32 storage (low memory too). At the default stops no gap was visible: at 0.03 to
  0.04 % (Ks8s4s7s after 1,000 iterations, As9s4s after 300) reported and true are the same to 4 decimals.
- Rarely affected: everything else that starts on a flop or turn with interchangeable suits, with exact or marginal weights or
  without `bunching` (the app's solves, reports and My Hands do not send it on main). Of random turns, 2 of 175 without
  bunching (default DCFR) and 1 of 80 with marginal weights had twins apart, none with a gap in the gain. With very narrow ranges
  it is not rare: in the family of the spots above 10 of 70 turns parted, 5 of them with a true gain over 1.5 times the reported one. Compact storage was tied already.
- Not affected: rivers. Bunching before the flop is another model.
- 3-way solves run marginal weights whatever is asked, and are fixed since theta-3way-icm-baseline.

theta-bunching-default turns bunching on by itself, so this fix has to be in before it.

## Causes

Two. The 5 to 42 % rows needed both: with the twins tied and whole equities left in, separable solves are at most 0.18 % from
equilibrium (last table under "Suit twins"); with the payoffs right and the twins untied, at most 0.9 % in the runs measured.

**1. Suit twins drifted apart (separable weights).** A solve builds one of each set of interchangeable turn and river cards and
reads the others through it with the suits swapped. That is exact only while suit twins (Ah5h and Ad5d on Ks8s4s7s) play alike
above the deal. The separable sweep adds products of f64 weights in the order of hands and cards, so now and then twins get
values a rounding error apart, and the solve amplifies it. `tie_suit_twins` keeps twins equal, but ran only for storages that
round regrets. The reported gain is read through the same twins, so it did not show the damage.

**2. Payoffs were whole equities (every method).** A payoff was the player's whole equity: 3 to 48 times what the pot is worth
in these spots. That is harmless only while a deal has the same weight on every street, so that the constant cancels. Bunching
weights are each board's own. With every payoff 1 (`raw/constant_one.txt`) every hand should be worth 1. With uniform strategies
all three methods give that to 0.1 %; after 60 iterations marginal and exact are within 0.06 %. Separable was up to 10 % off there
(8s6s5s2s; 4.7 % on Ks8s4d7d), all of it from the twins: tied, it is within 0.04 %. Whole equities also magnified the twins'
drift, which is why the two together were so much worse.

## What changed

**Twins.** `tie_suit_twins` (`symmetry.rs`) runs after every iteration with separable weights, in every storage, and ties the free
villain's rows of "trust the read" too.

**Payoffs.** `Game::count_payoffs_from_losing` (`payoff.rs`): with bunching the payoff table counts from losing the pot, in
f64 before any kernel sees it, as chip EV counts from the stack behind. It already did so for a pot worth little to a player,
and the readers of values already add it back. No kernel changed: CPU, Metal and CubeCL read this table. Chip EV solves and
solves without bunching keep their bits.

A second commit, found on the way: `compact_levers` read the first river card only. One that blocks no hand has whole rows, so
a compact tree with the `trim` lever alone was taken for an untrimmed one, and `expand_isomorphic` copied rows of the
wrong length (a panic in debug builds).

## Results

% of the pot's worth, 6 folded players, 600 iterations (flops 200). "True": the gain on the full tree with net payoffs. ICM,
before the fix (`raw/before.txt`, measured on theta-bunching-default ca68c95e3, which has the marginal method too; four of its rows
measured again on this base with the fix off are the same to the last digit):

| Board | | OOP deep (IP x) | separable: reported / **true** | EVs off | exact: reported / true | EVs off | marginal: reported / true | EVs off |
|---|---|---|---|---|---|---|---|---|
| Ks8s4d7d | two-tone turn | 50 (x1.2) | 0.04 / **0.05** | 0.00 | 0.04 / 0.09 | 0.25 | 0.05 / 0.07 | 0.03 |
| 9s6s5d2d | two-tone turn | 12 (x1.2) | 0.02 / **0.02** | 0.00 | 0.01 / 0.02 | 0.07 | 0.01 / 0.02 | 0.02 |
| AsTs6d3d | two-tone turn | 100 (x1.2) | 1.47 / **20.90** | 45.77 | 0.05 / 0.16 | 0.44 | 0.05 / 0.16 | 0.15 |
| Js8s4s7d | three-flush turn | 25 (x0.4) | 0.02 / **0.05** | 0.15 | 0.01 / 0.04 | 0.21 | 0.01 / 0.13 | 0.41 |
| 8s6s5s2s | four-flush turn | 12 (x3) | 0.44 / **5.85** | 13.63 | 0.01 / 0.02 | 0.16 | 0.01 / 0.01 | 0.05 |
| Ks8s4s7s | four-flush turn | 100 (x0.5) | 2.47 / **33.45** | 119.15 | 0.09 / 0.20 | 0.74 | 0.09 / 0.18 | 0.28 |
| KsKh4d7c | paired turn | 50 (x1.2) | 0.05 / **0.04** | 0.02 | 0.04 / 0.07 | 0.22 | 0.04 / 0.05 | 0.03 |
| 7s7h7d2c | trips turn | 25 (x3) | 0.01 / **0.06** | 0.15 | 0.02 / 0.11 | 0.27 | 0.01 / 0.09 | 0.22 |
| Qh9c5d2s | rainbow turn | 25 (x1.2) | 0.00 / **0.00** | 0.00 | 0.00 / 0.01 | 0.03 | 0.00 / 0.01 | 0.02 |
| Kd7c3h9s2d | river | 50 (x1.2) | 0.05 / **0.05** | 0.00 | 0.04 / 0.04 | 0.00 | 0.04 / 0.04 | 0.00 |
| Ks8h4d | rainbow flop | 50 (x1.2) | 0.07 / **0.08** | 0.10 | 0.07 / 0.20 | 0.48 | 0.07 / 0.12 | 0.06 |
| 9s7s5d | two-tone flop | 12 (x1.2) | 0.23 / **1.84** | 3.60 | 0.02 / 0.01 | 0.11 | 0.02 / 0.01 | 0.01 |
| As9s4s | monotone flop | 100 (x0.5) | 3.54 / **41.98** | 136.22 | 0.04 / 0.28 | 0.80 | 0.04 / 0.34 | 0.13 |
| QsQh3d | paired flop | 25 (x3) | 0.48 / **5.68** | 14.10 | 0.07 / 0.08 | 0.30 | 0.08 / 0.10 | 0.03 |
| 8s8h8d | trips flop | 25 (x1.2) | 1.14 / **6.92** | 13.09 | 0.02 / 0.03 | 0.12 | 0.02 / 0.03 | 0.02 |

After (`raw/after.txt`, this branch, separable and exact; satellite, bounties, 16 bits, the last iterate, 3 and 4 folded too):
46 rows, reported and true equal to 4 decimals, EVs too; the largest gain is 0.17 (a last iterate).

**What is left is the method's own error.** Marginal weights (theta-bunching-default) against drawn deals, three ICM turns with
every folded seat of the 8-max table: EVs off by up to 0.454 % of the pot before the fix, 0.050 % after; true gain up to
0.143 %, then 0.078 % (0.034 % of it shown). Chip EV turns there: 0.059 % and 0.073 % (`raw/table_ranges_icm.txt`).

Chip EV with bunching adds up to 99.99 to 100.04 % of the pot on 8 boards, all three methods (`raw/chip_ev_sums.txt`).

## Suit twins

`raw/suit_twins.txt`. % of the pot's worth, separable, 6 folded, payoffs counted from losing the pot:

| Board | OOP deep (IP x) | | iterations | untied: reported / **true** | tied: reported / true |
|---|---|---|---|---|---|
| Ks8s4s7s | 50 (x0.5) | ICM | 3,000 | 0.011 / **0.433** | 0.0039 / 0.0039 |
| Ks8s4s7s | 50 (x0.5) | ICM, last iterate | 3,000 | 0.047 / **0.913** | 0.023 / 0.023 |
| As9s4s | 100 (x0.5) | ICM | 1,000 | 0.0064 / **0.074** | 0.0040 / 0.0040 |
| As9s4s | 100 (x0.5) | chip EV | 1,000 | 0.0051 / **0.025** | 0.0053 / 0.0053 |
| 8s6s5s2s, smaller tree | 12 (x3) | ICM | 1,000 | 0.0083 / **0.132** | 0.0022 / 0.0022 |
| 8s6s5s2s, smaller tree | 12 (x3) | ICM, last iterate | 1,000 | 0.019 / **0.426** | 0.013 / 0.013 |
| 8s6s5s2s, smaller tree | 60 | chip EV | 1,000 | 0.012 / **0.019** | 0.011 / 0.011 |

The 5 to 42 % rows of the first table come mainly from the twins. The same solves with whole equities (the payoff fix off), twins
tied:

| Board | iterations | untied: reported / **true** | tied: reported / true |
|---|---|---|---|
| Ks8s4s7s | 600 | 2.47 / **33.45** | 0.085 / 0.138 |
| AsTs6d3d | 600 | 1.47 / **20.90** | 0.048 / 0.057 |
| 8s6s5s2s | 600 | 0.44 / **5.85** | 0.009 / 0.012 |
| As9s4s | 200 | 3.54 / **41.98** | 0.045 / 0.184 |
| QsQh3d | 200 | 0.48 / **5.68** | 0.074 / 0.075 |
| 8s8h8d | 200 | 1.14 / **6.92** | 0.018 / 0.032 |
| 9s7s5d | 200 | 0.23 / **1.84** | 0.016 / 0.014 |

**Which solves came apart.** Bit for bit, on every flop and turn decision:

- Separable weights: f32, low memory (8s6s5s2s, 1,000 iterations: 0.188 reported, 0.190 true; tied 0.020 for both), the last
  iterate, 16 bits (the answer changes, no gap seen), nodelocks, "trust the read" (AsTs6d3d: 0.00019
  reported, 0.00117 true, in $, after the test set twins a rounding error apart; the sweep parted them by itself on KsKh4d7c).
- Marginal weights and no bunching: rarely (the counts above). Exact weights: not seen (Ks8s4s7s 3,000 iterations, 8s6s5s2s and
  AsTs6d3d 6,000, 9s7s5d 1,000; 10 random turns). One rounding error is enough with any of them: twins set 2 ulp apart once
  on 8s6s5s2s (ICM, 1,000 iterations) give, reported / true: none 0.70 / 5.12, marginal 0.006 / 0.045, exact 0.010 / 0.078. So
  every tree that copies suits is tied after each iteration, whatever its weights. Where twins are equal the tie changes no
  bit: f32 hashes on Ks8s4d7d and 8s6s5s2s are the ones before.
- 16-bit storage without bunching: a little, by itself, in the strategy sums only, which it rounds at random (Ks7s2h, 40
  iterations: hands' weights at a turn node up to 1.6e-4 apart on the full tree; the regrets stay equal). So 16-bit answers on such boards move in the last digits with the tie; no gap in the gain was seen before it.
- Compact storage was tied already. The GPU kernels and the CPU+GPU split refuse separable weights, and exact ones run on the
  full tree there. Rivers merged for dead cards are taken apart by `set_bunching`, and need no swap.
- A save from before the fix, solved on, is tied from the next iteration. Opened and only read, it still shows the old gain.

Speed of a separable solve, release, medians of 3, before / after: 8s6s5s2s 1,000 iterations 1.36 / 1.39 s, AsTs6d3d 600
1.44 / 1.46 s, 9s7s5d 60 5.67 / 5.79 s (the flop's runs vary by 10 %).

## Tests

- `bunching_baseline_2way.rs`: 100 $ more for both players changes no gain or EV (10 spots: separable and exact; f32, 16 bits,
  compact, low memory; the last iterate; river, turn, flop). Fails without the fix. With `gpu-cubecl`, the same on a device.
- `bunching_baseline_2way.rs`, `suit_twins_stay_tied`: 1,000 iterations on 8s6s5s2s, AsTs6d3d and KsKh4d7c; separable, marginal, exact
  and no weights; ICM, satellite and chip EV; the last iterate and a nodelock: reported = true, twins equal to the bit. `rnr.rs`,
  `trust_with_separable_bunching_reports_the_true_gain`: the same for "trust the read". Both fail without the tie.
- `compact_levers_expand.rs`: both tests fail without the second commit.

Run on the first branch: theta-postflop 319 passed, theta-api 468 passed, none failed, no golden moved. The device test ran on software
Vulkan (CubeCL): exact weights within 0.03 % of the CPU, 100 $ more moves nothing.

Compact storage without bunching had a fault of its own under these payoffs; the train's `tie_suit_twins` cures it. Six spots at 2,000
iterations, CPU and CubeCL, reported = true: `raw/compact_on_train.txt`.

## Owed on the Mac

    cargo test --release -p theta-postflop --features gpu --lib -- gpu_ --nocapture
    cargo test --release -p theta-postflop --features gpu-cubecl --test bunching_baseline_2way -- the_gpu --nocapture

## Merging theta-bunching-default on top

From the repository root: `git apply theta/results/2way_bunching_baseline_2026-12-24/for_bunching_default.patch`. It makes
`node_values.rs` (new there) add the zero back, and `tests/bunching_marginal.rs`' count by hand start from losing the pot.
