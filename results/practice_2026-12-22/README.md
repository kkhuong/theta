# Practice: replay your own leaks (2026-12-22)

After GTOpen 1.60.0's Practice tab (github.com/MatthewPDingle/GTOpen, Apache-2.0, commit 52f432edd). The idea is
reimplemented in Theta's design; no code was copied (NOTICE).

What GTOpen does: a fifth tab that deals hands from three sources (your leaks from My Hands, whole hands from the open
postflop solve, single preflop decisions from the Preflop Lab), grades the first answer, and ends a round with the
cost beside the table's cost and Practice these again.

What Theta has now (branch theta-practice; merge waits for the owner's approval of the mockup):

- The source is the first of GTOpen's three: your own leaks, from a My Hands review. Every decision there is already
  graded against Theta's solves, so Practice solves nothing.
- Operations (theta-study `practice.rs`): `practice_round` (the leaks by spot, hand class, position, street or line;
  a round from one leak or all, misses mixed with right ones one for two, shuffled by seed; `only` for Repeat my
  misses), `practice_grade` (My Hands' own grading: Theta's best action or one it takes at least 10% of the time plays
  as Theta), `practice_score`.
- My Hands' decisions gained what Practice needs: the table as faced (`table`: board so far, pot, to call, behind,
  the postflop line in Theta's names), each mix entry's Theta name (`b33 (1.95bb)`, `r50 (6.8bb)`) and kind, and a
  preflop push / call decision's `edge_bb` (chip EV).
- The page (`practice.js`, model `practicemodel.js`): the leak list, the drill (strip, cards, board, Pot / To call /
  Behind / Ante, choices most aggressive first), Theta's answer (verdict, frequency "X% of the time", EV and cost per
  action, EV / EQ / EQR / pot odds, what you played at the table), the round's score and Repeat my misses, Lately.
- Not ported (yet): GTOpen's whole hands dealt from the open solve (the solve plays the other seat), its preflop
  decisions from the Preflop Lab, and Close ones measured by the two best actions of the dealt combo in a live solve
  (here: the two best EVs of the reviewed decision).

Checks (sample hands only; no real hand histories in the repository or in CI):

- `crates/theta-study/src/practice.rs` unit tests: leaks worst first, choice order, the line, a fold against a call is
  a miss and a raise in the mix is not, preflop push / fold by its edge, rounds by seed, mix-in, close ones, Repeat my
  misses, the score counts first answers.
- `crates/theta-api/tests/practice.rs` on a real `my_hands` review of the made-up sample hands
  (`tests/data/my_hands.txt`): every decision is dealt, the leaks add up to the review's loss, grading the action
  played at the table gives My Hands' own loss for every decision, the table's pot odds match ODDS, the mix's EV is
  the frequencies times the EVs, Repeat my misses deals exactly the misses.
- `crates/theta-server/tests/practice_model.rs` (node): the page's model on theta-api's answers.
