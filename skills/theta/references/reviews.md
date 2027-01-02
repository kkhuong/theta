# Grading hand histories

`my_hands` is paused and has known faults.

`my_hands` reads the text of most sites, finds the hero, and grades push-or-fold decisions and pots of two players after the flop.

```sh
cat > hands.txt <<'TEXT'
PokerStars Hand #700000000001: Tournament #4000000003, $100+$9 USD Hold'em No Limit - Level X (1000/2000) - 2026/12/14 19:05:12 ET
Table '4000000003 1' 6-max Seat #4 is the button
Seat 1: alpha (80000 in chips)
Seat 2: bravo (64000 in chips)
Seat 3: charlie (90000 in chips)
Seat 4: Hero (70000 in chips)
Seat 5: echo (52000 in chips)
Seat 6: delta (76000 in chips)
delta: posts the ante 2000
echo: posts small blind 1000
delta: posts big blind 2000
*** HOLE CARDS ***
Dealt to Hero [Kh Td]
alpha: folds
bravo: folds
charlie: folds
Hero: raises 2400 to 4400
echo: folds
delta: calls 2400
*** FLOP *** [Kd 8h 3c]
delta: checks
Hero: bets 4000
delta: calls 4000
*** TURN *** [Kd 8h 3c] [5s]
delta: checks
Hero: bets 12000
delta: calls 12000
*** RIVER *** [Kd 8h 3c 5s] [Ac]
delta: bets 30000
Hero: folds
Uncalled bet (30000) returned to delta
delta collected 43800 from pot
*** SUMMARY ***
Total pot 43800 | Rake 0
TEXT
theta --json call import_hands '{"path": "hands.txt"}' | jq -c '{read: (.hands | length), rejected, unrecognized}'
# gives: hands[].hero_hand hands[].big_blind hands[].nash.stacks rejected unrecognized
# a quick, rough run with ranges the player named; leave the last three out for the real one
theta --json call my_hands '{"path": "hands.txt", "accuracy": 20, "max_iterations": 30, "ranges": {"open_late": "AKo, KTo, QQ", "defend_bb": "KJo, 88, 76s"}}' > review.json
# gives: hands graded postflop_solved loss_bb ranges_note mistakes notes decisions[].cards decisions[].action decisions[].best decisions[].verdict decisions[].units decisions[].ev_loss_bb decisions[].loss_bb
jq -c '.decisions[] | {hand, street, spot, cards, action, best, ev_loss_bb, loss_bb}' review.json
```

1. Look at `import_hands` first: how many hands were read, the stacks, the ante. A hand read wrongly is graded wrongly.
2. Ask for the payouts if the tournament was near the money, and give them as `payouts`; without them every grade is chip EV. Say which.
3. Only all-in-or-fold decisions are wanted? `"postflop": false` takes seconds. Otherwise leave it on. Each is a flop solve of minutes: limit them with `max_postflop`, say some minutes a flop (there is no estimate for a review), and run it as a job ([server.md](server.md)).
4. **Say what was not graded**: `graded` against the decisions the player made. Deeper preflop decisions (an open, a 3-bet at 40bb) and pots of three are left out without a mark. For those build the spot by hand:
   `import_hands` gives the stacks and blinds as `nash` takes them; an open is the chart's solve in [preflop.md](preflop.md) with these stacks and the size that was used.
5. After the flop the ranges are assumed from the play before it (`ranges_note`), and bets are matched to the nearest size in its tree, so its later pots differ from the real ones. A loss of a few tenths of a big blind is within
   that. Pick out the large ones, worst first, and give the reason in poker terms.
6. No mistake is not the same as best: a play Theta makes now and then costs 0 (`loss_bb`) even where `ev_loss_bb` says another was better. Name such a hand as close. When one decision matters to the player,
   solve it yourself with the real sizes and ranges ([postflop.md](postflop.md)) before you judge it.
7. A play that lost the pot can be right, and one that won it wrong: grade the decision, not the result.
