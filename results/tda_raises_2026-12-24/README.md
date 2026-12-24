# Short all-ins by the TDA rules (2026-12-24, branch theta-tda-reopen)

Decided by the owner on 2026-12-24, to be easy to undo. It answers question 3 of `results/preflop_fuzz_2026-12-24`.

## How to undo it

- **Try the old rules:** set `TDA_RAISES` to `false` in `crates/theta-runtime/src/rules.rs` and build. One switch for both engines; the old rules are still in the code beside it.
- **For good:** revert the commits of `git log --oneline --grep "short all-ins by the TDA rules"`, newest first, in one call: `git revert ID ID` with the ids as it lists them (the change, a correction of
  this note, the review's fix and its tests, the author's addition to it). They hold the whole change: code, tests, docs, this note.

  **Since the merge of 2026-12-24 (`results/merge_2026-12-24c`)** the revert stops at one line of code and at tests: in `theta-api/src/nash/args.rs` (`start_actions`) take `"R" if pos.can_raise()` and
  `pos.raise_to(setup.grain.units(chips))` (the amounts are counted per hand now); in `betting.rs` and `multiway/tree.rs` drop the conflicting tests, all of them this rule's; delete `theta-postflop/tests/multiway_tda_raises.rs`;
  and in `theta-api/tests/merged_pairs.rs` write `true` for `!theta_runtime::rules::TDA_RAISES`. The switch needs none of that.

Both were tried on the branch: the revert gives the code of before to the letter. With the switch off six tests fail, because they describe the TDA rules (the revert takes them back too):
`raises_made_by_hrcs_rule_are_replayed_as_they_are`, `short_all_ins_reopen_only_for_who_faces_a_full_raise`, `one_short_all_in_does_not_reopen` and `the_tda_examples` (theta-preflop, `betting.rs`), `short_all_ins_reopen_by_what_a_player_faces`
(theta-postflop, `multiway/tree.rs`), `what_hrcs_rule_made_still_opens` (theta-api, `tests/tda_files.rs`). The long Monte Carlo search fails as well, as its reference (`fuzz/chips.rs`) follows the TDA; the quick searches pass either way.

## The rule

