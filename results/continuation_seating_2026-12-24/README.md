# The continuation model in postflop solves: who sits where (2026-12-24)

Branch `theta-continuation-seating`, on top of `theta-fgs-postflop-seating`. The continuation model (experiment E1) plays the rest of the tournament, so it depends on the seats as FGS
does. A postflop spot gave it OOP, IP, others as the preflop order: with two players left OOP, the big blind, became the small blind and posted the big blind twice in a row.

Now, by the same rule as FGS (`Payoffs::new`, `theta-study` `spots/icm.rs`): with two players left IP is the button and small blind and OOP the big blind; with three or more the solve is
refused without `table.table_stacks` and `table.seats`. Preflop (`nash`) always had the seats and is unchanged, and so are all other models.

**How wrong it was** (measured by the review of the FGS branch, `results/fgs_postflop_seating_2026-12-24/README.md`; blinds 100/50, ante 12 from every player, payouts 60/40 or 50/30/20): the
values of a hand's end were off by 0.05 to 0.1 of 100 with two players left and by up to 0.33 with three.

**Tests:** `the_continuation_model_is_seated_too` (`spots/icm.rs`): refused without seats; with them each end is worth the same as the same hand preflop, two and three players. It fails before the fix.
The three-handed spot in `crates/theta-api/tests/continuation.rs` has a seating now. Golden `ops_json.txt`: the text of `table` only.

**Checks** (Linux x86-64, CPU, `fast-test`):
theta-study and theta-cli in full, and of theta-api the unit, golden, FGS, 3-way, continuation, ICM and postflop solver tests: no failure. The rest of the workspace was not run again.
`check-docs.sh`, `check-arch.sh --strict`, `secret-scan.sh`, `path-scan.sh` clean. No GPU, macOS or Windows run. An independent review is owed.

## Review (2026-12-24)

By the agent that reviewed the FGS branch and did not write this fix; 02230e5f read in full against 80693a079. The fix is right and needed no change. **The reviewer's own commit (a test, two lines in
docs/reference/solver.md, this section) has not been read by anyone else.**

**Values.** New test in `crates/theta-api/tests/fgs_table.rs`: the next hand's seats from the chair simulation, that hand solved by `nash` with the same model on its ends. Blinds 100/50, ante 12 from every
player, dead button, payouts 60/40 or 50/30/20, a 300 pot won by OOP and by IP, every pair of seats. Largest gap, of 100:

| Stacks behind (chips; big blind last) | With the fix | With the old seats |
|---|---|---|
| 900, 300 | 0.003 | 0.059 |
| 300, 900 | 0.003 | 0.060 |
| 1500, 2500 | 0.007 | 0.094 |
| 6000, 4000 | 0.009 | 0.079 |
| 1200, 700, 2100 | 0.074 | 0.660 |

The three-handed gap is the model's grid of stacks: 0.326 at 15 steps, 0.085 at 30, 0.074 at 45 (used). With two players the table without a seating gives the same bits as the seated one. `nash` shares the model
here, so this checks the seats, not the model.

**Ways in.** Refused without the seating, with the text that says what to add, and solved with it: `postflop_solve`, `postflop_report`, `postflop_best_size`, `postflop_patterns`, CLI `--table`. The queue
passes its arguments to `postflop_report` (read, not run). A `.theta` file keeps the seating. 3-way solves and `postflop_auto_sizing` do not take the model at all; theta-play does not use it; the app's form opens such a spot as
chip EV with a note, as before. The solve cache's key has the build in it, so an older program's answers cannot come back.

**Planted error:** the model taken out of the rule again fails both tests.

**Older limit, written into solver.md:** in later hands the model always uses the dead button rule and plays a dead small blind as a posted one (0.06 to 0.11 of 100 with stacks 1500, 3100, 800, 20 steps). Preflop has it too.

**Checks** (Linux x86-64, CPU): theta-study and theta-cli in full; of theta-api the unit, golden, FGS, 3-way, continuation, ICM, nodelock, report, queue, pattern, save and solver tests: no failure. Golden `ops_json.txt`:
one text, the description of `table`. `check-docs.sh`, `check-arch.sh --strict`, both scans clean. Merges onto main 5b176dfe without conflicts (not built there). Not run: the other packages, GPU, macOS, Windows, bounties
(the model has none), four players and more against `nash`.
