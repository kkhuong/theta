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
