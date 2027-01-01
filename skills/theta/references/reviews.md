# Grading hand histories

`my_hands` reads the text of most sites, finds the hero, and grades push-or-fold decisions and pots of two players after the flop.

```sh
cat > hands.txt <<'TEXT'
PokerStars Hand #700000000002: Tournament #4000000003, $10+$1 USD Hold'em No Limit - Level V (100/200) - 2026/12/14 19:06:12 ET
Table '4000000003 1' 9-max Seat #2 is the button
Seat 1: alpha (1800 in chips)
Seat 2: Hero (1500 in chips)
Seat 3: charlie (1900 in chips)
Seat 4: delta (1700 in chips)
charlie: posts small blind 100
delta: posts big blind 200
*** HOLE CARDS ***
Dealt to Hero [Ah 7d]
alpha: folds
Hero: folds
charlie: folds
*** SUMMARY ***
Total pot 300 | Rake 0
TEXT
theta --json call import_hands '{"path": "hands.txt"}' | jq -c '{read: (.hands | length), rejected, unrecognized}'
# gives: hands[].hero_hand hands[].big_blind hands[].nash.stacks rejected unrecognized
theta --json call my_hands '{"path": "hands.txt", "postflop": false}' > review.json
# gives: hands graded postflop_solved loss_bb ranges_note mistakes notes decisions[].cards decisions[].action decisions[].best decisions[].verdict decisions[].loss decisions[].units decisions[].loss_bb decisions[].range
jq -c '.decisions[] | {hand, street, spot, cards, action, best, loss_bb}' review.json
```

1. Look at `import_hands` first: how many hands were read, the stacks, the ante. A hand read wrongly is graded wrongly.
2. Ask for the payouts if the tournament was near the money, and give them as `payouts`; without them every grade is chip EV. Say which.
3. Leave `postflop` on for hands that saw a flop. Each is a flop solve of minutes: limit them with `max_postflop`, tell the time, and run it as a job ([server.md](server.md)).
4. **Say what was not graded**: `graded` against the decisions the player made. Deeper preflop decisions (an open, a 3-bet at 40bb) and pots of three are left out without a mark. For those build the spot by hand:
   `import_hands` gives the stacks and blinds as `nash` takes them.
5. After the flop the ranges are assumed from the play before it (`ranges_note`), and bets are matched to the nearest size in the tree. A loss of a few tenths of a big blind is within
   that. Pick out the large ones, worst first, and give the reason in poker terms.
6. A play that lost the pot can be right, and one that won it wrong: grade the decision, not the result.
