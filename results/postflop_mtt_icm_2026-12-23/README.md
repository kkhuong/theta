# Tournament ICM in the flop solver's own payoffs (2026-12-23)

**What changed.** `Game::set_icm` (theta-postflop) and the training-data labels (`realize::FlopIcm`) now take the whole field
left, at any table, in place of one table of at most a few players. `postflop_solve` already valued `mtt_icm`; the path the
leaf net's training data uses did not.

- Up to 10 players left: Malmuth-Harville by subsets, bit for bit the numbers from before.
- Above 10: DE-ICM (`theta_payout::mtt_de`), the same model computed by quadrature. All end states of a tree are valued in one
  call. A busted player takes the prize of the places below everyone left (shared with anyone else already busted).
- The kernels (CPU, Metal, CubeCL) do not change: all read the same payoff table.

**Ante structure:** none. The tests are postflop spots; the dead money is in the pot.

## Checks

| Check | Result |
|---|---|
| theta-payout: 2 to 10 players the subset recursion bit for bit, 11 to 15 within 1e-11 of the prize pool of it, busted players included; 62 players against HRC's integral within 1e-6 | passes |
| theta-postflop `realize` and `payoff` tests (CPU), with a field of 180, 27 paid: far from the money and on the bubble | 19 passed, 1 ignored |
| CubeCL against the CPU, a field of 120 with 18 paid, river and turn (`utility_tables_against_the_cpu`, lavapipe) | passes: EVs within 0.00001 prize units, frequencies within 0.03 points ([cubecl_lavapipe.txt](cubecl_lavapipe.txt)) |
| Metal and CUDA | not run; the same test covers them |

## Left

- The spot generator for training data (branch `theta-datagen-draw-v3`) still refuses `mtt-icm`: its records keep the table's
  stacks only, and the rest of the field has to be drawn and recorded first. No data was collected.
