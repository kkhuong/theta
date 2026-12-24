# FGS in postflop solves: who sits where (2026-12-24)

FGS values the end of a hand by playing the next hands, so it needs the seats. `postflop_solve` gave it the players as
[OOP, IP, others] and FGS took that for the preflop order. Heads-up that made OOP, the big blind, the small blind of this hand, so he
posted the big blind again in the next one. With more players the wrong ones paid the next blinds.

Now: `table.table_stacks` (every stack behind, preflop order, the big blind last) and `table.seats` (the places of OOP and IP). With
three or more players FGS without them is refused, as in the 3-way solver. With two players nothing is needed.

## How wrong it was

`measured.json`, `measured.txt`; made by `measure.sn OLD NEW OUT` (old build 29279339d). Blinds 100 / 50, **ante 12.5 from every
player**, FGS depth automatic (3 hands ahead with 2 to 4 players, 2 with 5 or 6), 3-way depth 1, dead button. Wide ranges, bets 33 %, 75 % and
all-in, raises all-in, stop at 0.1 % of the pot, CPU. **Payouts 60 / 40 heads-up, 50 / 30 / 20 with more** (so EVs are % of the prizes).
Boards Ks8d4c2h(7s).

| Spot (chips behind) | EV of OOP, before -> now | EV of IP | Largest change of a frequency |
|---|---|---|---|
| Heads-up river, 3 bb effective | 53.73 -> 53.78 | 46.27 -> 46.22 | 2.8 points |
| Heads-up river, 6 bb | 51.54 -> 51.58 | 48.46 -> 48.42 | 6.6 |
| Heads-up river, 6 bb, OOP has 18 | 54.28 -> 54.27 | 45.72 -> 45.73 | 2.1 |
| Heads-up turn, 5 bb | 51.73 -> 51.78 | 48.27 -> 48.22 | 1.8 |
| 4-handed river, BB v BTN, 5 bb | 25.46 -> 28.22 | 30.33 -> 30.95 | 13.0 |
| 4-handed turn, BB v BTN, 5 bb | 24.96 -> 27.59 | 30.06 -> 30.71 | 6.2 |
| 5-handed river, SB v BB, 5 bb | 19.36 -> 22.58 | 25.03 -> 26.01 | 13.1 |
| 5-handed river, BB v HJ, a 1.5 bb stack in the CO | 21.10 -> 22.65 | 24.57 -> 23.67 | 12.1 |
| 6-handed river, BB v LJ, 5 bb | 16.46 -> 17.93 | 21.36 -> 20.70 | 9.8 |
| 6-handed turn, BB v BTN, 5 bb | 16.37 -> 17.76 | 19.20 -> 20.78 | 13.9 |

The frequencies are those of OOP's first decision and of IP's answers to it. The rivers solved again to 0.02 % moved frequencies by up to 2.0
points with 4 to 6 players and up to 4.8 heads-up, and EVs by at most 0.03. So the changes with 4 to 6 players are real. Heads-up only the EV
change (0.01 to 0.06) is; the frequencies there are within the solve's own play.

ICM on the same spots, old build against new, and new with the seating given: EVs, gains, iterations and frequencies equal to the last digit in all ten.

## What changed

- `theta-study` `spots/icm.rs`: the seating, its checks (seats that act in the wrong order, an empty or missing seat, stacks that disagree), `ante_type` and
  `moving_button` of the next hands. A progressive bounty's `bounties` are in the order the table is given in: `table_stacks`, else OOP, IP, others.
- The 3-way solver takes `blinds.ante_type` and `moving_button` too; its published schema now names `table_stacks`, `blinds` and `moving_button`.
- Every way in goes through the same arguments: reports, patterns, best size, packs, queue, saved spots (`.theta`, `.cfr`), CLI `--table`, HTTP, MCP.
- The app: the Postflop form has the model FGS. A preflop line that reaches the flop knew the seats already and dropped FGS for chip EV with a wrong
  reason; it now hands over the stacks, seats, blinds, ante, button rule and depth. My hands solves ICM only: nothing to pass.
- **A dead small blind in this hand** is not an argument: the next hand's blinds follow from this hand's big blind and from who busted, so nothing after
  the hand reads it (`equity::next_hand`). In the app the box only names the seats (`.., BTN, BB`).
- Examples and data tools: `leafnet_spots::fgs_curve` already used real seats; the others run FGS preflop.

## The rules of the next hand

`crates/theta-preflop/tests/fgs_seating.rs` checks FGS against seats written out by hand: nobody, the big blind, the small blind, both, the button and the first
to act bust; 3 to 2 and 4 to 2 players; dead and moving button; depths 1 and 2; with and without a progressive bounty. `next_hand_played` is checked for every
set of busted players at tables of 2 to 7. Two differences from HRC came out (docs/reference/hrc-differences.md); HRC mode keeps HRC's numbers:

1. **Moving button, only the two blinds left** (three-handed, the button busts): HRC gives the same player the big blind twice in a row. The default now swaps
   them, preflop too. ICM does not see it.
