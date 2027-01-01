# After the flop

Contents: solve and read · not good enough · which street to start on · bet sizes · a player who bluffs or folds wrong · three players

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
- EVs count from the start of the spot: chips won from the pot less all the chips put in since. A fold is therefore 0 only for a player who has put nothing in yet, and minus what he has put in later on.
  Compare actions with each other, and give the player the difference: "calling is 2bb better than folding".
- Say where the two sat (`"seats": {"oop": "BB", "ip": "BTN"}` with `big_blind`), and the cards of the players who folded are counted in.

**A close call needs a tighter solve.** The measure is the whole range's; one hand's EV can be off by more. For a bluff-catch or any decision that looks close, solve the river again with a much smaller `accuracy`:
it costs next to nothing there, and the difference often shrinks to zero. Then it is a tie, and the read decides.

## Not good enough

Look at `quality` first, of the solve and of the decision you answer about:

```sh
jq '. + {max_iterations: 20, save: "rough.theta", small_blind: 50, big_blind: 100, ante: 100, ante_type: "bb_blind_first"}' river.json > rough.json
theta --json call postflop_solve @rough.json | jq -c '.quality | {verdict, gain, to_do}'
# gives: quality.verdict quality.gain.pct quality.text quality.to_do.do quality.to_do.accuracy quality.not_good[].what
jq 'del(.max_iterations) + {accuracy: 0.1, save: "better.theta"}' rough.json > better.json
theta --json call postflop_solve @better.json | jq -c '.quality | {verdict, about_equal_ev}'
# gives: quality.verdict quality.about_equal_ev
theta --json call postflop_node '{"file": "river.theta", "line": "check, bet 75"}' | jq -c '.quality'
# gives: quality.verdict quality.gain.of quality.gain.pct
```

- **The solve stopped early** (`not_converged`, `to_do.do` is `solve_on`): solve it again to a smaller `accuracy`, as above (on a server with the spot open `postflop_resolve` goes on with it), and answer from that. A river takes moments. Is it a flop that would take ten minutes? Say: "Ten seconds were not enough to
  settle this flop. In the rough solve and in a second one you bet your sets and check your middle pairs; how often you bluff is not settled. Shall I let it run?"
- **The hand is good and this decision is not** (`gain.of` is `decision`): hardly anybody comes here in theory. On a turn or river `postflop_solve_on` with the `line` makes it exact for the ranges that come, on a server that
  keeps the spot open. With a file alone you can't, and a better solve of the whole spot does not help either: hardly anybody comes here in that one too. Those ranges stay a guess in any case: better to solve from here with the range
  the player gives. Call or fold against an all-in: a solve of this street with that range, no bets and the pot after the call gives each hand's equity; hold it against B / (P + 2B).
- **Two actions within `about_equal_ev`**: EV of the call 0.31bb, of the fold 0, and `about_equal_ev` 0.45bb: "about equal; your read decides".

## Which street to start on

Start at the street of the question if you can name both ranges **as they are now**: after the flop went check, check the button no longer holds the hands it would have
bet, and a river range is what is left after three streets. That is fast: a river takes moments, a turn seconds.

If you can't name them, solve the earlier street roughly (one size a street, `time_limit` in seconds) and take both ranges where the question starts; then solve from there with the sizes that matter. Here from a turn to
the river, the same from a flop to the turn:

```sh
cat > before.json <<'JSON'
{"board": "Qs7d2c5h", "pot": 600, "stack": 2700, "oop_range": "QJs, 77, 55, A5s, 86s, KTs", "ip_range": "AQ, KQ, TT, 99, AK, 98s",
 "bets": {"turn": {"bet": "66"}, "river": {"bet": "66"}}, "time_limit": 60,
 "small_blind": 50, "big_blind": 100, "ante": 100, "ante_type": "bb_blind_first", "save": "before.theta"}
JSON
theta --json call postflop_solve @before.json | jq -c '.run | {converged}'
# gives: run.converged
theta --json call postflop_node '{"file": "before.theta", "line": "check, check, 3h", "hands": true}' > arrived.json
# gives: pot behind.oop players.oop.combos players.oop.range players.ip.combos players.ip.range
jq -c '{oop: .players.oop.combos, ip: .players.ip.combos}' arrived.json
jq '{board: "Qs7d2c5h3h", pot: .pot, stack: ([.behind.oop, .behind.ip] | min), oop_range: {combos: .players.oop.range}, ip_range: {combos: .players.ip.range},
     bets: {river: {bet: "33, 75, 125"}}}' arrived.json > from-here.json
theta call postflop_solve @from-here.json
```

From a flop the first solve takes minutes and gigabytes, so estimate; on a busy computer it can take twice the estimate, and `time_limit` is looked at only now and then. `converged` false: say that the ranges
are rough. **If theory plays this line seldom** (he bets most of his hands there, or only a few combos arrive), people who play it more
often arrive with other hands. Say so, and solve again with the range the player gives, or a wider one of yours, to show what it changes.

Ranges nobody can name: take them from a preflop solve ([preflop.md](preflop.md)), or write ordinary ones and say them.

## Bet sizes

Put the sizes in question side by side (`"bet": "33, 75, 125"`) and read which the range uses and what the player's hand earns with each. Keep the later streets to one or two.
Each size more multiplies time and memory. If two sizes earn about the same, say so: then the simpler plan is right.
To compare single sizes, solve once with each and compare the player's whole EV (`results`): what the range loses with only that size is often next to nothing. `"bet": ""` is no bet. `theta ops postflop_solve.bets` has the form, per street and player.

## A player who bluffs or folds wrong

