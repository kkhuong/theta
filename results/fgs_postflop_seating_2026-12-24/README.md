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
- `theta-fgs-gpu` has its own copy of the future-hand solver: `never_fold_all_in` and `next_hand_played` have to reach it in that merge.
- `docs/guide/theta_solver.tex` has a corrected sentence; the PDF is not rebuilt (no LaTeX here).
- Amounts are hundredths of a chip. The app counts in big blinds, so an ante of 0.125 bb is taken as 0.13 there.

## Checks

Linux x86-64, CPU build, `fast-test` profile, the whole workspace with its doctests: 1,770 passed, 34 ignored, 2 failed: `golden_api` for want of the `sqlite3` program,
and an assertion new here in `multiway_correctness` that looked at a hand in which nobody busts. With `sqlite3` installed and the assertion corrected both test
programs pass in full, as do `crates/theta-api/tests/fgs_seating.rs` (added while the suite ran) and `golden_cli`. The program's code did not change after the suite started.

Two goldens were recorded again, for the `table` argument's schema and help text only: `ops_json.txt`, `help_postflop_solve.txt`. No golden with solver numbers moved.
`check-arch.sh --strict` 0, `check-docs.sh`, `secret-scan.sh` and `path-scan.sh` clean; `--features gpu-cubecl` type-checks. The app's form was solved with in a
browser (4-handed, BB v BTN). Not run: any GPU, Metal, macOS, Windows. An independent review is owed before a merge.
