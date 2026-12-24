# Do the WHY explanations name the right hands? 2026-12-23/24

`postflop_why` ("Insights" in the app, and the WHY block of My Hands) says why a hand bets, raises or calls, and names the
opponent's hands behind each reason. GTOpen (idea only, no code taken) reported in its 1.68.0 that 43 of 100 of its
explanations named hands that did not belong. This is the same question asked of theta, with a checker that shares no
code with the explanations: `scripts/why-hands-check/` (what it checks and how: its README).

## Answer

Explanations with at least one wrong statement, on 29 heads-up spots (12 flops, 7 turns, 10 rivers):

| what is printed | before | after |
|---|---|---|
| one hand (My Hands) | 29,356 of 87,060 (33.7 %) | 131 (0.15 %) |
| one kind of hand (Insights line and tooltip) | 530 of 2,888 (18.4 %) | 5 (0.17 %) |
| one grid cell (Sims page Insights) | 3,553 of 11,775 (30.2 %) | 0 |
| the operation's text | 183 of 482 (38.0 %) | 0 |

Most of the first row was wording that cannot be true (equity denied on a river). **Hands named or described wrongly**, the
figure to set beside GTOpen's: 4,596 of 87,060 (5.3 %) before, 131 (0.15 %) after. By street:

| | flop spots (with a turn below) | turns | rivers |
|---|---|---|---|
| one hand, any error, before | 4,344 of 29,586 | 1,562 of 10,930 | 23,450 of 46,544 |
| of these, a hand named or described wrongly | 2,593 | 804 | 1,199 |
| one hand, after | 93 | 4 | 34 |
| kind of hand, before | 42 of 1,215 | 7 of 385 | 481 of 1,288 |
| kind of hand, after | 4 | 0 | 1 |
| grid cell, before (after: 0) | 1,384 of 3,720 | 417 of 1,314 | 1,752 of 6,741 |
| text, before (after: 0) | 81 of 208 | 24 of 58 | 78 of 216 |

Part of the fall comes from naming nobody behind a part under 1 % of what the split moves (bug 5), and part from words that
claim less (bugs 2 to 4). The numbers were right on every river and on the turn spots where the split was worked out again,
and wrong below some flops (bug 1).

The flop report words ("In short" and the shares of its Insights lines), `check_report.mjs`: 0 wrong of 90 statements on 12 flops,
each solved again beside the report (pot 5.9, 16.8 behind, `srp20` above; b33 and b100, turn b75, cap 1, accuracy 1 %, at most
100 iterations; ranges in the script). The parts in those Insights lines are not checked there. The report ran without its
defaults `settle` and `lead_raise`, so that both solve the same game.

## The bugs

1. **Wrong hands and wrong amounts on a turn or river below a flop with interchangeable suits** (`theta-postflop/src/why.rs`,
   `why_with`). The opponent's hands were grouped by the flop's suit swaps even after a turn card had broken them. On
   JsJd4c 3s, AsTs (a flush draw, never folds) and AdTd (nothing, always folds) were one piece with the first one's name and
   reply: 7c6c's bet was "a bluff that folds out flush draws", 1.32 chips in a pot of 11.9 where the true figure is 0.72.
   The parts still added up to the gain, so no earlier test saw it. On the three such flops where the split was worked out
   again on the turn (JhTh9h, JsJd4c, 8h8d3h), 229 of 5,551 hands had a wrong number before and none after. Now
   `tree::live_pairs`, the tree's own rule. The strategies and EVs themselves were never affected.
2. **River bets called "equity denial" or "draw"** (`theta-postflop/src/exploit.rs` `bet_kind`, `theta-study/src/why.rs`
   `bet_label`): 10,365 and 104 of the river hands. Now "folds out worse" and "block bet". Before the river, "draw" went to
   hands without one and "block bet" to bets that put more chips in than the check; both are now "gains against better hands".
3. **"Call to improve" for a hand that is ahead now** (`call_label`): "underdog call".
4. **Words of another comparison or street** (`web/app/js/exploit.js`, `myhands.js`): "beats the check" for a raise over a
   call or fold, "instead of seeing a card" on rivers, "hands you beat now" where the split goes by all-in equity. The text
   counted a call or raise as "% bet" (`theta-study/src/spots/exploit.rs`).
