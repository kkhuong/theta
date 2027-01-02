# Before the flop

Contents: push or fold · not good enough · ICM price of a call · satellites · bounties · opening ranges and charts · a player who strays

## Push or fold

`nash` without more: everyone may go all-in or fold. Exact. Right up to about 12 to 15bb, and for calling an all-in at any depth. Write the spot
to a file, here six players with ICM, the button at 12bb:

```sh
cat > jam.json <<'JSON'
{"stacks": [300000, 400000, 900000, 240000, 600000, 180000],
 "big_blind": 20000, "small_blind": 10000, "ante": 20000, "ante_type": "bb_blind_first",
 "equity": {"model": "icm", "payouts": [100000, 70000, 50000, 36000, 27000, 20000]},
 "detail": ["evs"], "nodes": {"open": ["F, F, F"], "depth": 0}, "save": "jam.theta"}
JSON
theta --json call nash @jam.json > jam-answer.json
# gives: seats ev exploitability nodes[].path nodes[].seat nodes[].actions[].action nodes[].actions[].frequency nodes[].actions[].range nodes[].actions[].ev
theta call load '{"path": "jam.theta", "nodes": {"open": ["F, F, F"], "depth": 1}}' | cut -c1-200
# the actions are named in the answer; R240000 is all-in here, C60000 a call of 60,000 more
```

- `nodes.open` names a decision by the actions before it: `"F, F, F"` is the fourth player after three folds. The names hold the chips (`R240000`),
  so read them from the answer first: `"open": [""], "depth": 1` shows the first decision and the ones after it. The first decision is always shown too: read the last.
- Solve once with `save`, then read other decisions with `load`; it takes no time.
- **Say why**: the answer to "jam?" lies in who calls. Read the callers too: `"open": ["F, F, F, R240000"]`, with `depth` 1 for the player after.
  A close jam hangs on how wide they really call: lock a tighter and a wider call ("Satellites" below has the form) and say at which one the answer turns.
- **One hand.** `ev` has 169 numbers, each hand's gain over the first action, which is the fold, and no names. This finds a hand's place by its name
  (in the last decision of the answer, so keep `depth` 0):

```sh
cat > hand.jq <<'JQ'
"23456789TJQKA" as $ranks | ($ranks | index($hand[0:1])) as $a | ($ranks | index($hand[1:2])) as $b
| (if $hand[2:3] == "s" then 13 * ([$a, $b] | max) + ([$a, $b] | min) else 13 * ([$a, $b] | min) + ([$a, $b] | max) end) as $place
| .nodes[-1] | {path, seat, hand: $hand, actions: [.actions[] | {action, all_hands: .frequency, ev: .ev[$place]}]}
JQ
jq -c --arg hand A5o -f hand.jq jam-answer.json
```

- "BB ante" alone: `bb_blind_first` or `bb_ante_first` differ only when the big blind can't pay both. Take either, unless that stack is that short; then ask.
- Run it again with `"equity": {"model": "chip_ev"}` to show what ICM changes.
- At 10 to 15bb a small raise may be better than the jam; this way does not compare them. Say so.
- "I'm in the big blind, he jammed": open the line that leads there, `"F, R240000, F, F"`. Answer with the calling range and the hand's EV over folding.
  Theta gives the jammer a balanced range. Solve a tighter one too, and say from which
  jamming range on the call is right; where the answer hangs on it, ask the player how he jams:

```sh
theta call nash '{"stacks": [1500, 1200, 4900], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_blind_first",
  "locks": [{"node": "", "action": "R1500", "range": "77+, ATs+, AJo+"}], "nodes": {"open": ["R1500, F"], "depth": 0}}' | cut -c1-200
```

## ICM: which model, and the price of a call

- All the players left are at this table: `icm` with `payouts`.
- More tables: `mtt_icm` with all `payouts` from first place down (every place by itself) and `other_stacks`, one number per player elsewhere. If the player
  knows only the average, use that many average stacks, then solve again with a few short stacks among them: near the bubble those
  make every call tighter. Say what it changes. Count: stacks here + other stacks = players left.
- Payouts copied from a lobby: `payout_ladder` with `text` reads them. Places already paid out can be left out, as long as the order stays.
- The blinds about to hit a short stack matter: `fgs` in place of `icm` plays the next hands; slower.

`bubble_factors` gives how much dearer a lost chip is than a won one, for each pair. Needed equity = F × risk / (F × risk + win), where risk is what the
call costs, win what is in the middle before it, and F the factor of the caller's row and the jammer's column. Compare with `equity` against the jamming range:

