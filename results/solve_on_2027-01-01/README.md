# A part of a hand solved on its own (2027-01-01)

Raw rows behind [docs/design/solve_on_from_here_2027-01-01.md](../../docs/design/solve_on_from_here_2027-01-01.md), which says what they mean.

- `safe.txt`: `solve_on_bench SPOT ITERATIONS EVERY`: the whole hand before and after the turns or rivers behind one line were solved on from there, with the ranges as they come and guarded.
  Without the check of `postflop_solve_on`, which puts the old numbers back where the whole hand would be worse: no row here is what a user gets.
- `sizes_every_card.txt`: the same on every card (2000 iterations; the flop 500, every 5th card), the last line of each run. The words after the size: `everywhere`, `one-size`.
- `sizes.txt`: `solve_on_bench sizes SPOT ITERATIONS EVERY`: another bet size tried at one decision, against the whole hand solved with it. Short spot: 400 9; flop to turn: 120 11; deep: 150 11; the others: 400 9.

Synthetic spots (in the example's head), no ante, chip EV but for `turn-river-icm` (plain ICM, four players left, payouts 50/30/20). Release build, 4 virtual cores (x86-64, a cloud machine), CPU only; the times are
of one run each. The first rows of the spots in the design note are from other cards (every 4th to 12th), so single numbers differ a little.

`far_*.txt`: how far off a tried size is by how far it is from the one bet of the tree (`solve_on_bench far all 3`; the other three `far all 4` with `here`, `no-all-in`, `no-all-in here`), 2027-01-02, 4 cores.
What was made of them: docs/design/solve_on_from_here_2027-01-01.md.