5. **Hands named that bring nothing** (same files): the first two of the list, however small. Now at least 5 % of the part,
   and nobody for a part under 1 % of everything the split moves.
6. **Grid cells headed by their first combo** (`web/app/js/simspost.js`): on JhTh9h, 76s was "gutshot", though 7h6h is a flush.
   All kinds are listed now. Its table also left out the split part, so the rows did not add up to the gain.

The words now live in one module, `web/app/js/whymodel.js`. No default and no scope changed.

## What is still wrong

All 136 are one kind of error: a hand that takes the named reply under 0.5 % of the time (or, on 7s7h7d, better ace highs
that fold that rarely beside worse ones that fold often). The parts looked at (8h8d3h, 7s7h7d and two rivers) are 0.01 to 0.19
chips in pots of 5.9 to 39, the hand named bringing 5 to 43 % of that: how far the solve is from converged, not a wrong attribution. No threshold was tuned to
remove them.

## Settings

Chip EV, chips are big blinds, no rake. Ante: one big-blind ante of 1bb, paid by the BB on top of the blinds (dead money in the
pot); the SB has folded 0.5bb.

| pot | how | pot | behind |
|---|---|---|---|
| `srp100` | BTN opens to 2.2, BB calls, 100bb | 5.9 | 96.8 |
| `srp20` | the same, 20bb | 5.9 | 16.8 |
| `3bp100` | BTN opens to 2.2, BB 3-bets to 9, BTN calls, 100bb | 19.5 | 90 |

- Ranges: made up, `wide` and `narrow` in `spots.mjs`, no outside data.
- Flops: b50 (b33 in the 3-bet pot), raise 100, turn and river b75, cap 2, accuracy 1 %, at most 150 iterations (reached
  0.63 to 0.97 %). Turns: b66, raise 100, river b75, cap 2, 0.5 %, at most 400 (0.32 to 0.46 %). Rivers: b33 and b100, raise
  100, cap 3, 0.2 %, at most 800 (0.14 to 0.19 %).
- CPU, 2 threads, `fast-test` build. Before: commit 2359bb3fa.
- Boards: dry rainbow, ace-high, nine-high, low connected, two-tone, monotone, paired, trips; rivers with four to a flush
  or straight, and with two pair, trips, a straight or a flush on the board. The list is `spots.mjs`.
- Decisions: every one on the spot's own street reached by actions taken at least 5 % of the time; on flops also one turn card
  after check-check and after bet-call.
- `Ks7h2d`, `As8d3c`, `9h5c2d` and `8s7d6c` were not run again after bugs 1 and 3 were fixed: they have no interchangeable suits and
  no "call to improve". Their "after" is the build with the other fixes.

`after_flop_first_build.json` is that build on all twelve flops. `before_*.json` and `after_*.json` hold the counts, reasons, one example a spot and the settings reached; `before_flop_sym` is the
three flops with the split worked out again on the turn (`after_flop_a` includes them).

## Checks of the checker and tests

- 235 false statements planted in one river's answers (six kinds): 235 caught.
- `a_turn_that_breaks_a_swap_parts_the_twins` (theta-postflop) compares the isomorphic tree with the full one: fails before
  (value 0.80 against 1.34 chips), passes after.