2. **Players all-in from a blind or the ante**: an all-in small blind who is first in, and a player the ante put all-in, had a searched threshold instead of "everything".
   The search found "everything" by itself except where folding costs nothing (10 / 10 paid heads-up: it stopped at 139 of 168).
   Now they are always in. Equities moved by at most 0.05 of 100 in eight hands with 2 to 5 players (blinds 100 / 50, ante 0 or 10 from every player, payouts
   50 / 30 / 20, 60 / 40 and 10 / 10, FGS depth 1).

At most three players are all-in in a future hand. The all-in blinds keep their places; a fourth player, put all-in by the ante, is left out and loses it. A first version
reserved places for every all-in player: it kept big stacks from calling each other because of an 8-chip stack, and was dropped.

## Open

- **`continuation` has the same fault** without a seating: it plays on too, from [OOP, IP, others]. Left as it was, to the bit; it uses `table_stacks` when given.
  Whether to refuse it as FGS is to be decided.
- `theta-fgs-gpu` needs no change to its solver: its hands are settled and set up by the CPU's code (Review, below).
- `docs/guide/theta_solver.tex` has a corrected sentence; the PDF is not rebuilt (no LaTeX here).
- Amounts are hundredths of a chip. The app counts in big blinds, so an ante of 0.125 bb is taken as 0.13 there.

## Checks

Linux x86-64, CPU build, `fast-test` profile, the whole workspace with its doctests: 1,770 passed, 34 ignored, 2 failed: `golden_api` for want of the `sqlite3` program,
and an assertion new here in `multiway_correctness` that looked at a hand in which nobody busts. With `sqlite3` installed and the assertion corrected both test
programs pass in full, as do `crates/theta-api/tests/fgs_seating.rs` (added while the suite ran) and `golden_cli`. The program's code did not change after the suite started.

Two goldens were recorded again, for the `table` argument's schema and help text only: `ops_json.txt`, `help_postflop_solve.txt`. No golden with solver numbers moved.
`check-arch.sh --strict` 0, `check-docs.sh`, `secret-scan.sh` and `path-scan.sh` clean; `--features gpu-cubecl` type-checks. The app's form was solved with in a
browser (4-handed, BB v BTN). Not run: any GPU, Metal, macOS, Windows. An independent review is owed before a merge.

## Review (2026-12-24)

By an agent that did not write the branch; d291e2a5 read in full against 29279339d. **The reviewer's own fixes have not been read by anyone else.**

**The seating and both rules are right.** `crates/theta-api/tests/fgs_table.rs` is a second calculation that shares no code with the branch: players on chairs, the button
and blinds moved by the rules of play, the next hand solved by `nash` (whole ranges, ICM) instead of FGS's thresholds. Blinds 100/50, ante 12 from every player or 100 from the
big blind (blind first, ante first), payouts 50/30/20, depth 1, chip stacks from 1.3 to 40 bb, unequal:

- 2-way pots: every pair of seats at tables of 2 to 5 (blinds included), both button rules, a pot won by each and an all-in: 900 values, largest gap 0.058 of a 100 prize pool.
- 3-way pots, everybody all-in, up to two bust at once, tables of 3 to 5: largest gap 0.068.

The committed test does about half of the 2-way cases (52 s on 4 cores). Rule 2 (all-in players never fold), eleven hands with stacks the ante or a blind puts all-in: mean gap to `nash`
0.0813 without it, 0.0811 with it. HRC mode takes neither rule (planting them there fails a test).

**Found and fixed**

1. The tests run in HRC mode (`.cargo/config.toml`), where neither rule applies, so FGS's batched order of work was never compared with the classic one under them: undoing rule 1
   in it failed no test. New: `own_mode_same_bits` (fgs_batch.rs).
2. No test had a player the ante put all-in take the third place in a pot: removing that part of rule 2 failed nothing. One table added.
3. Swapping the two kinds of big blind ante failed no seating test (they differ only for a big blind who cannot pay both). New unit test.
4. The app: a preflop FGS spot with a straddle went to the flop without it, and without a word (FGS straddles the next hands too). It is now chip EV with a note.

No wrong number was found in the solver. Items 1 to 3 are gaps in the tests; the code they cover was right.

**Planted errors** (each alone; all caught in the end): the two seats swapped (heads-up, and at a table), the button one seat off, the moving button one off, no dead small blind,
the ante from the wrong player, the kinds of ante swapped, ante kind or button rule dropped (2-way and 3-way), the bounty to the wrong player, HRC's seats in the classic and the batched
order of work, rule 2 in HRC mode, parts of rule 2 left out, four in the app's form. Two change nothing by their nature: half the pot left out of the starting stacks (it orders
players who bust together, and here one at most does), and HRC's seats in the list of hands to value ahead (only the work done twice).

**`continuation` has the fault: confirmed.** Values of the two players when OOP wins a 400 pot, without the seating -> with it (blinds 100/50, ante 12 from every player, payouts 60/40
or 50/30/20; grid of 40 steps heads-up, 15 three-handed; stacks in chips):

