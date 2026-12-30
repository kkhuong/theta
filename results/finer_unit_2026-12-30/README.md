# New hands are counted in at most a thousandth of a big blind (2026-12-30, branch theta-finer-unit-1230)

The engines count whole units of chips. Until today a unit was a hundredth of a typed chip, and finer only where a typed amount needed it, so a hand
typed in big blinds shared its pots out in steps of 0.01bb. The line to change: `SMALLEST_OF_BIG_BLIND` (0.001) in `crates/theta-preflop/src/grain.rs`.

**The grains stay three** (units of 1/100, 1/10,000 and 1/1,000,000 of a chip). A new hand gets the coarsest that holds its amounts and is at most that share of
its big blind: with a big blind of 1 that is 0.0001bb, finer than asked. No grain of 1/1,000 was added: older programs would refuse its files,
and with the three a hand in big blinds is, to the bit, the hand with 100 in chips that was solved before. So 0.001 and 0.0001 give the same count at a big blind of 1.

## What it could break (written before the first edit)

| | |
|---|---|
| who picks a grain | `nash` (all engines, live sessions, `tree_preview`, `hand_config`, library lines, scripts, Play and imports go through it), 3 and more players after the flop, the table of a 2-way spot with payouts, `bubble_factors` and its export, `mtt_stacks`. All ask `theta_study::equity::grain_of`, which asks `Grain::for_hand` |
| no big blind named | after the flop, and in `bubble_factors` and `mtt_stacks` without `big_blind`: the amounts alone decide, as before |
| HRC mode | hundredths, unchanged |
| silent faults | a file solved again by today's choice; an answer from the solve cache; a training record that follows a default. Each has its answer below |

## Files

Every `.theta` list and `.hrcz` says its grain already (`parts_of_a_chip`, `handdata.chipScale`) and is opened, shown and solved on by it. What did not carry it were the
arguments that a file gives back to be solved again (the app's forms, `hand_config`, `postflop_load`, `postflop_load_multiway`): solved as a new call, the hand would have got the choice of
the day. They now name `parts_of_a_chip` where that differs, as they name `rules`, and the app's forms keep it until the blinds change.
A `.cfr` (parked) seats its table by its list, not as a new call. The cache's key names the grain. A recipe of the data generator says its grain: records stay as they were.

An `.hrcz` and a JSON export of a hand in big blinds hold it in chips a hundred times larger, as those of finer hands did before: HRC shows a big blind of 100.
Hand histories stay in hundredths where the table's own amounts are (a bet of 5.175 is written 5.18, and the pots add up from what is written). The app shows sizes rounded, as
before. Action labels of the API are exact, being names: `R5.175` where it said `R5.18`; a nodelock written with the old label finds nothing and says so.

## Proof

- pots_check `pre 460` (six players, satellite, stacks in big blinds): the tie of all six was 0.376 of a seat of 100 off, now 0.0037, and is the number of the hand in chips to the bit.
- 110 random hands in big blinds, 2 to 8 players, chip EV, rake, ICM, satellites: each is, to the bit, what the old program gives for the same hand typed in chips of 1/100 of a blind.
  Old against new, the largest change of an EV: exact engine 0.007bb (median 0.001) and 0.08 of prizes of 100 a seat; Monte Carlo at 20,000 deals 0.24bb, where another seed of the old
  program moves EVs by up to 0.22bb. The causes: odd units of shared pots, bets that follow the action (2.3x of 2.25 is 5.175, was 5.18), and other deals once a strategy differs.
- pots_check with every amount in big blinds, all ok: `pre` 1 3 5 460, `short` 1 to 6, `nine` 2 4 (`nine` 3 was stopped, its checker was slow).
- 12 random hands typed in chips (big blind 100): the same to the bit.
- `theta-api/tests/finer_unit.rs`: files in each of the three grains, preflop (`.theta`, `.hrcz`, exact), 3-way and 2-way: opened, solved on, solved again.

## Speed

Medians of 5, old and new in turn, 4 cores, fast-test build, six players in big blinds, ante 0.12bb from every player: exact engine, chip EV, 60 iterations 3.61 -> 3.68 s; the
same under ICM 3.21 -> 3.26 s; Monte Carlo, general tree, 1M deals 1.40 -> 1.43 s. The five runs of one program are 0.1 to 0.2 s apart. The tree and its tables are those of the same hand in chips.

## Recorded answers that move

All have a big blind of 1 (largest change). Recorded on this branch, these files and no others.

| golden | largest change |
|---|---|
| `golden_api` `gui_nash_session` | value of a hand 0.0047, EQR points of one hand 0.045, frequency 0.2 points |
| `models_preflop` | one action's frequency 23 points, the free SB's raise 7.7 (8.9 -> 16.6 %): 150 iterations. The hand without models at 3,000: 15.3 % old, 15.2 % new, EVs 0.0002bb apart |
| `nash_eq_eqr` | EV 0.00015bb, frequency 0.06 points |
| `nash_fgs_depth1` | EV 0.0049 of prizes, frequency 0.6 points |
| `nash_general_tree` | EV 0.011bb, frequency 4.9 points |
| `nash_leafnet_icm` | EV 0.0049 of prizes, frequency 3.7 points, other deals |
| `nash_pushfold_3way_icm`, `nash_pushfold_hu` | exploitability in the last digit (1e-14) |
| `nash_splash` (`golden_api`, `golden_cli`) | frequency 0.3 points; the settings hold the hand in chips a hundred times larger, with `chipScale` |
| `golden_cli` `ops_json` | the new argument `parts_of_a_chip` |

## Split pots (the same day, the owner's rule)

"Chop as even as possible; the leftovers one unit each from the worst position to the best until they run out." What a pot does not divide into went to one player, the tied one who had put in least
(HRC's rule, which HRC mode keeps). Now each tied player gets one unit in turn: small blind first, button last; heads-up and after a dead small blind the big blind first. A unit is
what the hand is counted in (0.0001bb at a big blind of 1). The rule is `theta_cards::pots::chop`, asked by the preflop engine's `end_state` (Monte Carlo, FGS's next hands and 2-way
payouts go through it), the ends with 3 and more players, written histories and Play; the reference solver writes it out by itself, to check the others. Two players under chip EV halve a pot
exactly, in doubles. The FGS method number is 2: values kept in older files are worked out again, and that is said. Old files open and solve on; their next solves split by the new rule.
