# After the flop

Contents: solve and read · which street to start on · bet sizes · a player who bluffs or folds wrong · three players

## Solve and read

Two players left, `oop` first to act. `pot` is what is in the middle when the board comes, `stack` what the shorter one has behind. Chips: 100 to the big blind.

```sh
cat > river.json <<'JSON'
{"board": "Ks9h4d2c7s", "pot": 2000, "stack": 4000,
 "oop_range": "KTs, KJs, QQ, 99, A9s, JTs", "ip_range": "AK, KQ, 44, QJs, JTs, 65s, T8s",
 "bets": {"river": {"bet": "75", "raise": "60"}}}
JSON
jq '. + {estimate_only: true}' river.json > river-estimate.json
theta call postflop_solve @river-estimate.json
jq '. + {save: "river.theta", small_blind: 50, big_blind: 100, ante: 100, ante_type: "bb_blind_first"}' river.json > river-save.json
theta --json call postflop_solve @river-save.json > river-answer.json
# gives: exploitability_pct run.converged run.iterations
theta call postflop_node '{"file": "river.theta", "line": "check, bet 75"}'
theta --json call postflop_node '{"file": "river.theta", "line": "check, bet 75"}' > node.json
# gives: to_call pot ev_units actions[].label actions[].frequency actions[].pct_pot grid players.oop.combos players.ip.combos
jq -c '[.actions[].label] as $a | .grid.KTs | {actions: $a, strategy, action_ev, equity}' node.json
# gives: strategy action_ev equity
```

- The command line keeps nothing between two calls: `save` the solve, then read `file`. A saved spot names its blinds and ante.
- `line` is the play from the start: `"check, bet 33, call, Ah, check"`. A card stands where it falls. `""` is the first decision.
- `grid` has the hand classes, `strategy` and `action_ev` in the order of `actions`. Suits matter (a flush draw, a blocker)? `"hands": true` gives every combo; large, so cut it.
- EVs are chips won from the pot from here on, less what is put in; a fold is 0.
- Say where the two sat (`"seats": {"oop": "BB", "ip": "BTN"}` with `big_blind`), and the cards of the players who folded are counted in.

## Which street to start on

Start at the street of the question if you can name both ranges **as they are now**: after the flop went check, check the button no longer holds the hands it would have
bet, and a river range is what is left after three streets. That is fast: a river takes moments, a turn seconds.

If you can't name them, solve from the flop with the ranges from before it and read the line (`"check, check, 5h"`). That takes minutes and gigabytes, so estimate. Then
look at `players`: if only a few combos get there, theory hardly plays this line, its numbers are rough, and the opponent's real range is another one. Say that and solve the turn with
the range the player gives.

Ranges nobody can name: take them from a preflop solve ([preflop.md](preflop.md)), or write ordinary ones and say them.

## Bet sizes

Put the sizes in question side by side (`"bet": "33, 75, 125"`) and read which the range uses and what the player's hand earns with each. Keep the later streets to one or two.
Each size more multiplies time and memory. If two sizes earn about the same, say so: then the simpler plan is right. `theta ops postflop_solve.bets` has the form, per street and player.

## A player who bluffs or folds wrong

Solve, lock what he does, and Theta solves again with the other player's best answer to it. This needs the server ([server.md](server.md)), which keeps the spot open:

```sh
api=http://127.0.0.1:8787/api
curl -s $api/postflop_solve -d "$(jq -c '. + {handle: "read"}' river.json)" | jq -r .text
# he bets the river only half as often as he should
curl -s $api/postflop_lock -d '{"handle": "read", "line": "check", "frequency": {"action": "bet 75", "frequency": 0.3}}' | jq -r .text
curl -s $api/postflop_node -d '{"handle": "read", "line": "check, bet 75"}' | jq -c '.result.grid.KTs'
# gives: result.grid.KTs.strategy result.grid.KTs.action_ev
curl -s $api/postflop_lock -d '{"handle": "read", "undo_all": true}' | jq -r .text
# he never bluffs these hands: one number per action of postflop_node, in its order
curl -s $api/postflop_lock -d '{"handle": "read", "line": "check", "strategy": {"QJs": [1, 0], "JTs": [1, 0], "65s": [1, 0], "T8s": [1, 0]}}' | jq -r .text
curl -s $api/postflop_lock -d '{"handle": "read", "undo_all": true}' | jq -r .text
# he folds 60 % to the bet
curl -s $api/postflop_lock -d '{"handle": "read", "line": "check, bet 75", "frequency": {"action": "fold", "frequency": 0.6}}' | jq -r .text
curl -s $api/postflop_close -d '{"handle": "read"}' > /dev/null
```

- **A frequency alone keeps his range balanced**: Theta chooses which hands change so that he loses least. "He bluffs too little" is about which hands, so lock the bluffs with `strategy`; that changes the answer far more.
- Tell theory first, then the answer to the leak, then how sure the read has to be: with half the leak, is it still right?
- "What if he folds 60 %?" with a bluff: first the arithmetic (SKILL.md), then this for the whole range.
- A whole type of player: `postflop_play_as_model`. How far to trust a read: `postflop_trust`.

## Three players

`postflop_solve_multiway`, `players` in the order they act after the flop. Exact cards, so a flop is heavy: many minutes to hours with an ordinary choice of sizes. A river or a turn is quick.

```sh
cat > threeway.json <<'JSON'
{"board": "Jh8h3c5s2d", "pot": 800, "big_blind": 100,
 "players": [{"name": "BB", "stack": 3800, "range": "JTs, 88, T9s, A3s"}, {"name": "CO", "stack": 3800, "range": "AA, AJs, KQs, A5s"}, {"name": "BTN", "stack": 3800, "range": "QJs, 33, KTs"}],
 "bets": {"flop": {"bet": [33], "raise": [], "allin": false}, "turn": {"bet": [66], "raise": [], "allin": false}, "river": {"bet": [66], "raise": [], "allin": false}},
 "cap": 1, "lines": ["x"]}
JSON
jq '. + {estimate_only: true}' threeway.json > threeway-estimate.json
theta --json call postflop_solve_multiway @threeway-estimate.json | jq -c '{memory_mb, est_seconds, fits_in_memory}'
# gives: memory_mb est_seconds fits_in_memory
theta --json call postflop_solve_multiway @threeway.json > threeway-answer.json
# gives: units players[].name players[].ev players[].best_response_gain_pct_pot nodes[].path nodes[].player nodes[].actions nodes[].frequencies
jq -c '.nodes[] | {path, player, actions, frequencies}' threeway-answer.json
```

- For a flop: one size per street, no raises (`"cap": 1`), and no bets on the river (`"bet": []`) first. The estimate counts every iteration allowed; a solve that reaches its target stops earlier, often
  much earlier. Run it as a job, and call the result rough: who bets, and about how often, not the exact size.
- `lines` asks for more decisions: `"x"` is the second player after a check, `"x,x"` the third.
- `best_response_gain_pct_pot` is how much each player could still win by changing alone. There is no single right answer with three players.