```sh
theta call bubble_factors '{"stacks": [3000, 1000, 2000, 1500, 2500],
  "equity": {"model": "mtt_icm", "payouts": [9000, 6000, 4000, 2000, 2000, 2000, 2000, 2000, 2000], "other_stacks": [800, 4000, 2200, 1200, 3000, 1800, 2500]}}'
```

## Satellites

`satellite`: the seats left to win, each worth the same, and the other tables' stacks. An EV of 0.92 is 92 % of a seat (with `seat_value` 1).

```sh
theta call nash '{"stacks": [2500, 1800, 2000, 400, 3000], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_blind_first",
  "equity": {"model": "satellite", "seats": 8, "seat_value": 1, "other_stacks": [1500, 900, 2200, 1200, 600]},
  "nodes": {"open": ["F, F"], "depth": 0}}' | cut -c1-200
```

Near the end the jamming range is wide and the calling range tiny: AK and big pairs fold, and a stack that is safe of its seat folds even AA. Believe it there. Real players call wider, and that can turn the best hand's jam into a fold. So where the player is safe already,
solve it again with the big blind calling too wide, and say at which calling range the jam stops being right. The lock names the later decision by the play before it:

```sh
theta --json call nash '{"stacks": [2500, 1800, 2000, 400, 3000], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_blind_first",
  "equity": {"model": "satellite", "seats": 8, "seat_value": 1, "other_stacks": [1500, 900, 2200, 1200, 600]},
  "locks": [{"node": "F, F, R2000, F", "action": "C1900", "range": "77+, ATs+, AJo+, KQs"}],
  "detail": ["evs"], "nodes": {"open": ["F, F"], "depth": 0}}' | jq -c --arg hand AKs -f hand.jq
```

## Bounties

`bounty` goes inside `equity`, in the unit of the payouts.