Solve, lock what he does, and Theta solves again with the other player's best answer to it. This needs the server ([server.md](server.md)), which keeps the spot open:

```sh
api=http://127.0.0.1:8787/api
curl -s $api/postflop_solve -d "$(jq -c '. + {handle: "read"}' river.json)" | jq -r .text
# he bets this river 30 % of the time
curl -s $api/postflop_lock -d '{"handle": "read", "line": "check", "frequency": {"action": "bet 75", "frequency": 0.3}}' | jq -r .text
curl -s $api/postflop_node -d '{"handle": "read", "line": "check, bet 75"}' | jq -c '.result.grid.KTs'
# gives: result.grid.KTs.strategy result.grid.KTs.action_ev
curl -s $api/postflop_lock -d '{"handle": "read", "undo_all": true}' | jq -r .text
# he bluffs half as often as he should: each bluff keeps half of its bets, the rest goes to the check (0 in place of 0.5: no bluffs)
curl -s $api/postflop_node -d '{"handle": "read", "line": "check"}' > bettor.json
# gives: result.actions[].label result.grid.JTs.strategy
jq -c --argjson keep 0.5 --arg bluffs "QJs JTs 65s T8s" '.result.grid as $grid | {handle: "read", line: "check", strategy: ([$bluffs | split(" ")[]
  | {key: ., value: ($grid[.].strategy | [1 - $keep * (.[1:] | add)] + [.[1:][] * $keep])}] | from_entries)}' bettor.json > half.json
curl -s $api/postflop_lock -d @half.json | jq -r .text
curl -s $api/postflop_lock -d '{"handle": "read", "undo_all": true}' | jq -r .text
# he folds 60 % to the bet, and checks the same hands as before
curl -s $api/postflop_lock -d '{"handle": "read", "line": "check, bet 75", "earlier": "player", "frequency": {"action": "fold", "frequency": 0.6}}' | jq -r .text
curl -s $api/postflop_node -d '{"handle": "read", "line": "check, bet 75"}' | jq -c '[.result.actions[] | {label, frequency}]'
# gives: result.actions[].frequency
curl -s $api/postflop_close -d '{"handle": "read"}' > /dev/null
```

- **A frequency alone keeps his range balanced**: Theta chooses which hands change so that he loses least. "He bluffs too little" is about which hands, so lock the bluffs with `strategy`; that changes the answer far more.
- **`"earlier": "player"` keeps what the same player did before this decision.** Without it the whole hand is solved again: a caller who must fold too much checks other hands,
  and the spot you locked is no longer the one you asked about. Use it whenever the locked decision is not his first, and read the frequency back.
- `strategy` names some hands; the others of that decision keep their solved play (`"partial": true` lets them adapt). It takes one number per action of `postflop_node`, in its order;
  there may be an all-in among them that you did not ask for.
- `action_ev` is `null` for an action nobody takes any more.
- Tell theory first, then the answer to the leak, then how sure the read has to be: with half the leak, is it still right?
- "What if he folds 60 %?" with a bluff: the arithmetic (SKILL.md) answers it, compared with what checking earns. Solve only if the player gives a board, or show it on an example you call one.
- A whole type of player: `postflop_play_as_model`. How far to trust a read: `postflop_trust`.

## Three players

`postflop_solve_multiway`, `players` in the order they act after the flop. Exact cards, so a flop is heavy: many minutes to hours with an ordinary choice of sizes. A river or a turn is quick.

```sh
cat > threeway.json <<'JSON'
{"board": "Jh8h3c5s2d", "pot": 800, "big_blind": 100,
 "players": [{"name": "BB", "stack": 3800, "range": "JTs, 88, T9s, A3s"}, {"name": "CO", "stack": 3800, "range": "AA, AJs, KQs, A5s", "bets": {"bet": [33], "raise": [60], "allin": false}}, {"name": "BTN", "stack": 3800, "range": "QJs, 33, KTs"}],
 "bets": {"bet": [66], "raise": [60], "allin": false},
 "caps": {"max_raises_per_street": 1}, "iterations": 100, "lines": ["x", "x-x"]}
JSON
jq '. + {estimate_only: true}' threeway.json > threeway-estimate.json
theta --json call postflop_solve_multiway @threeway-estimate.json | jq -c '{memory_mb, est_seconds, fits_in_memory}'
# gives: memory_mb est_seconds fits_in_memory
theta --json call postflop_solve_multiway @threeway.json > threeway-answer.json
# gives: units players[].name players[].ev players[].best_response_gain_pct_pot nodes[].path nodes[].player nodes[].actions nodes[].frequencies lines[].classes lines[].actions
jq -c '.nodes[] | {path, player, actions, frequencies}' threeway-answer.json
jq -c '.lines[0] | {actions, AJs: .classes.AJs}' threeway-answer.json
```

- For a flop: one size per street, and bets on the flop and turn only (`"river": {"bet": [], "raise": [], "allin": false}`). **Keep one raise on the flop** (`max_raises_per_street`): without raises the better hands
  can't punish a bet, and the answer bets far too often. `bets` inside a player gives him sizes of his own; taking away a lead nobody would make halves the tree.
- The estimate counts all `iterations`, and a few dozen are often enough: set them, or count the estimate down. While it runs it shows no progress, and stopping it can take minutes.
- Call it rough, and trust only what stays when you solve it once more with other sizes: which hands bet, not how often.
- `lines` also gives each hand's play (`classes`), with one EV for the hand, not one per action.
- `lines` asks for more decisions: `"x"` is the second player after a check, `"x-x"` the third; further actions as the answer
  names them in `actions`.
- `best_response_gain_pct_pot` is how much each player could still win by changing alone. There is no single right answer with three players.