TDA rules 2026, version 1.1 (https://www.pokertda.com/poker-tda-rules/), 45-A and 49-A:

- A player who has acted may raise again only when facing at least the last full raise, whether one all-in or several short ones together put it there.
- The next raise is by at least the last full raise over the largest bet.

Example, blinds 0.5 / 1bb, no ante: HJ (50bb) to 2bb, CO all-in 2.5bb, BTN (50bb) calls, SB all-in 3.2bb, BB folds, HJ calls. The BTN owes 0.7bb, less than the last full raise of 1bb.

| | before | now |
|---|---|---|
| BTN after HJ's call | call, fold, raise | call or fold |
| HJ, who owes 1.2bb | may raise | may raise |
| the least raise over 3.2bb | to 4.4bb | to 4.2bb |
| under the gun all-in 1.5bb, the least raise over it | to 2bb | to 2.5bb |
| 3-way pot after the flop: A bets, B all-in for a little more, C calls | A may raise | A may call or fold |

The addendum's examples 1, 1-A, 1-B, 2, 3, 3-A, 3-B of rule 49 and example 2 of rule 45 are tests (`the_tda_examples`). After the flop, a bet all-in for less than a big blind is not in
the TDA rules; the preflop engine's postflop streets follow Robert's Rules (no-limit rule 2): the least raise is a big blind more, and who checked may only call.

## Where it applies

- Preflop engines (enumerated and Monte Carlo, with its postflop streets): `Position::build` in `betting.rs`. **HRC mode keeps HRC's rule.**
- 3-way (and 4-way) postflop: `multiway/tree.rs`. The big blind is not known there: a player who checked and faces a bet all-in for less than one may raise, unless `min_bet` is given.
- 2-way postflop and Play already do this: with two players, a short all-in leaves nobody to raise against.
- The GPU kernels take their trees from these functions; no kernel changed.
- **Imported hands are not affected** (a first version of this note said they could be refused; that was wrong). The history readers, the review and My Hands take the actions as the site wrote them. Four
  made-up PokerStars hands, three with a re-raise the TDA forbids: `import_hands`, `review_hands` and `my_hands` open all four and give the same bytes with the switch on and off.
  My Hands grades no decision in them, with either rule. The 331 hands of the test files have no raise that only the old reopening rule allows.
- **What was made elsewhere stands** (since the review, below): a saved tree and a line typed into a solve (`subtree.start`) may have a raise that HRC's rule allows and the TDA's does not. HRC writes such files.
  The other way round too: a tree saved in theta's own mode opens in HRC mode, and with `TDA_RAISES` off.
  `Position::replay` and `raise_as_given` accept it as it is; what theta offers itself, further down the same line too, is by the TDA alone.

## What it changes

- 93 ordinary preflop hands (the review's set: 2 to 9 players, 5 to 100bb, four ante types, ChipEV and tournaments): the same bits with the switch on and off; the 97 in HRC mode too.
- Preflop, 50 / 2.5 / 50 / 3.2 / 50bb, no ante, Monte Carlo, 300,000 deals: EVs move by at most 0.023bb, which is within the noise of such a run.
- 3-way, pot 60, stacks 300 / 45 / 300 and 300 / 300 / 42, bet 50 %, raise 60 % and all-in, Ks8d4c2h7s, Qs9s5d2c, 7h7d2s3c9d, 400 iterations: EVs move by at most 0.066 chips (0.11 % of the pot), the trees
  have 5 to 9 % fewer decisions. Twelve other 3-way spots with short stacks where no all-in is short of a full raise: the same numbers.
- Random search against the reference, which now has the TDA rule: 1,407 enumerated and 1,798 Monte Carlo hands, no mismatch. It says little about this rule: with the old rule 2 of the Monte Carlo
  hands and none of the enumerated ones fail. The tests of the TDA's examples are what holds it.

CPU workspace suite: 1,773 passed, 0 failed, 38 ignored; no golden changed; clippy adds no warning; check-docs, check-arch and both scans clean. Not run: macOS and Windows type-checks of this
commit (no platform code in it), Metal, CUDA.

## Review (2026-12-24)

By an agent that wrote none of this; 51505a94 and 4d566e79 read in full against 61a627ac. **The rule is right in both engines. One real break was found and fixed: files of HRC's.** The reviewer's
fix was read by the author of the rule, who agrees and added the other direction: a tree saved in theta's own mode with the TDA's least raise (to 4.2bb where HRC's is 4.4bb) was refused in HRC mode.

**The rule, by hand first:** single short all-ins, several that add up, who has and has not acted, the least raise after each, short blinds, the four ante types, straddles, a dead small blind, a first bet for less than a big blind. Then two
tests with a ledger that shares no code with the engines or with `fuzz/chips.rs` (what each player had in front when he last acted, and the wagers one by one), on hands made to meet the rule:

| | Decisions | Closed to who has acted | Opened by several short ones | Old rule says otherwise: who / the least |
|---|---|---|---|---|
| Preflop engine with its postflop streets, 300,000 hands, 3 to 6 players (`theta-preflop/tests/tda_raises.rs`) | 1,979,794 | 20,999 | 1,322 | 2,012 / 109,240 |
| 3- and 4-way trees, 400, every node (`theta-postflop/tests/multiway_tda_raises.rs`) | 283,245 | 10,883 | 128 | |

No difference in who may raise, the least or (preflop) the most. The same preflop hands in HRC mode match HRC's rule written out a second time. Both tests take about a second and follow the switch.

**Found and fixed: hands saved by HRC did not open.** A Monte Carlo tree with one raise that only HRC's rule allows was refused as a whole (`load`, going on, `line_stats`, `hand_histories`, `bunching`), where the program of before
opened it. It does not take a re-raise: after an all-in of 1.5bb HRC's least raise is to 2bb, the TDA's to 2.5bb, so any HRC tree with a minimum raise over a short all-in was refused. And a flop solved after such a line
(`subtree.start` "R1.5, R2, F, C") was solved without a word as after R2.5, in another pot. Both stand as they were made now, with the EVs of before to the last bit. Tests: `theta-api/tests/tda_files.rs`,
`raises_made_by_hrcs_rule_are_replayed_as_they_are`; the first fails without the fix.

**Files made with the old rule** (saved by the build of 61a627ac, opened by this one), none opens as something else:

- Monte Carlo (`.hrcz`, `.theta`): with their own tree and EVs, as HRC's files (above).
- 3-way postflop: refused when the tree has a raise the TDA forbids ("the file has 95 decisions, the tree built from its settings 86: not the same game"), exact and 16-bit saves, opening and going on. Such a raise always has decisions below
  it, so the count always differs. Without one (300 / 300 / 300): the same EVs. Theta is unreleased, so these files are not converted.
- The enumerated engine saves no hands.

**A played hand** (PokerStars text written by the reviewer: the example under "The rule", the BTN re-raising to 14bb): `import_hands`, `my_hands` and `review_hands` open it, with the same answer from both builds.

**Every place that decides:** all of theta-preflop, the previews, the memory estimate, live sessions, the hand writer and the training data go through `Position`; 3-way through `multiway/tree.rs`, its GPU plan included. 2-way postflop and Play have two players.
"Add action" on a saved tree offers by the TDA. No place was forgotten.

**Undo:** the commits that `git log --grep "short all-ins by the TDA rules"` lists, reverted newest first in one call: no conflict, and the tree of 61a627ac to the letter (tried with the first four of them). With the switch off
the six tests named above fail, and both ledger tests agree with the old rules.

**Run** (Linux x86-64, `fast-test`): theta-preflop, theta-hrc, theta-library, theta-history, theta-play and theta-cli in full, the 3-way tests of theta-postflop, and of theta-api the unit, golden, 3-way and ICM tests with the new one: 523 passed,
0 failed, no golden moved. Clippy: nothing on changed lines. `check-arch.sh --strict`, `check-docs.sh` and both scans clean. The other packages were not run again. Not run: macOS, Windows, any GPU.

**Not in the TDA rules, as the author says:** in a 3-way pot without `min_bet` a first bet all-in for less than a big blind counts as a full bet.

**After the author's addition:** theta-preflop, theta-hrc, theta-library, theta-history, theta-save and theta-script in full (379 passed), and of theta-api the unit, golden, save, random and bad-input tests (84 passed), 0 failed, no golden moved.
The reviewer read the addition (2336a2a4) and agrees: only actions made elsewhere see it, the trees built in either mode do not. The rule and ledger tests and `tda_files.rs` pass on it; with it taken out its two new cases fail.
