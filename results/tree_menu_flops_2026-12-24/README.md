# Bet-menu check on rainbow, two-tone and paired flops (2026-12-24)

Follow-up to `../tree_menu_check_2026-12-23` (26 flops; all four single-raised ones monotone). **Flop list, weights and pass rule below were
committed before any result of this folder.** Measurement only: no recipe, default, golden or data run is changed. ChipEV, **no ante**, no rake.

## Plan (fixed before the results)

**Question.** Leaf-net data labels a flop spot with both players' EV at the flop, solved in the small tree A. In single-raised pots, how far is
that from the EV in the RICH tree on the flops that are dealt most, and is C (A plus a river b75) or another small tree enough?

**Spots.** BTN opens, BB calls: 25bb (4.5bb pot, 23bb behind) and 40bb (4.9bb pot, 37.8bb behind); 100bb only if money is left. The same
ranges as the first round: both depths use the study's 40bb ranges, so **the 25bb ranges are not from a 25bb solve**, and none of the
ranges is a solver export of exactly this spot. Same menu for both players, all-in always offered, one raise per street
(flop raise 60 % of the pot or all-in; turn and river raises all-in only).

| tree | flop | turn | river |
|---|---|---|---|
| RICH | b25 b33 b50 b75 b125 | b33 b75 b125 | b33 b75 b125 |
| A (the training tree's menu) | b33 | b75 | all-in only |
| C | b33 | b75 | b75 |
| B | b33 b75 | b75 | b75 |

Cheaper candidates and the search for the RICH sizes that carry the gap are added after the first flops, and marked as chosen after seeing data.

**Flops.** `flops.tsv`: 16 boards, one for each class of rainbow, two-tone, paired rainbow and paired two-tone flops, with the number of the 22,100
flops each class holds. Run in the listed order at 25bb; 7 of them also at 40bb. Monotone (1,144 flops, 5.2 %) uses the first round's two flops per
depth. Three-broadway flops (600) are counted with "two broadway or more"; trips (52) are left out.

**Accuracy.** Small trees to 0.1 % of the pot. RICH to 0.1 % if the time per flop allows it, 0.15 % otherwise; the value reached is in every row.
A tree's game value lies between OOP EV minus IP's gain and OOP EV plus OOP's gain (gain = best response minus EV), so each gap gets such a bracket.
The EV at every check is recorded, so the drift of the EV itself is visible. 16-bit storage is used for RICH only if f32 and 16-bit agree within
0.05 % of the pot on flops where both fit.

**Gap** = BB's EV in the small tree minus BB's EV in RICH, % of the flop pot (BTN's gap is the negative).

**Pass rule**, for each tree and depth, on the flops with a RICH reference, weighted by class size:
1. weighted mean of |gap| at most 0.3 %;
2. weighted mean gap (signed) between -0.25 % and +0.25 %;
3. flops holding at least 80 % of the weight have |gap| at most 0.5 %.

**C over A**: worth recommending if C passes where A fails, or if it lowers the weighted |gap| by at least 0.15 points, without any class getting worse by
more than 0.15 points. The cost (solve time and memory against A) is reported beside it; the choice is the owner's.

**What this many flops can show.** Whether A's low BB value holds outside monotone flops, its typical size, and big differences between suit
patterns. **What they cannot:** a class's own average (one flop per class: no spread inside it), differences between classes below about 0.3 points, the
worst flop, other positions or ranges, or what happens at real 25bb ranges.

**Added 04:45 UTC, before any result at these depths** (the owner's new rule: every test covers a spread of stacks as well as flops; HANDOFF.md):
- 12bb (4.5bb pot, 10bb behind; the same 40bb-study ranges, so further from a real 12bb solve than any other depth): Kh7d2c, AhTh4c, KhKd4c, 7h7d3h, 8h4h2c,
  9h8d6c, Kh7h2h.
- 100bb (5.5bb pot, 97.5bb behind; the study's 100bb ranges): AhTh4c, 7h7d3h, 8h4h2c, Kh7h2h, as far as the money goes.
- At these depths there are too few flops for the pass rule: they show the direction only.

**Candidate chosen after seeing data** (04:58 UTC, from the sizes tried on Kh7h2h 25bb and Qh8h5h 40bb, both monotone): **D** = C plus a river b33 (flop b33, turn b75, river
b33 b75), run on every flop; and flop b33, turn b75, river b33 alone as the version of the same cost as C.