- `bet_kinds`, `no_equity_to_deny_on_the_river`, `a_made_hand_that_calls_as_the_underdog_need_not_improve`,
  `why_on_the_river_claims_no_card_to_come`; `why_model` (25 checks of the pages' words; 16 fail with the old words).
- Goldens re-recorded: `postflop_exploit_trust_why` (40 hands' "equity denial" to "folds out worse", "% bet" to "% raise";
  compared field by field, no number moved), `ops_list`, `ops_json` (descriptions).

The suites ran on the final code of the engine and the pages: theta-study lib (91), theta-server `why_model` and `http` (25),
theta-api `exploit`, `golden_api`, `my_hands` (16), theta-cli `golden_cli`, theta-postflop `why` and `exploit` (14). A later
one-line tidy of the text (no change of behaviour) was followed by the three `why` tests of theta-api. The workspace suite and
the GPU builds were not run.

## Not covered

- 3-way pots and preflop: `postflop_why` is heads-up postflop only, so there is nothing to check.
- By this checker: river cards below a solved flop or turn, and more than one turn card per line (the review's test covers both).
- The numbers of flop decisions, and of turns not marked `recompute`: there the hands, ranges, replies, frequencies, gains
  and sums are checked, but the parts are not worked out again.
- On a flop with interchangeable suits a piece is still a hand and its suit twins together, and "worse" or "better" is judged
  on their joint equity.
- Solves made on a GPU. (Nodelocks, private copies, bunching, ICM and the pages in a browser: see the review.)

## Independent review, 2026-12-24

Reviewed: 51a37ec23 against its merge base 2359bb3fa, by an agent that did not write it.

**The engine fix is right.** `crates/theta-postflop/tests/why_brute.rs` works the split out again from its definition, one pair of
hands at a time, with its own evaluator and its own rule for which suits are interchangeable. 1,504 splits on 260 random spots (206 on
flops, 440 on turns, 858 on rivers; 134 below a card that breaks a swap, 1,048 with a nodelock by class or by combo; suits weighed
unalike in half of the ranges; reduced and full trees): none differs by more than 0.2 % of the pot. Seven errors planted in `why.rs`
were all caught, the old grouping among them. Suit twins counted as one hand on the flop itself move at most 0.4 % of the pot
from one part to another, never the gain. The same mistake was looked for in every other reader of `suit_perm` and `sym`: they all use `live_pairs` (or
`iso_mirrors`, which does), or need the starting board only.

**Found and fixed**, each with a test that failed before:

1. The `split` part was left out when a bet or call was named. On ten rivers 355 of 43,080 bets that gain most by splitting the pot
   were a "folds out worse", "block bet" or "bluff", and 84 calls on rivers and turns a "value call" (a straight that mostly chops). Now "splits the pot".
2. A river bet that makes the *same* hand fold was "folds out worse": 44 on 9h8d7c6s5h beats none of the hands it folds out. Now
   "folds out the same hand", and the part is "Folds out worse or same". One golden, 12 KT raises, words only.
3. The tips called a raise "the bet", and a raise over a smaller raise was compared with a "smaller bet".
4. My Hands put "Best" by the louder action always: a call that should be a fold read "Best Call (yours) over Fold". Older than this branch.
5. Under 1100 px the panes of Postflop and My Hands lay over each other, so on a phone the WHY lines could not be read. Older than this branch.

**The checker** has its own cards, evaluator, ranges and split. It shares two rules with the engine by definition, not by code: who is
"worse" (over half of the all-in equity) and what "the same hand" is. Its gap was the bet's name against the parts (findings 1 and 2);
it checks that now, and finds the same 34 + 4 noise cases as before and nothing else on the ten rivers and seven turns. 221 planted
false statements, 221 caught. `pages.mjs` is new: the three pages in Chromium at 390, 900 and 1440 px, the last asking for dark mode (the app is light only).

**Gaps tried on the CPU** (three flops, reduced tree against full tree, parts against the node's EVs): nodelocks by combo, the private
copy (`aside`) and ICM agree. With exact bunching the trees agree. With separable or marginal bunching they do not quite, because those weights are
sampled and so not suit-symmetric; the strategies differ as the parts do.

**A bug outside this branch, not fixed here:** with bunching, `postflop_node` shows EVs worked out without the bunching weights
(`Game::node_ev_weight`). Kh7d2c5s9h, pot 5.5, 18 behind, exact bunching: 2.102 for OOP where the solve's value is 2.082. WHY is right there.
It is being fixed on `theta-bunching-default`. WHY numbers held against the node's EVs, to be checked again after that fix: each hand's `gain`
against `action_ev` of the target less the base (`check.mjs`, and the test `why_parts_add_up_to_the_action_evs`). Both solve without
bunching and agree now, so neither sees the bug. My one comparison with bunching (JsJd4c, its turn 3d and its river 3d 8c) was apart by up to 0.37 in a pot of 6;
after the fix it should agree. `why_brute.rs` uses no node EV and no bunching.

**The 0.5 % cases.** Naming nobody behind a part under 2 % of the split instead of 1 % leaves 28 of 34 on the rivers and 21 of 48 on the
four flops with interchangeable suits, and drops 2.8 % and 6.1 % of all names, nearly all of them right; 5 % leaves the same 28
on rivers and drops 8.5 %. Not worth it. What would remove them is naming a kind of hand only when it takes the reply at least 0.5 %
of the time, the checker's own bar: by definition no true name is lost, and the cost is one more number per name from the engine. Proposed, not done.

**Merging.** Tried on main f620b2411 with the ten READY branches in their order, then this one: the only conflict is
`theta-cli/tests/golden/ops_json.txt` (one line, every branch that changes a description meets there): record it again
(`GOLDEN_UPDATE=1`, `golden_cli`). `golden_api`, `golden_cli`, `exploit`, `my_hands`, theta-server, theta-study, the WHY tests and
`pages.mjs` pass on that merge. Two things for whoever merges:

- `theta-cloud-study-ui-1223` adds a Fold view (`web/app/js/foldmodel.js`) with the words of bug 3: "Ahead", "Catches up", "Loses later", "behind
  now". They are untrue for the same hands. Branch `theta-why-fold-words`
  holds both, with the Fold view on this branch's words: merge it in the place of this one (see the second reading).
- `theta-bunching-default` also meets it in `theta-study/src/myhands.rs` (the description of `why`: keep this branch's line and the new
  `bunching` entry) and `docs/operations.md` (generated). `theta-report-locked-gpu` and `theta-fgs-auto-depth`: `ops_json.txt` only.

**Run on the final code:** the workspace suite (`cargo test --profile fast-test --workspace`; its one failure was the golden of finding 2,
recorded again since and passing), `golden_api`, `golden_cli`, `pre-ci.sh` (clippy, arch, paths, secrets, operations page), `check-docs.sh`.
Not run: public CI, any GPU build (this branch changes no kernel; WHY itself runs on the CPU after a GPU solve), macOS and Windows.
Metal check owed: `postflop_why` after a flop solved on Metal against the same after a CPU solve, below a turn that breaks a suit swap (JsJd4c 3s).

## Second reading of the review's fixes, 2026-12-24

The review's own fixes (02386f748, 60a39f42d, 8819929f2, 16f1065ab and the golden 873ebd95a) were read by another agent, who wrote neither
them nor the work before them. What that agent changed was read by a third, who found one hole in it (closed) and nothing after that.

**The fixes are right, and each has a test that fails without it.** Each was undone on its own:

| undone | caught by |
|---|---|
| a bet named by its split | `bet_kinds`; `why_names_a_bet_or_a_call_that_splits_the_pot` |
| a call named by its split | `call_kinds`; the same API test |
| "folds out the same hand" | the same API test |
| the tips that called a raise "the bet" | `why_model` (3 checks) |
| "Best" by the solve's best action | `pages.mjs` only, a script run by hand; now `why_model` too (`bestSide` in `whymodel.js`) |
| the panes under 1100 px | `pages.mjs`: 5 checks on phone and tablet |

The golden differs in 12 words and no number.

**Found and fixed:** a call before the river could still hide its split. 44 on TsTd9c9h facing half the pot (both pairs on the board) gains 0.82 by
splits and 0.49 from hands it trails, pays 3.20, and was an "underdog call". The split counts there now, and a call that mostly splits is a
"bluff-catcher" only where worse hands bring at least 30 % of its gains. No golden moved. `docs/GUI.md` still had the old words of a call.

**In the browser** (`pages.mjs` at 390, 900 and 1440 px, screenshots looked at): 33 of 33.
My Hands needed more than 120 s on four busy cores, so that wait is longer now.

**`theta-why-fold-words`** is this branch merged with `theta-cloud-study-ui-1223` (e99572525), plus the follow-up. Its words were right, but as
column headings they ran into each other at every width, and at 1180 px the table's numbers did not fit either. Each hand class now stands
over its numbers, with short headings ("Fav. gains", "Dog loses"; the full words in the tooltips). Seen on a solved turn (Ks9s4d2c, pot 20, 60
behind, no further ante, BTN facing b75) at 390, 1180 and 1440 px: nothing overflows. On this merge theta-server's 66 tests pass (the
SIGINT one only when not started from a shell's background job, where that signal is ignored), and so does `pre-ci.sh`.

Run on the final code (Linux, CPU): theta-study, theta-server (`why_model`, `http`, lib), theta-postflop (lib, `why_brute`), theta-api (lib, `exploit`,
`my_hands`, `golden_api`) and `golden_cli`: 403 tests, none failed. GPU builds, macOS, Windows and public CI were not run. The Metal check above is still owed.
