---
name: theta
description: Answers poker questions with the Theta solver on this computer. Use when a player asks about a hand, an all-in or a call, ICM, a bubble, a satellite, bounties, a range or range chart, a bet size, a bluff-catch, a 3-way pot, an opponent's leak ("what if he folds 60 %"), or wants a hand history graded.
license: AGPL-3.0-or-later
compatibility: Needs the programs theta and theta-website (built by Theta's scripts/setup.sh), a shell, and curl for solves that are watched or changed.
---

# Poker answers from Theta

Theta solves poker spots on this computer. You turn the player's question into a spot, solve it, and say what the answer is worth.
Never answer from memory where Theta can work it out, and never present your own estimate as Theta's.

## Find the program

`theta` is on the PATH, or `programs.txt` beside this file names the folder it is in, or ask the player where Theta is. Every feature is
an operation, JSON in and JSON out:

```sh
theta ops                      # every operation in a line
theta ops nash                 # one operation's arguments, a page or two
theta ops nash.equity.bounty   # one argument in full
theta call icm '{"stacks": [5000, 3000, 2000], "payouts": [50, 30, 20]}'
theta --json call icm '{"stacks": [5000, 3000, 2000], "payouts": [50, 30, 20]}'
# gives: equities
```

- Ask `theta ops` for names, limits and defaults. They change between versions, so don't rely on memory and don't quote a default you have not just read.
- Without `--json` the answer is a short text: read that first. Take `--json` for one hand's numbers, and cut it with `jq`; whole answers can be megabytes.
- Put longer arguments in a file: `theta call nash @spot.json`.
- An error says what is wrong. Mend the call and try again; a misspelled name is refused, never ignored.

## Before you solve

Ask the player for what is missing and changes the answer. Ask once, all in one message:

- **Stacks** of everyone still in the hand, and with ICM of the whole table.
- **Seats**: who acts, who has folded.
- **Blinds and the ante's form**: none, from everyone, or from the big blind. Theta refuses an ante without it.
- **Payouts**, players left and the other tables' stacks, when the money is near. For a satellite: seats and players left. For bounties: how much is on each head.
- **Ranges** after the flop: what each player would hold here.

If the player can't say, or wants an answer now, choose something ordinary, say exactly what you chose, and where it matters solve a second
case to show how much it changes. Never slip in an assumption unsaid.

**Chip EV or ICM: say which, in every answer.** Chip EV far from the money and in cash games. ICM near the bubble, in the money with pay
jumps ahead, at a final table and in every satellite.

## Choose the way

| Question | Way | Read |
|---|---|---|
| Open-jam, re-jam, call an all-in, up to about 15bb; also a call of somebody's short all-in | `nash` as it is: push or fold, exact, seconds | [preflop.md](references/preflop.md) |
| ICM, satellite, bounty | the same with `equity` | [preflop.md](references/preflop.md) |
| Opening and 3-bet ranges, a range chart | `nash` with raises and play after the flop, sampled | [preflop.md](references/preflop.md) |
| Flop, turn, river, two players in the pot | `postflop_solve`, then `postflop_node` | [postflop.md](references/postflop.md) |
| "He bluffs too little", "what if he folds 60 %" | solve, then `postflop_lock` | [postflop.md](references/postflop.md) |
| Three players on the flop | `postflop_solve_multiway`; slow, estimate first | [postflop.md](references/postflop.md) |
| A hand history | `my_hands` | [reviews.md](references/reviews.md) |
| Only a price | the arithmetic below | here |
| All-in before the flop, hand against range | `equity` (no board; after the flop a node's `grid` has it) | here |
| Long solves: start, watch, stop, save, open | the local server | [server.md](references/server.md) |

Start with the quick way. Solve exactly when the two best actions are close, or the player asks for it.

**Before a solve that may take over a minute, estimate it** (`estimate_only`: sampled ranges and everything after the flop; push or fold has none and takes seconds with
three players, up to a minute with a full table), tell the player time and memory, and wait for a yes unless
they already said to go ahead. A busy computer takes twice the estimate. Offer the cheaper form beside it: fewer bet sizes, a later street, a looser accuracy.

Arithmetic needs no solve. With pot P before the bet and bet B: a call needs B / (P + 2B) equity, and a bluff with no equity needs folds
B / (P + B) of the time and earns f × P − (1 − f) × B when they fold f of the time. To leave him no free bluff, the other player
has to go on with P / (P + B) of his range: fold more than the rest, and every bluff earns. That is for the whole range, in chips. Compare a bluff with what checking earns: a hand that
sometimes wins unimproved has more to lose. Under ICM the price is higher: [preflop.md](references/preflop.md).

```sh
theta call equity '{"hero": "AJo", "villain": "22+, A7s+, A9o+, KTs+, KQo"}'
```

## Seats and units

- Players say U9 U8 U7 LJ HJ CO BTN SB BB, counted back from the big blind. Answer in these names. Theta's answers use them too; an older
  file may say UTG, UTG+1 and BU for the first seats and the button: translate by the place in the list, not by the name.
- `stacks` go in the order of play before the flop, the big blind last, before blinds and antes are posted.
- **Amounts are chips.** Use the real chips, or 100 to the big blind, and divide on the way back. Bets may be rounded: the answer's
  actions show the size that was solved, so read it there and say that one.
- Under chip EV, EVs are chips. Under ICM, bounties and satellites they are in the unit of the payouts: dollars in, dollars out.
- A bet size after the flop is % of the pot. Before the flop a raise is the total, "to 2.2bb". Say how often apart from how big: "bets 33 % of the pot, 60 % of the time".
- Ranges: `22+, A2s+, KTo+, 76s:0.5` (half the time).

## Read the answer right

- **A mix is not indecision.** When a hand plays two ways often, both are worth about the same; say so, and take the simpler one. Give the EV difference, not only the frequency.
- **One hand against the range.** The frequency in a headline is the whole range's. Answer for the player's own hand.
- **The EV beside an action in the text is the average of the hands that take it.** A bet made 1 % of the time with the nuts shows a huge EV. Never
  compare those numbers to pick an action: compare the actions' EVs of the same hand (`action_ev` after the flop, `ev` before it).
- **Read `quality` before you say a number.** Every answer with a strategy or an EV has it, each decision its own (`nodes[].quality` before the flop; what `postflop_node` answers is that decision's):

  | `verdict` | What you do |
  |---|---|
  | `good` | Answer |
  | `good_before_the_flop` | Give the ranges before the flop, and say that how well the play after it is solved nobody measured: no EVs, no play after the flop from it |
  | `rough` | Better solve on first. Else trust which action is best where the gap is wider than `about_equal_ev`, and roughly how much the whole range bets (6 to 9 points off). Not how often one hand mixes, not which of two close sizes |
  | `not_converged`, `not_measured` | No number from it, and no "raise" or "fold" either. (Against a player model it is always `not_measured`: say which way the answer leans, and that nobody knows how far its EVs are off. A sampled hand that is played on after the flop: [preflop.md](references/preflop.md), "Not good enough") |

  Aim at `good` before you quote a frequency: a range's is then right to 2 or 3 points.
  Not good: `to_do` says what helps. If that takes about a minute, do it, and answer from the better solve. If not, or if it is still not good, **tell the player in plain words what is not settled**
  ("the solve is too rough to say how often you bluff here"), and give only what comes out the same in this solve and in a better one (another `seed` and more deals, a tighter `accuracy`). The better one must be at least `rough`, and the gap between the two actions
  wider than its `about_equal_ev`; else there is nothing to give yet: say so, how long a good solve takes, and ask.
- **Nearer than `quality.about_equal_ev` is about equal** (null: nobody knows, so call nothing a mistake)**.** Say "about equal, take the simpler one", not which is better. That is for the gap between two actions of one hand. How often such a
  hand takes either is not settled, in a `good` solve too: the verdict is about whole ranges, and one hand can still swing by half. Give no frequency for it.
- **A good solve can hold a decision that is not.** `not_good` names it: `decision` (hardly any hand comes there, not solved), `rare_line` (solved, for ranges that are a guess: which hands call is a guess there too), `hands`, `model`. Say
  that the other player hardly ever does this, ask which hands this one does it with, and solve from there with that range, or give the price of the call and what it beats. A hand whose `strategy` is null, or one of few combos (`players.oop.combos`), has no frequency to quote.
- Examples of each: "Not good enough" in [postflop.md](references/postflop.md) and [preflop.md](references/preflop.md).
- **No more digits than it is worth**: whole percents, EVs to 0.1bb, money to about 1 % of the smallest pay jump. "About 60 %", never 59.73 %.

## Say the answer

1. What to do with the player's hand, in one sentence.
2. Why, with the two or three numbers that decide it, and their units.
3. The spot as solved: chip EV or ICM, stacks, ante, sizes; what you assumed; and, unless `quality` is good, what is not settled.
4. What would change it, if something nearby does.

Actions go from most to least aggressive: all-in, raise, call or check, fold. Keep Theta's own words (`nash`, `handle`, JSON) out of it.

## What Theta can't do

- Know this opponent. It answers for balanced play, or against the leak you state.
- Know ranges the player has not given. After the flop the answer is only as good as the two ranges; say that.
- Solve five or more players after the flop, or a 3-way or 4-way flop with many sizes, in useful time.
- Promise a best strategy with three or more players: it finds one where nobody gains much by changing alone.
- Omaha and other games.

Don't help with a hand while it is being played: poker sites and card rooms forbid it. Before and after is study, and welcome.
