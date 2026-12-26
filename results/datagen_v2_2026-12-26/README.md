# Checks made while the data generator was rebuilt (2026-12-26)

Linux, 4 cores shared with other work, profile fast-test. Code: commit of this folder. Programs: `crates/theta-api/examples/`.

## Two ways to work out tournament ICM (`icm_two_ways`, `icm_method`)

- **Subtracting whole prizes loses nothing that matters**: against the difference worked out directly, at worst 1.5e-14 of the pot's
  worth over 300 drawn tournaments (`icm_two_ways.txt`).
- **The default method (HRC's integral with 9 to 99 players at other tables) is less exact than DE-ICM.** 822 invented satellite
  spots, 108 of them with 11 or more left: off by more than 0.01 % of the pot's worth in 3, by 0.03 % at most (`icm_spots.txt`).
  In made-up extremes (1,000 bb against 20 bb, 42 left) 2.9 %. A third way, the subset recursion, agrees with DE-ICM.
- **On the three worst ordinary spots** a solve changed one hand's EV by at most 0.51, 0.03 and 0.05 % of the pot, the first
  decision's frequencies by 0.11 points or less on average. No spot found where a player would play differently.
- **DE-ICM is also the faster one** (`icm_cost.txt`; CPU time under load, so rough): one table of 8 with 20 left 31 against 173
  microseconds, with 50 left 32 against 1,225. A preflop hand with 20 left and 100,000 sampled hands: 4.5 against 11.1 seconds.
  A flop solve: no difference, it asks for few values. 99 left was not measured.

## All-ins that leave a hair (`double_allin.txt`)

With pots in fractions of a big blind a called all-in can leave 1e-15 behind, and the tree goes on: "check or bet 0" on the next
street. Found in 13 of 822 invented satellite spots (numbers 9050022, 9500001, 9500005, 9500081, 9500215, 9500270, 9500335, 9500340,
9500366, 9500413, 9500453, 9600001, 9600086); in none of 2,100 drawn spots of recipes 1 to 8 and none of 5,044 older
training spots, whose pots are whole numbers. The flop decisions of the 31 solved satellite lines read here have none. Expected effect: bigger trees
and slower solves, not other values, since folding to a bet of nothing never pays; not measured.

## Two spots that do not converge (`stuck/`, calls of `postflop_solve`)

Nine left for eight seats, two big stacks, the pot worth almost nothing to them, 400 iterations: `mix8_7000145` ends at 78 % of the
pot's worth with t^2 and 1,707 % with DCFR+, `mix2_7000030` at 5.3 % and 2.6 %. An all-in there risks many thousand times what the pot
is worth, so the gain as a share of the pot's worth is a hard measure.
