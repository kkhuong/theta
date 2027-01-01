# The pass over rare spots: measured (2027-01-01)

What `rare_spots: "all"` does on five tables, two seeds each. The plan and its first test against GTO Wizard:
`docs/design/finish_rare_spots_2026-12-29.md`; how the deals below a rare spot are dealt: `results/rare_dealing_2026-12-31/`. The pass is off by default.

**Result.** The pass solves every marked spot. On ICM tables two seeds then agree within 0.2 to 2.7 points a hand, where they were 15 to 20 apart with
48 to 71 % of the hands never dealt. Common spots do not change. On ChipEV tables it helps less: 8 to 16 points a hand stay, and with raises the
average action frequency is further apart than before.

## Settings

Release build, 4 cores (cloud container), 4 threads, CPU, Monte Carlo, pruned sampling, flops checked down, seeds 1 and 2, 100,000 deals a spot.

| Table | Stacks (chips, first to act first) | Blinds, ante | Payouts | Tree |
|---|---|---|---|---|
| satellite | 4550 1000 1250 367 927 163 1255 740 | 50/100, 12.5 from everyone | ICM, 4 x 250 | all in or fold |
| satellite, raises | the same | the same | the same | 2.2bb, 2.5x, all-in; flats per raise 1, 1, 0, 0 |
| bounties | 1000 1500 800 1200 2000 600 1400 1000 | 50/100, 12.5 from everyone | ICM 400/300/200/100, progressive bounties of 50 each | all in or fold |
| ChipEV | the same stacks as bounties | 50/100, big blind ante 100 (blind first) | chips | all in or fold |
| ChipEV, raises | 2500 2000 1800 3000 2200 2500 | 50/100, big blind ante 100 (blind first) | chips | as satellite, raises |

## Two seeds, before and after

"A hand": for every hand the action that differs most, all hands weighted by combos, hands never dealt left out. "Frequency": the same for the
decision's average. Only the spots not solved in both seeds' plain solves.

| Table, deals of the solve | Spots solved by the pass | Solve, s | Pass, s | A hand, points: before, after | Frequency: before, after | Hands never dealt before |
|---|---:|---:|---:|---:|---:|---:|
| satellite, 2M | 151 / 151 | 3 | 9 | 15.0 → **0.22** | 2.64 → 0.13 | 71 % |
| satellite with raises, 2M | 2,786 / 2,783 | 6 | 151 / 144 | 20.1 → **2.67** | 3.13 → 1.07 | 55 % |
| bounties, 2M | 160 / 160 | 2.5 | 5 | 17.9 → **0.43** | 2.29 → 0.17 | 48 % |
| ChipEV, 2M | 127 / 122 | 2.7 | 3 | 26.6 → **9.4** | 2.51 → 1.89 | 20 % |
| ChipEV, 20M | 99 / 100 | 24 | 2 | 24.8 → **7.6** | 2.36 → 1.29 | 14 % |
| ChipEV with raises, 2M | 1,104 / 1,106 | 3.6 | 16 | 26.8 → **16.0** | 2.91 → **3.70** | 17 % |
| ChipEV with raises, 20M | 889 / 889 | 31 | 14 | 25.0 → **13.7** | 2.90 → **4.93** | 10 % |

None was refused or left on these tables. Common spots, two seeds apart before and after, points a hand: 2.3 and 2.2 (satellite), 7.6 and 7.5 (with
raises), 1.9 and 2.0 (bounties), 1.5 and 1.5 (ChipEV 20M), 3.3 and 3.3 (ChipEV with raises 20M). (With four threads two runs of one seed differ a
little; with one thread the common decisions are the same to the last bit: `crates/theta-api/tests/rare_spots.rs`.)

**Why ChipEV with raises stays apart.** The pass with two seeds over the *same* solved hand (20M) is still 9.8 points a hand apart over all its rare spots,
on the satellite 0.20. So most of it is the noise of 100,000 deals between actions that are worth nearly the same, and the rest the ranges each
solve hands down. Why the averages agreed better before the pass was not looked into; hardly trained strategies that all stand near the same mix
would do it.

Ten times as many deals a spot (1,000,000, tried once with an earlier way of dealing) brought those 9.8 points down to 6.4, for about 88 s instead of 17.

## Without the pass

Three hands, one thread, the program before this work against this one: every strategy and EV is the same to the last bit, in fixed and in HRC mode. What
differs in fixed mode: hands never dealt are null instead of a mix, and the averages leave them out.

## Not done

- No comparison with GTO Wizard after this work; the one in the design document was made with `solve_branch` by script.
- No 9-handed table, no FGS, no flop values, no GPU (the pass runs on the CPU).
- The pass was not timed after a long solve of the table with raises: more deals leave fewer spots, so 2M is the slow case.

`tools/pass.mjs THETA TABLE DEALS [THREADS]` makes the second table.
