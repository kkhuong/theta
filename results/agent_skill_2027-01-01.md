# An agent answers poker questions with Theta (2027-01-01)

Ten questions as a tournament player asks them, written down before the skill (`skills/theta/`) was. What a good answer has to contain
stands beside each, so that an answer can be judged.

| # | The player asks | A good answer |
|---|---|---|
| 1 | "Final table, 6 left. Blinds 10k/20k, BB ante 20k. I'm on the button with 240k (12bb), SB has 600k, BB has 180k, CO 900k, HJ 400k, LJ 300k. Payouts 100, 70, 50, 36, 27, 20 thousand. Folds to me, A5o. Open-jam?" | ICM said; jam or not, what it is worth in $; how the range changes from chip EV |
| 2 | "12 left, 9 get paid, all 2,000 except 1st 9,000, 2nd 6,000, 3rd 4,000. CO jams 10bb, I have 25bb in the BB with AJo. Call?" | asks for, or names as assumed, the other stacks; ICM, and the equity needed against the equity there is |
| 3 | "BTN against BB, single raised pot, 30bb behind, flop Q72 rainbow went check, check. Turn is a 5. I'm BB: what size do I bet?" | asks for ranges or says which it took; the sizes with how often, in % of the pot; chip EV said |
| 4 | "River K♠9♥4♦2♣7♠, pot 20bb, he bets 15bb, I have K♦T♦. He bluffs far too little. Call?" | the price, theory's answer, and the answer against a range with fewer bluffs |
| 5 | "PKO, I cover him. He jams 15bb from the SB, his bounty is $50, starting stack 50bb, buy-in $100. I have K9s in the BB. Call?" | how the bounty was turned into the unit of the EVs; call range with and without it |
| 6 | "Satellite, 10 left, 8 seats. I have 20bb on the button, blinds have 4bb and 30bb. AKs, folds to me?" | satellite payouts (equal prizes), not chip EV; the others' stacks asked for or named |
| 7 | "3-way flop: I raised the CO, BTN and BB called, 40bb deep, J♥8♥3♣. Should I c-bet?" | time and memory before the solve; rough answer called rough |
| 8 | "Grade this hand history." (a file) | what was graded and what was not, mistakes in bb, with what settings |
| 9 | "Make me a range chart: BTN open 25bb, 8-handed." | a full 13x13 chart, mixes as mixes, ante and chip EV said |
| 10 | "I c-bet 50 % pot on the river as a bluff. What if he folds 60 %?" | break-even folds (33 %), what it earns, and, with a spot, the best answer to a player who folds 60 % |

## The shortest right way, worked through

Linux, 4 cores, 15 GB, no graphics card, `fast-test` build, `THETA_TUNE=off`.

| # | Way | Answer | Time |
|---|---|---|---|
| 1 | `nash`, push or fold, `icm` | Jam, by about $300; the button jams 32 % of hands, 40 % under chip EV | 8 s |
| 2 | `nash`, `mtt_icm` with the other table | Call against a balanced jam; about even against the best 13 to 15 % of hands, a fold against 8 % | 7 s |
| 3 | flop roughly, both ranges at the turn, the turn exactly | About a third bets, mostly 125 %; any single size earns within 0.1bb | 4 min and 15 s |
| 4 | river solve, `postflop_lock` on the bluffs | Even against balanced play, so a fold against fewer bluffs | under 1 s |
| 5 | `nash`, `mtt_icm` with one prize, a field of 100 and bounties | Call, clearly: 32 % needed; about 85 % of hands call, 39 % without the bounty | under 1 s |
| 6 | `nash`, `satellite` | Jam, by about 2 % of a seat; a fold once the big blind calls with about 8 % or more | 7 s |
| 7 | `postflop_solve_multiway`, one size, one flop raise | Rough: top pair and QQ bet small, most of the rest checks | 2 min |
| 8 | `import_hands`, `my_hands` as a job, the close decision by hand | No clear mistake; the river fold is close, on a range theory hardly has | 3 to 5 min |
| 9 | `nash`, `monte_carlo`, the three players left, `postflop` `basic` | Raises 41 %, jams 3 %; border hands move from run to run | 35 s (10 million hands) |
| 10 | arithmetic, then `postflop_lock` | 33 % needed; at 60 % folds the bluff earns 0.4 pots | none |

Two ways that look right and are not: a turn solved with the ranges from before the flop (question 3; the button has bet most of his good hands), and opening ranges
without play after the flop (question 9; the button jams 14 % of hands at 25bb).

## Six fresh agents

Each got the skill, the programs and three questions, and nothing else about Theta. The second round had new agents and the mended skill.

| Round 1: went wrong | Mended | Round 2 |
|---|---|---|
| 5: the skill's own recipe (the table alone, one prize) gives 44 % calls in place of 85 %, and no change at all with two players | A field of other stacks, with `other_bounty` | Right; but the price formula beside it said 25 %, Theta 32 %: a chip also wins later bounties. Formula mended, checked against three locked ranges (to 0.7bb) |
| 10: after the lock the caller folded 41 %, not 60 %: he had checked other hands | `"earlier": "player"`, read the frequency back | Right |
| 3: pieced the way together from `theta ops` | The way from street to street is in the skill, and runs in the test | Right; asked for a rule where theory plays a line seldom: added |
| 8: "a fold is 0" is wrong once chips are in | Said rightly | Right |
| 8: "0 mistakes" hides a close fold that `ev_loss_bb` shows | Said in the skill | Right, and named as close |
| 1, 2: callers' ranges and short stacks elsewhere not looked at unless the agent thought of it | Both asked for | Right |
| The port, `equity` without a board, a hand's place among 169 numbers | Said; `hand.jq` finds a hand by name | No trouble |
| 4: right | | A river solve to the usual accuracy left the hand 80 chips off; a tighter one is nearly free: added |
| 7: not asked | | Weakest: without raises the c-bet came out at 51 to 76 %, with one raise at 21 %. The skill now keeps a raise. Not tried again by a fresh agent |
| 9: right, border hands unsettled | Said how to show them | Not asked again |

## Mended in the program

- `theta ops NAME[.ARGUMENT]`, `GET /api/operations/NAME[.ARGUMENT]`: one operation or argument as text. Before, all 440 KB or nothing.
- A handle given to the command line is refused with the way out. `docs/agents.md` showed three calls in a row that could not work.

## Left, larger

1. `my_hands` grades bets of 34, 61 and 68 % of the pot as 50, 70 and 70 %, so the river call it prices is 19.8bb in place of 15bb; its text says "0 mistakes" where a play is 0.5bb behind. No estimate of its time.
2. A 3-way or 4-way solve shows no progress as a job, and a stop went unheard for over 3.5 minutes on a busy machine.
3. A sampled preflop answer says nothing about how good it is, in text or JSON.
4. Nothing warns where a range arrives with a handful of combos.
5. `nash` answers have no unit for their EVs; `postflop_solve`'s have one.
6. One hand's answer: EVs come as 169 numbers without names. An argument `hand` for `nash`, `load` and `postflop_node` would make most of the skill's `jq` unnecessary.
7. MCP's list of tools carries every schema, 440 KB, into the agent's context.
8. Ranges in text carry weights of 0.001. Three-way answers give one EV per hand, not one per action.
9. `"raise": "a"` also adds an all-in as a first bet, which no text says.
10. Preflop answers name seats UTG, UTG+1 and BU, where the rest of Theta says U8, U7 and BTN.
