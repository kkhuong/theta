# pots_check: Theta's answers in pots of 3 to 5, checked from outside

A small program of its own (std only, no theta crate) that reads a call and Theta's finished answer and works the hand out again: own hand
ranking, own deck, own betting rules, own side pots, own prizes. It was written from the user's documentation and Theta's answers alone;
Theta's source and tests were not read. Keep it so: a mistake shared with the engine is a mistake nobody finds.

    ./run.sh FROM TO ["river turn pre short side"]     # seeds; one line a spot; needs a built theta (THETA=path, JOBS=spots at once, OUT=folder)
    node sum.js out/log.txt                      # the largest differences per kind
    cargo test --release                         # the calculator against hand-worked spots and a second slow way

A line says `ok` or `BAD`; a BAD spot keeps its call and answers in `out/<kind>-<seed>/` (`pots_check check spot.json a*.json -v` shows more).

| Kind | What |
|---|---|
| `river` | 3 and 4 players: chip EV, rake, ICM (with other tables), MTT ICM, satellite, knockout, progressive; unequal stacks, a player all-in before, bunching, one-hand ranges, equal ranges, nodelocks |
| `turn` | 3 and 4 players, every river card |
| `pre` | all-in or fold, 3 to 8 seats: the exact engine (3 per pot) and Monte Carlo (4 to 6 per pot); the folded hands are really dealt |
| `short` | all-in or fold with different stacks, 3 to 9 seats, up to 6 in the pot, 2 to 5 side pots; seats that start with 0.05 to 1.5 big blinds; no ante, regular antes, both orders of the big blind's ante, splash; chip EV, ICM, bounties |
| `side` | rivers and turns with one or two players all-in before the board for less than the others, and more all-ins after it (fault 1 below) |

Every postflop spot is saved, opened again and read from the file.

## What is compared

- `dEV`, `dHand`: EV of the range and of each hand under Theta's strategies. `dGain`: the best-response gain. `gain`: the largest gain itself.
- `dNode`, `dNodeHand`: values at the decisions reached at least 1 % of the time. Theta prints strategies to 4 decimals, so rare hands differ more.
- Rules: who acts, legal amounts (smallest raise, no raise after a short all-in, the menu), the pot, strategies that sum to 1, no hand that
  holds a card of the board, chips conserved. `foldedExact`: how far the marginal bunching model is from really dealing the folded hands.
- `scale` is the distance between a player's best and worst end. A postflop spot is BAD over 0.03 % of it (EV), 0.06 % (gain), 0.15 % (one hand).
- `pre` samples 6 million deals of 4 boards: BAD over 4 standard errors plus 0.05 % of 10 big blinds or of the first prize.

`short` compares every end exactly: `full: true` lists each player's value for every outcome of an end, and that list has to be the one the
rules give over every order of the hands, ties too, to the rounding of a hundredth of a chip. Which hand gets which outcome is seen by the EVs.

`side_spots.jsonl` holds 24 `side` spots with the exact stacks and values of the end where everybody is in, for four orders of the hands.

## Meanings the documentation leaves open (found with spots worked by hand)

- Bounties: a knockout is paid at once (split if the pot is split), and the bounties still alive are shared out by chips over every player
  left, other tables too. The value is ICM plus `chip share x (sum of the bounties alive)`.
- Two players out in one hand: the larger stack before the hand (`stack` + `invested`) finishes higher; equal stacks share the places.
- Postflop ICM `ev` is the prize equity itself, chip `ev` is net from the board on. `nash` chip `ev` is the final stack.
- The rake cap is used up by the main pot first. A postflop pot nobody calls is raked, an uncalled bet is not.
- An all-in is written as the most anyone can call (`b70` with 100 behind).
- Hands a player never brings to a decision are left out of that decision's `strategy`.
- A nodelocked player's `best_response_gain` is that of a free player.
- Five players postflop are refused ("2 to 4 players").

## Fault 1 (2026-12-29)

`postflop_solve_multiway`: a player all-in before the board with less `invested` than the others wins the whole `pot`; the side pot is lost,
without a warning. A 12, B 6 (all-in), C 12, pot 30, B has the best hand: B gets 30, by the rules 18. Kind `side` shows it:
wrong in 24 of 24 spots, by up to 19 chips of EV; Theta's answer loses a player up to 16.8 chips.

## Results (2026-12-29)

| Kind | Spots | Wrong | Largest dEV | Largest dGain |
|---|---|---|---|---|
| `river` | 300 (189 three-way, 111 four-way) | 0 | 0.0035 chips | 0.0024 chips |
| `turn` | 60 (one rightly refused: its ranges cannot be dealt together) | 0 | 0.0016 chips | 0.0016 chips |
| `pre`, exact engine | 12 | 0 | 0.0019 bb; prizes 0.0076 | true gain at most 0.0025 bb, noise included |
| `pre`, Monte Carlo | 12 | 0 | 0.0061 bb; prizes 0.0285 | true gain at most 0.0070 bb, noise included |
| `short` | 72, with 3,308 ends, 1,474 of them with 4 to 6 players in | 0 | every end the same | |
| `side` | 24 | 24 | 19 chips | 16.8 chips |

Monte Carlo EVs carry Theta's own sampling noise: about 0.02 bb at a million deals, less with more deals.

Time on 4 shared cores, two spots at once: 100 rivers 4 minutes, 100 turns 24 minutes, 100 `short` 10 minutes; `pre` was not timed.

Not checked: flops, betting trees before the flop, FGS and the continuation model, rake before the flop, GPU solves, 5 players after the flop.
