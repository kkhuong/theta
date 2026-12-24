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

**Older limit, written into solver.md** (the dead small blind is fixed since, next section)**:** in later hands the model always uses the dead button rule and plays a dead small blind as a posted one (0.06 to 0.11 of 100 with stacks 1500, 3100, 800, 20 steps). Preflop has it too.

**Checks** (Linux x86-64, CPU): theta-study and theta-cli in full; of theta-api the unit, golden, FGS, 3-way, continuation, ICM, nodelock, report, queue, pattern, save and solver tests: no failure. Golden `ops_json.txt`:
one text, the description of `table`. `check-docs.sh`, `check-arch.sh --strict`, both scans clean. Merges onto main 5b176dfe without conflicts (not built there). Not run: the other packages, GPU, macOS, Windows, bounties
(the model has none), four players and more against `nash`.

## The dead small blind (2026-12-24)

Branch `theta-continuation-dead-sb`, on top of the review above; asked for by the owner. When the big blind busts with three or more players left, nobody posts the small blind in the next hand. The model
valued that hand as if somebody did, postflop and preflop. Now it is a state of its own (`theta_preflop::continuation`, `Table::value_dead`): each grid state's hand solved once with `skip_sb` against the
finished table. No extra iteration is needed, because no hand leads back to a dead small blind with as many players. `nash`'s `start_equity` with `skip_sb` uses it too.

4-handed, stacks behind 900, 1400, 1100 and 500 (BB), pot 300, blinds 100/50, ante 12 from every player, payouts 50/30/20, 45 steps; the BB loses all-in. Value of the winner, of 100:

| Winner | Now | `nash` with a dead small blind | `nash` with a posted one |
|---|---|---|---|
| CO | 35.404 | 35.415 | 35.531 |
| BTN | 39.359 | 39.343 | 39.507 |

**Cost and what moves:** a table with three players or two never meets one: same bits, same time. 4-handed preflop (1500, 2000, 900, 1100; 30 steps): 72.6 s before, 80.4 s now; EVs moved by up to 0.0008, as
the BB seldom busts there. **Not covered:** `moving_button` in later hands (still the dead button rule there); GPU does not apply; macOS and Windows not run.

Tests: `a_dead_small_blind_is_a_hand_of_its_own` (continuation.rs), `the_continuation_model_plays_a_dead_small_blind` (theta-api `fgs_table.rs`). Dropping the flag between hands, or solving the state with a posted
blind, fails them.

Checks (Linux x86-64, CPU, `fast-test`): theta-preflop, theta-study, theta-cli, theta-hrc and theta-library in full; of theta-api the unit, golden, FGS, continuation, ICM, save, file and solver tests: no
failure, no golden moved. `check-docs.sh`, `check-arch.sh --strict`, both scans clean; no compiler warning, no clippy one on changed lines. The other packages were not run.

**An independent review of this part is owed.**

### Review of the dead small blind (2026-12-24)

By the agent that wrote the seating fix this builds on, and not this change; 6eac6a6d read in full against 3597513b2, which was read too (a test, two lines of text: right). **The code is right and needed no change.**

- **Which hands:** with a dead button the big blind moves to the next player in and the small blind to the chair of the old big blind, so it is dead exactly when the big blind busted and three or more are left. Every way
  of busting at tables of 3 to 7 checked on chairs against the rule in `equity::next_hand`: same seats, same dead small blinds. The small blind or the button busting, or a short big blind who survives, leaves none.
- **The finished table:** a dead hand leads to a normal one or to fewer players, so one solve is enough. The states with fewer players are solved after their own sweeps end and before the next count starts.
- **Bits:** old program against new: 2 players (with and without a dead small blind), 3 players (ante from everybody; big blind ante with a moving button) and 4 with a moving button: every number of the answer the same.
- **Cost:** 4-handed preflop (1500, 2000, 900, 1100, ante 12 from everybody, 45 steps, 4 cores): 315 -> 326 s, one run each. The extra solve starts on one of the threads that value the ends and has that thread only,
  while the others wait. At 4 % not worth changing. Like the table itself it does not stop on a cancel.
- **A larger case:** with a big blind ante of 100 and the big blind down to 300 (1500, 2000, 900, 300; 16 steps) EVs move by up to 0.07 of 100, against 0.0008 to 0.007 without such a short big blind.
- **New test**, `only_a_busted_big_blind_leaves_a_dead_small_blind`: nine kinds of end at tables of 3 to 5, ante from everybody and from the big blind, four players left with a dead small blind included (not covered before).
- **Planted errors**, all caught: the flag dropped between hands (by the new test and by `fgs_table`, not by the older unit test), the state solved with a posted blind, the state solved before the table converged.

**The reviewer's commit (this section, one test) has not been read by anyone else.** Run: the continuation tests of theta-preflop and theta-api, clippy on theta-preflop (nothing on changed lines). The other suites are the author's
(above). Not run: macOS, Windows.
