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

@@RESULTS@@
