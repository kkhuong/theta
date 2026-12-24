# Bunching: what each method costs, on 35 flops

2026-12-23/24. Question: how much does ignoring the folded cards lose, and how much of that does the cheap `marginal`
method recover? Heads-up postflop, chip EV, no ante postflop; folding ranges from 8-max trees with a 1bb BB ante. Six
players folded. The losses are to a perfect opponent in the `separable` game, in % of the pot.

| List | Flops | Solved to | Ignoring bunching: mean (range) | `marginal`: mean (max) | Time per iteration (median), `marginal` / `separable` |
|---|---|---|---|---|---|
| 1: `../gpu_cloud_bunching_spots` | 16 | 0.2 % | 1.47 (0.54 to 4.20) | 0.019 (0.066) | 1.12x / 4.75x |
| 2: `../gpu_cloud_bunching_boards` | 19 | 0.3 % | 1.34 (0.37 to 4.38) | 0.016 (0.050) | 1.13x / 4.79x |
| Both | 35 | | 1.40 (0.37 to 4.38) | 0.017 (0.066) | 1.13x / 4.76x |

- List 2 fills in the board types: three-broadway, connected, dry, low, two-tone, monotone, paired and trips flops, 16
  single-raised BTN vs BB pots and 3 three-bet pots. No type is a bad case for `marginal`.
- `../gpu_cloud_bunching_spots2` holds two 3-bet pots against a weight per hand pair (`exact`), which with six folded
  players counts them in two groups of three and so is not ground truth.
- The losses are smaller than the solving accuracy: read "0.02" as "too small to resolve".
- Not covered: ICM, richer bet menus, other folding ranges, three live players, and GPUs (this method runs on the CPU).
- The default stayed `separable` here. Since 2026-12-24 it is `marginal`, on wherever a solve knows who folded
  (`results/bunching_default_2026-12-24`).

Method, limits and every spot: `paper/cheap_bunching.pdf`. Settings and results are in each list's `spots`
folder, the solver's printout in `raw`; machine and cost in `../gpu_cloud/ledger.tsv`.
