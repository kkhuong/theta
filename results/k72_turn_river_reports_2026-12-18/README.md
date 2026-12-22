# K72r turn and river reports (2026-12-18)

Data for the Theta Poker redesign's turn and river report boards (design canvas "Theta Poker redesign", boards
"Sims: turn report" and "Sims: river report"), read from theta's saved solve of K♠7♦2♣.

## Spot and solve

- GTO Wizard library spot MTTGeneral, 8-max, 40.125bb, **ante 0.125bb from each player, from the stack** (1bb dead),
  BTN opens 2bb, BB calls. Flop pot 6.1bb (610 chips, 1bb = 100), 37.7bb behind. Ranges: the flop-root ranges of the
  fixture `fixtures/gtow/postflop_lib_8max_40bb_btn_bb_Ks7d2c.json` (BB = OOP, BTN = IP).
- Tree (`request.json`): flop BB check only (no lead), BTN b20 / b33 (120 / 200 chips), BB raises 33 / 55 / all-in;
  turn BTN b55, river BTN b75, all-ins; BB has no lead size after calling, so BB first is check or all-in; cap 4,
  all-in commit 0.65 on flop and turn.
- Solve (`solve.json`): 150 iterations, 0.37 % of the pot, f32, 799,676 nodes (the `why_k72` C2 run, saved as
  `k72_C2.theta`, 2.9 GB, not kept in the repo).

## Reads

`report.js` / `turn_nodes.js` / `river.js` load the save into `theta-website mcp` and read:

- `turn_bb.json`, `turn_btn.json`: `postflop_turn_cards` on `check, b120, call` (BB first; BTN after BB checks):
  groups (overcard, pairs the top card, pairs a lower card, blank; K72r has no flush or straight turn) and every card.
- `turn_nodes.json`: `postflop_node` at `check, b120, call, <turn>` and `..., <turn>, check` for all 49 turn cards
  (both players' EV, equity, combos).
- `river_nodes.json`, `river_chance.json`: the same at `check, b120, call, 4h, check, bet 55, call, <river>` (and
  `..., check`) for all 48 river cards.
- `runout_data.js`: the canvas data built from them (per card: weight, BB first mix, BTN mix after the check, both
  players' EV in bb, EQ %, EQR = EV / (EQ x pot); groups). River groups use the turn report's rules: A is an overcard and
  a straight card; 3, 5, 6, 8 are straight cards; 7, 4, 2 pair a lower card; Q, J, T, 9 are blanks.

## Headline numbers (weighted by both players' combos)

| Report | Decision | Mix |
|---|---|---|
| Turn, 49 cards | BB first | check 99.9 %, all-in 0.1 % |
| Turn, 49 cards | BTN after BB checks | check 46.3 %, b55 53.1 %, all-in 0.5 % |
| River after 4h, 48 cards | BB first | check 98.6 %, all-in 1.4 % |
| River after 4h, 48 cards | BTN after BB checks | check 56.4 %, b75 22.0 %, all-in 21.6 % |
