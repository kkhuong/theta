# Short all-ins by the TDA rules (2026-12-24, branch theta-tda-reopen)

Decided by the owner on 2026-12-24, to be easy to undo. It answers question 3 of `results/preflop_fuzz_2026-12-24`.

## How to undo it

- **Try the old rules:** set `TDA_RAISES` to `false` in `crates/theta-runtime/src/rules.rs` and build. One switch for both engines; the old rules are still in the code beside it.
- **For good:** revert the commits of `git log --oneline --grep "short all-ins by the TDA rules"`, newest first, in one call: `git revert ID ID` with the ids as it lists them (two: the change, and a correction of
  this note). They hold the whole change: code, tests, docs, this note.

Both were tried: the revert gives the code of before to the letter. With the switch off four tests fail, because they describe the TDA rules (the revert takes them back too):
`short_all_ins_reopen_only_for_who_faces_a_full_raise`, `one_short_all_in_does_not_reopen` and `the_tda_examples` (theta-preflop, `betting.rs`), `short_all_ins_reopen_by_what_a_player_faces`
(theta-postflop, `multiway/tree.rs`). The long Monte Carlo search fails as well, as its reference (`fuzz/chips.rs`) follows the TDA; the quick searches pass either way.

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
- A line typed into a solve (`nash`, `subtree.start`) or a Monte Carlo save opened again must fit the solver's tree, so a raise the TDA forbids is refused there.

## What it changes

- 93 ordinary preflop hands (the review's set: 2 to 9 players, 5 to 100bb, four ante types, ChipEV and tournaments): the same bits with the switch on and off; the 97 in HRC mode too.
- Preflop, 50 / 2.5 / 50 / 3.2 / 50bb, no ante, Monte Carlo, 300,000 deals: EVs move by at most 0.023bb, which is within the noise of such a run.
- 3-way, pot 60, stacks 300 / 45 / 300 and 300 / 300 / 42, bet 50 %, raise 60 % and all-in, Ks8d4c2h7s, Qs9s5d2c, 7h7d2s3c9d, 400 iterations: EVs move by at most 0.066 chips (0.11 % of the pot), the trees
  have 5 to 9 % fewer decisions. Twelve other 3-way spots with short stacks where no all-in is short of a full raise: the same numbers.
- Random search against the reference, which now has the TDA rule: 1,407 enumerated and 1,798 Monte Carlo hands, no mismatch. It says little about this rule: with the old rule 2 of the Monte Carlo
  hands and none of the enumerated ones fail. The tests of the TDA's examples are what holds it.

CPU workspace suite: 1,773 passed, 0 failed, 38 ignored; no golden changed; clippy adds no warning; check-docs, check-arch and both scans clean. Not run: macOS and Windows type-checks of this
commit (no platform code in it), Metal, CUDA.

Owes an independent review.
