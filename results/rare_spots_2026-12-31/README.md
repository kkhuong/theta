# The pass over rare spots: measured (2026-12-31)

What `rare_spots: "all"` does on five tables, two seeds each, and whether the weighted dealing of step 6 gives the same answers. The plan and
its first test against GTO Wizard: `docs/design/finish_rare_spots_2026-12-29.md`. The pass is off by default.

**Result.** The pass solves every marked spot; on ICM tables two seeds then agree within 0.2 to 2.7 points a hand, where they were 15 to 20 apart
with up to 72 % of the hands never dealt. Common spots do not change. On ChipEV tables it helps less: 8 to 16 points a hand stay, and with raises
the average action frequency is further apart than before.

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
| satellite, 2M | 151 / 152 | 2.7 | 15 | 14.9 → **0.21** | 2.35 → 0.11 | 72 % |
| satellite with raises, 2M | 2,809 / 2,781 | 5.3 | 173 / 156 | 20.0 → **2.72** | 3.12 → 1.18 | 56 % |
| bounties, 2M | 160 / 160 | 2.4 | 4.8 | 17.9 → **0.44** | 2.67 → 0.19 | 48 % |
| ChipEV, 2M | 124 / 123 | 2.6 | 2.7 | 26.3 → **9.4** | 2.89 → 1.78 | 20 % |
| ChipEV, 20M | 100 / 101 | 24 | 3 | 24.7 → **7.8** | 2.46 → 1.33 | 15 % |
| ChipEV with raises, 2M | 1,102 / 1,105 | 3.5 | 16 | 26.8 → **16.2** | 2.86 → **4.04** | 17 % |
| ChipEV with raises, 20M | 887 / 892 | 30 | 14 | 24.9 → **13.6** | 2.67 → **3.99** | 11 % |

None was refused or left on these tables. Common spots, two seeds apart before and after: 2.2 and 2.4 (satellite), 7.5 and 7.4 (with raises), 2.0 and
2.0 (bounties), 1.5 and 1.5 (ChipEV 20M), 3.3 and 3.2 (ChipEV with raises 20M) points a hand. (With four threads two runs of one seed differ a little;
with one thread the common decisions are the same to the last bit: `crates/theta-api/tests/rare_spots.rs`.)

**Why ChipEV with raises stays apart.** The pass with two seeds over the *same* solved hand is still 9.7 points a hand apart, of the 13.6. So
most of it is the noise of 100,000 deals between actions that are worth nearly the same, and the rest the ranges each solve hands down. Before the
pass the averages agreed better because hardly trained strategies all stand near the same mix.

Ten times as many deals a spot (1,000,000, a test build) bring those 9.8 points down to 6.4, for 88 s instead of 17. So on ICM tables more deals are not
needed, on ChipEV tables they help slowly.

## Weighted dealing against drawing again

The pass over one solved hand, by the program before step 6 (draws every hand again until all fit) and after it (`mc/tightest.rs`, where fewer than one
draw in 400 fits).

| Hand | Spots | Drawn, two seeds | Weighted, two seeds | Drawn to weighted (three pairs) | Pass, s: drawn, weighted |
|---|---|---:|---:|---:|---:|
| satellite, 2M | all 152 | 0.21 | 0.22 | 0.18, 0.19, 0.20 | 16.7, 17.6; 13.0, 14.0 |
| satellite, 2M | 37 with five or more in the pot | 0.12 | 0.13 | 0.12, 0.12, 0.13 | |
| ChipEV with raises, 20M | all 1,170 rare ones | 9.67 | 9.78 | 9.58, 9.63, 9.76 | 14.8, 15.7; 17.0, 17.3 |

Points a hand; the EV differences between going in and not behave the same way (satellite: 5.16 and 5.05 for two seeds, 4.1 to 5.0 between the ways).
So the answers are the same within the noise of two seeds. On these two hands it saves little or costs a little. Where it counts is the satellite with raises
(one solved hand, 2M deals, one run each): **227 s instead of 507 s** for its 2,781 spots, because a few spots take most of the time when they are drawn again. In the
worst spot that is not refused about one draw in a million fits; drawn again, that one spot alone could take longer than all the others.

The exact case is a unit test: three tight ranges on aces and kings and a wide one, 400,000 weighted deals against every deal there is, each combination of
hands within five standard errors. With the weights left out that test fails.

## Without the pass

Three hands, one thread, the program before this work against this one: every strategy and EV is the same to the last bit, in fixed and in HRC mode. What
differs in fixed mode: hands never dealt are null instead of a mix, and the averages leave them out.

## Not done

- No comparison with GTO Wizard after this work; the one in the design document was made with `solve_branch` by script.
- No 9-handed table, no FGS, no flop values, no GPU (the pass runs on the CPU).
- The pass was not timed after a long solve of the table with raises: more deals leave fewer spots, so 2M is the slow case.

`tools/pass.mjs THETA TABLE DEALS [THREADS]` makes the second table, `tools/dealing.mjs DRAWN WEIGHTED FILE` the third (`DRAWN`: a build of the commit before step 6).