| Table | OOP / IP |
|---|---|
| Heads-up, 300 v 900 | 48.73 / 51.27 -> 48.78 / 51.22 |
| Heads-up, 2500 v 1500 | 53.22 / 46.78 -> 53.14 / 46.86 |
| Heads-up, 4000 v 6000 | 48.50 / 51.50 -> 48.41 / 51.59 |
| BB 400 v BTN 900, SB 1200 | 31.36 / 32.28 -> 31.51 / 31.95 |
| SB 1500 v BB 2000, BTN 2500 | 32.17 / 32.47 -> 32.31 / 32.46 |
| SB 4000 v BTN 6000, BB 5000 | 31.66 / 35.12 -> 31.98 / 35.21 |

FGS with its seats right gives 48.79, 53.12 and 48.38 heads-up. With four players nothing moves until somebody busts (the model is ICM above three). Solved rivers move the same way
(BB 400 v BTN 900: 28.46 / 35.20 -> 28.90 / 34.68). **Smallest correct fix:** in `Payoffs::new` (`theta-study` `spots/icm.rs`) call `seat(table, stack, next_hands, next_hands)`: heads-up is then
seated by itself and three or more players are refused without `table_stacks`. With it: the error text names both models, the `table` schema and docs/reference/solver.md say so,
and the three-handed spot in `crates/theta-api/tests/continuation.rs` gets a seating. Not done: the model's behaviour is not this branch's to change.

**`theta-fgs-gpu` (f25bcace).** It has no second copy of the rules. The device gets each hand's end values and thresholds from `end_equities_batched` and `ThresholdSolver::new`
(`fgs/gpu.rs`, `Group::push`) and skips whatever is marked forced, first-in pushes too. In a trial merge git brings both rules in (conflicts: the golden `ops_json.txt`, to be recorded again,
and two paragraphs next to each other in docs/reference/solver.md). To change there is a test, `fgs/gpu/reference.rs`: `defined` searches first-in pushes even when they are forced and must
skip those in `push_fixed`, and `made_up` should force some. With that done in the trial merge its tests pass, the Metal source run as C++ included. Not run: CubeCL on a device, real Metal.

**Known limit, older than this branch:** three places in a future pot. With 900, 700, 8, 30 and 800 behind and an ante of 10 from every player, the first player in, the all-in button and the all-in
small blind fill them, the big blind cannot call, and FGS is 0.77 of 100 off `nash`, with rule 2 or without. The app's ante of 0.125 bb is 0.13 (Open, above).

**Checks** (Linux x86-64, 4 cores, `fast-test`; `sqlite3` installed)

- d291e2a5: every package, run in parts, doctests included: no failure.
- With the fixes: all of theta-preflop, theta-payout, theta-study and theta-server, and of theta-api the FGS, 3-way, continuation and golden tests, with theta-cli's `golden_cli`:
  no failure. The other packages were not run again: outside tests only the app's form changed.
- Trial merge onto main 5b176dfe (not pushed; no conflicts; the merge train had not landed): builds without warnings on the CPU; theta-study, theta-server, theta-cli and theta-payout in full and the
  FGS, 3-way and golden tests of theta-preflop and theta-api pass. The other suites, and the branches waiting for the train, were not tried on it; the golden `ops_json.txt` conflicts there at
  the latest with theta-autosize-complete: record it again.
- Type-checked: Windows (gnu), macOS arm64 with `gpu` (C parts stubbed), CubeCL. The warnings with CubeCL are in theta-postflop, which this branch does not touch. Clippy: none on changed lines.
  Goldens: only the `table` text and schema moved, as stated above.
- `check-docs.sh`, `check-arch.sh --strict`, `secret-scan.sh`, `path-scan.sh`: clean. rustfmt: new test files are formatted; the engine files were not before and are not now.

Not covered: a run on any GPU, macOS or Windows; the form in a browser (checked in node); tables of 6 and more, bounties, and depth 2 and more against `nash`.

Owed on the Mac, from `theta/` (no Metal code changed; this is the platform):

    cargo test --profile fast-test -p theta-preflop --test fgs_seating --test fgs_batch
    cargo test --profile fast-test -p theta-api --test fgs_seating --test fgs_table --test multiway_correctness
    cargo test --profile fast-test -p theta-server --test postflop_form

### The reviewer's commits, read by the branch's author (2026-12-24)

a224dbb8 and 9eaeee27 were read in full; both are right. FGS plays the next hands with this hand's straddle, so a form without one cannot hold such a spot.
Each new test fails without what it covers: the form's straddle check removed (`postflop_form.mjs`), HRC's seats in the batched order (`own_mode_same_bits`), the ante's all-in player
not held in for the third place (`players_all_in_from_the_blinds_or_the_ante_never_fold`), the two big blind antes swapped (`each_kind_of_ante_is_its_own`), OOP and IP swapped
(`fgs_table.rs`: 3.5 of 100 off, bar 0.1). The review is also right that `theta-fgs-gpu` needs no change in its solver.
`continuation`: fixed on `theta-continuation-seating`, on top of this branch.