- `progressive`: `bounties` is what stands on each head, in the order of the stacks; `factor` is the share paid at once, the rest goes on the winner's head.
- `knockout`: the same `amount` on every head. Mystery bounties: the average of what is left in the pool.
- Near the money: `icm` or `mtt_icm` with the real payouts (and `other_bounty` for the other tables).
- Ask what the number is: the amount **on his head** (`bounties`), or what you are **paid at once** (in most progressive events half of that). It doubles the value.
- **Far from the money**, payouts unknown: work in chips. One prize of all the chips in play makes ICM equal to chips. Turn a bounty into chips by what a
  starting stack cost: bounty ÷ (the buy-in's part for the prize pool) × starting stack. In a $100 PKO with $50 for prizes and 5,000 chips to start, $50 on a head is 5,000 chips.
- **The field has to be there**: give many `other_stacks`, with `other_bounty`. With the table alone Theta plays a tournament of three, where whoever wins takes every
  bounty in the end, and busting a player is worth far too little. Say that this is chip EV with bounties:

```sh
jq -n '{stacks: [3000, 1500, 4500], big_blind: 100, small_blind: 50, ante: 100, ante_type: "bb_blind_first",
  equity: {model: "mtt_icm", payouts: [9000 + 100 * 5000], other_stacks: [range(100) | 5000], other_bounty: 5000,
           bounty: {type: "progressive", bounties: [5000, 5000, 5000]}},
  detail: ["evs"], nodes: {open: ["F, R1500"], depth: 0}}' > bounty.json
theta --json call nash @bounty.json | jq -c --arg hand K9s -f hand.jq
```

Check it by the price. A chip is worth more than a chip here, as it also wins later bounties: V = (prizes + all bounties) ÷ prizes, bounties still on the heads and prizes still to be won. It is
2 at the start when the buy-in is split in halves, and falls as bounties are paid out. Later on give the players left and their stacks as they are. A call needs
V × call / (V × pot after the call + bounty paid at once). Here the call is 1,400, the pot after it 3,100 and 2,500 are paid at once: 2,800 / 8,700 = 32 % (45 % without the bounty).
The EVs count prizes and bounties together, so divide them by V before you call them big blinds. Solve it once without the bounty too, to show how much wider it makes the call; if that changes nothing,
something is wrong. You win only the bounty of a player you cover. Folded players can be left out here as well.

## Opening ranges and range charts

Raises, calls and play after the flop: the sampled engine (`monte_carlo`) with a tree and `postflop` `basic`. Without `postflop` every called pot is checked down, and
opening ranges come out wrong, with far too many all-ins.

**Leave out the players who have folded**: under chip EV the button's opening range with two players behind is a hand of three. Much faster, nearly the same
(only the folded cards are ignored; say so). Under ICM keep the whole table.

```sh
cat > open.json <<'JSON'
{"stacks": [2500, 2500, 2500], "big_blind": 100, "small_blind": 50, "ante": 100, "ante_type": "bb_blind_first",
 "engine": "monte_carlo", "iterations": 300000, "tree": {"type": "general", "sizes_open_bu": "2bb"}, "postflop": {"type": "basic"},
 "nodes": {"depth": 0}, "save": "open.theta"}
JSON
jq '. + {estimate_only: true}' open.json > open-estimate.json
theta call nash @open-estimate.json
theta --json call nash @open.json > open-answer.json
# gives: seats ev nodes[].actions[].range
```

- The hands dealt here are for a first look, and `quality` says so. For an answer leave `iterations` out: it then deals until the hand has settled (seconds for two players, many minutes for a big table; `--progress` shows how far it is), or take ten million or more. See "Not good enough" below. Border hands go on moving from run to run
  (one all raise, the next all fold) because both are worth the same: show them by the longest run, and call them optional.
- Sizes: `theta ops nash.tree` (opens, 3-bets, 4-bets by seat, flat calls). Ask what sizes the player uses.
- **A chart**: `range` turns each action's range into every hand's share of it.

```sh
theta --json call range '{"range": "22+, A2s+, KTo+, 98s:0.5"}' | jq -c '{fraction, K9o: .hands.K9o, "98s": .hands["98s"]}'
# gives: fraction combos hands
```

  Draw 13 × 13, aces first: pairs on the diagonal, suited above it, offsuit below. Split a mixed cell by the shares, most aggressive
  first; never round a mix to one action. Above it: seats, stacks, ante, chip EV or ICM, and each action's share of all hands. Check before you show it: AA never folds (in a satellite it can, to an all-in),
  72o is not among the raises of an early seat, and the shares add up to Theta's.
- As a range for a flop solve: a player's range after one action is that action's `range`. After a second decision (he opened, then called a
  3-bet) take `range_reached`, which counts how he got there:

```sh
theta --json call load '{"path": "open.theta", "nodes": {"open": ["R200"], "depth": 0}, "detail": ["reach"]}' | jq -c '.nodes[-1] | {path, seat}'
# gives: nodes[].actions[].range_reached nodes[].actions[].combos
```


## Not good enough

Push or fold is `good` as it comes. A sampled hand is often not: it needs a small `gain` (of all players together), and frequencies that hardly moved any more (`moved`, in points).
A hand with six players and raises takes tens of millions of deals.

**With play after the flop (`postflop`) the best is `good_before_the_flop`**: the ranges before the flop stand, and nobody knows how well the play after it is solved: say both. Else go by `moved`:
once its `pp` is at most `target_pp` and `not_good` names nothing else, say which hands raise, call and fold and the rough frequencies, and that how good they are is not checked. No EVs, and no
"this hand is better raised" where a hand mixes.

```sh
jq -c '.quality | {verdict, gain, moved, to_do}' open-answer.json
theta --json call load '{"path": "open.theta", "iterations": 500000, "save": "open.theta", "nodes": {"depth": 0}}' > open-more.json
# gives: quality.verdict quality.text quality.moved.pp quality.moved.target_pp quality.moved.line quality.to_do.iterations nodes[].quality.verdict nodes[].quality.about_equal_ev
jq -c '.nodes[0].quality | {verdict, moved, about_equal_ev}' open-more.json
```

- `load` with `iterations` deals on where the file stands: give it `to_do.iterations` if that is about a minute (look at how long the first run took), else ask the player. `"until_settled": true` instead of `iterations` goes on until the hand has settled; `quality.settled.missing` says what it still lacks.
- A second run to hold it against, from the start with other deals: the same call with `"reset": "all"`, another `seed` and another `save`.
- **Still not good**: say what is not settled, by decision. "How often the button calls with these hands is not settled: it still moved by 14 points. That aces and kings raise and 72o folds is the same in both runs."
- **One decision is not solved** (`nodes[].quality` with `not_good` `decision`): hardly any deal came there. No numbers from it. Give that seat the range people really have (a lock), or solve it aimed there with `solve_branch`.
- **A hand on the border**: open 0.02bb better than the fold, `about_equal_ev` 0.1bb: "about equal; folding it costs you nothing".

## A player who strays

- A range you know: `locks`, as above; the others answer it.
- A type: `models` puts a player type on a seat (`theta call model_list`: station, nit, maniac ..). Push or fold only, see `theta ops nash.models`. Player models are paused and have known faults.
