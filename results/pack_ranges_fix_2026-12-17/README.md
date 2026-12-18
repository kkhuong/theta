# UI-audit correctness fixes (2026-12-17, slot e, branch `theta-audit-fixes`)

The UI audit of 2026-12-17 ("Problems that aren't UI") found four data / logic problems. The UI is about to be
redesigned, so only data and logic changed here; the app's JavaScript only reads the new fields (no layout).

| # | Problem | Verdict | Fix |
|---|---|---|---|
| 1 | `mtt-40bb` pack: the BB's SRP range has no pocket pair | **Not a data bug.** Every pack range is GTO Wizard's library range, checked by hand name; the library's BB jams those pairs | Builder reads by hand name and checks itself; regression test; docs say why |
| 2 | Study summary at a card node shows the decision before it; "most aggressive with … 0%" at a call/fold node | Bug (app read a stale node; summary ignored that nobody raises) | `postflop_study` carries its own node's range values; aggression sentences only when the player bets or raises; a "continues" sentence facing a bet |
| 3 | My hands: bets logged "raise", sizes in chips beside stacks in bb, a 7.5bb river bet graded "All-in 6850" | Bug (smaller tree over the memory limit + nearest size by chips, unsaid) | A bet is read as the all-in only if it puts in half of it, else the walk stops with a note; bb labels (chips kept); replay verbs |
| 4 | An edited spot keeps its old result on screen unmarked | Missing logic | New operation `spot_fingerprint`; the Preflop and Postflop pages flag a result the form no longer matches |

## 1. The `mtt-40bb` pack's ranges

**Ante structure:** GTO Wizard's MTT library (MTTGeneral 8-max ChipEV, depth 40.125bb): every player antes 0.125bb
out of a 40.125bb stack (1bb in all), so 40bb behind before the blinds; BTN opens to 2.3bb. SRP pot 6.1bb, 37.7bb
behind; 3-bet pot (BB 3-bets to 9.2bb, BTN calls) 19.9bb, 30.8bb behind. Push/fold items: 1bb BB ante, blind first,
from the stack.

**How the pack was built:** `results/break_mode_2026-12-17/make_pack.sn` took four actions of the fixture
`fixtures/gtow/preflop_lib_8max_40bb_regular_ante.json` (collected by `poker-coach/tools/gtow_ref.js` from GTOW's
library API, which sends the 169 classes alphabetically; the collector maps them to the grid by name): BTN open R2.3
(SRP IP), BB vs BTN open C (SRP OOP), BB R9.2 (3BP OOP), BTN open x BTN's call of the 3-bet (3BP IP). It zipped the
arrays with `meta.order169`. It never used the BB's all-in (RAI).

**Check (poker-coach's cell-placement rule), `check_pack.sn`:**
1. `order169` is the 13x13 grid order (AA AKs … A2s / AKo KK … / … 22); the landmarks AA, AKs, AKo, KK, T9s, 72o,
   32o, 22 read by name sit at the grid index of their name with the same strategy and EV; the pairs' EV falls from
   AA to 22 at both preflop nodes (a swap inside the pairs would break it: the rebuilt-totals check cannot see one);
   AA and KK never fold.
2. Every pack range rebuilt **by hand name** and compared class by class with the pack's text.
3. The SRP ranges compared with an independent read: the BB's and BTN's ranges at the flop roots of GTO Wizard's own
   postflop library solutions of the same spot (six flops, 1326 combos each, board-blocked combos left out).

| Pack item | Range | GTOW node, by hand name | Entries | Combos before | Combos after (rebuilt) | Max class diff |
|---|---|---|---|---|---|---|
| SRP BTN vs BB 40bb | `oop_range` | BB calls the 2.3bb open | 125 | 785.52 | 785.52 (785.50 unrounded) | 0 |
| SRP BTN vs BB 40bb | `ip_range` | BTN opens to 2.3bb | 107 | 676.82 | 676.82 | 0 |
| 3BP BB vs BTN 40bb | `oop_range` | BB 3-bets to 9.2bb | 54 | 163.36 | 163.36 | 0 |
| 3BP BB vs BTN 40bb | `ip_range` | BTN opens, calls the 9.2bb 3-bet | 57 | 259.62 | 259.62 | 0 |

The rebuilt pack is byte-identical. SRP vs GTOW's postflop library flop roots (6d5c4h, Ah9d4c, Ks7d2c, Qs8s3s,
QsQd5c, Th9h6c): largest class difference 0.002 (BB) and 0.001 (BTN), i.e. the 3-decimal rounding.

**Why there are no pairs** [GTOW] (library MTTGeneral 8-max ChipEV 40.125bb, 0.125bb ante each; BB vs the BTN's 2.3bb
open, SB folded; % of the time: fold / call / 3-bet to 9.2bb / jam 40bb):

| Pair | Fold | Call | 3-bet 9.2bb | Jam |
|---|---|---|---|---|
| AA, KK, QQ, JJ, TT | 0 | 0 | 100 | 0 |
| 99 | 0 | 0 | 94.5 | 5.5 |
| 88, 77 | 0 | 0 | 0 | 100 |
| 66 | 0 | 0 | 25.5 | 74.5 |
| 55 | 0 | 0 | 52.0 | 48.0 |
| 44 | 0 | 0 | 20.5 | 79.5 |
| 33, 22 | 0 | 0 | 0 | 100 |

The library BB never just calls a pair at this depth: 22, 33, 77 and 88 are 100% jams, so they are in neither the
SRP (calls) nor the 3-bet pot (9.2bb 3-bets); 44-66 are in the 3-bet pot at their 3-bet frequency. The pack has no
BB-jam pot (a jam ends the hand preflop). The audit's comparison was a different tree: the custom BB-ante tree
(1bb BB ante, BTN opens to 2.1bb, no BB jam offered at 40bb), where the BB calls 22 100% of the time. Octopi's 40bb
ChipEV library (0.125bb ante on top, 2.3bb open, a jam offered) also jams 77 98% and 88 86% of the time and splits
22 / 33 between jam and call (`poker-coach/tools/range_query.js compare "BB vs BTN open" --depth 40`).

**Push/fold items:** the pack stores only the arguments (8 x 10bb and 8 x 15bb, 1bb BB ante blind first); theta
solves them. Checked by name in theta's answer (theta `nash`, chip EV, these arguments): first-in jams at 10bb U8
17.0% (33+, A4s+, ATo+, K9s+, KJo+, Q9s+, J9s+, T9s, 98s 48.6%), U7 20.2%, LJ 23.4%, HJ 29.6%, CO 34.2%, BTN 44.2%,
SB 74.0%, every seat from U7 on with 22+; at 15bb U8 12.6% (55+, 44 49.7%, …) to SB 64.2%. AA jams everywhere,
72o folds U8.

**Cache:** nothing to invalidate. The ranges did not change, and the solve cache's key is the normalised arguments
(range texts included) plus theta's version and build, so any future range change is a different key: an answer
solved from other ranges can never be served for the new ones (`crates/theta-api/src/cache.rs`, `Cache::key`).

**Kept from now on:** `make_pack.sn` reads every class by name and asserts the order; theta-study's test
`packs::tests::builtin_pack_ranges_are_the_gtow_library_by_hand_name` rebuilds the four ranges from the fixture by
name and asserts 22 / 33 / 77 / 88 are library jams; USAGE.md ("Fast packs") says why the SRP range has no pairs. The
pack's own `description` was left as it is (it is in the `study_modes` golden, which slot a's open branch also
changes): suggested wording for the redesign's pack list: "At 40bb GTOW's BB never flats a pocket pair: 22, 33, 77,
88 jam, so the SRP's BB range has none."

## 2. Study summary (`postflop_study`)

**Cause.** (a) The summary's EV / EQR rows read `node.players.*.values`, a node the Postflop page hands the study
panel with `setNode`; at a card (chance) node `drawChance` loads the study but never calls `setNode`, so the rows
kept the last decision's node (the audit's 1.92 / 4.08 beside "Ranges here" 3.57 / 2.43). `postflop_study` itself had
no range values to give. (b) The "most aggressive with …" sentence ran whenever the node *had* a bet or raise action,
also when it is never used: facing a bet with an unused all-in raise it printed every category at 0%.

**Fix.** `postflop_study` puts the node's own `players.{oop,ip}.values` (EV, EQ, EQR exactly as `postflop_node`,
none at a card) in its answer, and the app's summary reads them from the study answer of that very node (the page's
node only for an older server). The aggression sentences (polarised / linear / range bet, most / least aggressive,
flush draws) appear only when the player bets or raises 0.5%+ of the time; facing a bet, a new sentence says which
made-hand categories continue (call or raise) most and least; the most / least lists never name the same category
twice.

**Tests.** `theta-api/tests/study_postflop.rs::study_values_at_a_card_node_and_a_call_fold_node`: a turn spot's
study values equal `postflop_node`'s at the turn root and at the river card after check-check, and differ between the
two; a river call/fold node whose all-in raise is used 0.1% of the time has no aggression sentence and has the
continue sentence. Golden `postflop_study_quiz_categories`: `players.*.values` added, nothing else changed.

**Before / after** (`snake results/pack_ranges_fix_2026-12-17/before_after.sn BEFORE_BIN AFTER_BIN`, main's
theta-website vs this branch's; small spots so they solve in seconds):

```
BEFORE  turn spot, river card after check-check: study values None | node values OOP EV 97.874, IP EV 2.126
        river, IP facing a pot-size bet (Fold 47.6%, Call 52.3%, All-in 0.1%):
          - Most aggressive with middle pair 0%, top pair, good kicker 0%; least with top pair, good kicker 0%, middle pair 0%.
AFTER   river card: study values OOP EV 97.874 / EQ 0.939, IP EV 2.126 / EQ 0.061 (= the node's; EQR none at a card)
        river, IP facing the bet:
          - Continues (calls or raises) most with top pair, good kicker 99%; least with middle pair 32%.
```

## 3. My hands (`my_hands`)

**Cause of "All-in 6850".** Reproduced with the fixture hand (`crates/theta-api/tests/data/my_hands.txt`, hand
300000000001: 8000 chips at 100/200 with a 25 ante, 40bb; CO opens to 2.5bb, the hero calls in the BB; flop Ks7d2c
check, 2bb bet, call; turn 5h check-check; river 9s the hero bets 7.5bb, villain folds). Each flop is solved in a
small tree; when that tree is over the memory limit (the audit ran with under 1 GB free), my_hands solves a smaller
one: one flop size (50%) and only check or all-in on the turn and river. The hero's bet was then mapped to the
nearest *tree* size by chips, and the only size was the all-in (6850 chips = 34.25bb behind after the flop bet was
read as 3.13bb): "Played All-in 6850", graded a mistake against Check. Nothing said the tree was smaller or that the
size had been changed. `THETA_MEMORY_MB=600` reproduces it on any machine.

**Cause of "raise" and chips.** `import_hands` follows HRC's action model (fold, check, call, raise; a raise's
amount is the street total), so a flop bet arrives as "raise 400"; the replay printed that word. The graded
decisions used the solve's labels, which are in chips.

**Fix** (`crates/theta-study/src/myhands.rs`):
- `pick_action`: an all-in maps to the tree's all-in; a bet that is not all-in is read as the tree's all-in only when
  it puts in at least half of it; otherwise the nearest other size; with none, the walk stops there and `notes`
  says so: "graded up to the river: your bet 7.5 bb (1500) is not in the solved tree, which has Check, All-in 34.3
  bb". The smaller tree is said in `notes` and in each of its decisions (`tree_note`).
- Postflop decisions in bb: `action`, `best`, `mix[].label`, WHY's `target` / `base` ("Bet 3.13 bb (50%)", "All-in
  34.3 bb"; halves away from zero), `mix[].ev_bb` (prize EVs converted as `loss_bb` is); the chip labels kept as
  `action_chips`, `best_chips`, `mix[].label_chips` (the app shows them on hover); `played` = the hand's own action
  ("Bet 7.5 bb"), `mapped` when it was graded as another size ("graded as Bet 11.9 bb (50%), the nearest size in the
  solved tree"); `line` words in bb.
- Replay actions: `verb` (a "raise" with no bet before it on a postflop street is a bet; preflop the big blind is the
  first bet), `text` in bb ("bets 2 bb", "raises to 2.5 bb", "calls 1.5 bb", "(all-in)") and `chips` ("bets 400").
  The import's own fields are unchanged.

**Tests** (theta-study `myhands::tests`): `a_bet_maps_to_the_all_in_only_when_it_is_one_or_near_it` (the fixture
hand's river in the small and the full tree, an all-in, a big bet, the golden hand's 4000 bet still mapping to the
50% size), `labels_are_in_big_blinds`, `the_replay_says_bet_or_raise_in_big_blinds` (the fixture hand). Goldens
`my_hands`, `my_hands_icm`: only the label fields above changed and the new fields were added (below).

**Before / after** (hand 300000000001 alone, `THETA_MEMORY_MB=600`, defaults; before = this slot's build of main):

| | Before | After |
|---|---|---|
| Replay | `5 check; 3 raise 400.0; 5 call 400.0; …; 5 raise 1500.0; 3 fold` ("charlie raise 2.0 bb", "You raise 7.5 bb") | `5 checks; 3 bets 2 bb; 5 calls 2 bb; 5 checks; 3 checks; 5 bets 7.5 bb; 3 folds` |
| River decision | "Played All-in 6850, best Check: mistake" | not graded; notes: "the full tree was over the memory limit: solved with one flop bet size (50%) and only check or all-in on the turn and river, …" and "graded up to the river: your bet 7.5 bb (1500) is not in the solved tree, which has Check, All-in 34.3 bb" |
| Flop call | "Call 625" | played "Call 2 bb", graded as "Call 3.13 bb" (the tree's 50% bet) |
| Full tree (enough memory) | river "Bet 1750 (70%)" (default ranges, before) | river graded as "Bet 8.75 bb (70%)" (chips "Bet 1750 (70%)" on hover), played "Bet 7.5 bb", `mapped`: "graded as Bet 8.75 bb (70%), the nearest size in the solved tree" (run with narrow `ranges` so the full tree fits while the machine was swapping: same tree sizes) |

Not changed here (UI wording, for the redesign): WHY's "from …" names the opponent's hand kinds that pay or fold,
which the audit found reads backwards.

## 4. Stale results: `spot_fingerprint`

**Logic.** New operation `spot_fingerprint {operation, args, result?}` -> `{fingerprint, stale}` (`theta-api`
`cache::spot_fingerprint`): SHA-256 (16 hex digits) of the solve cache's normalised arguments (defaults filled in,
keys sorted, whole numbers one way, range texts without spaces) without the arguments that only set the solving or
the output (`accuracy`, `max_iterations`, `iterations`, `time_limit`, `mode`, `seed`, `algorithm`, `storage`, `threads`, files,
`detail`, …; `NOT_THE_SPOT`). Same spot -> same fingerprint whatever the accuracy, mode, iterations, threads or spaces;
any change of board, pot, stacks, blinds, ante, ranges, sizes, payouts, engine (push/fold -> full tree) or models ->
another. With `result` the answer says `stale: true/false`.

**App** (`app/js/stale.js`, used by `preflop.js` and `postflop.js`): after a solve the page keeps the fingerprint of
the arguments it solved with; after each edit of the form (the existing debounced memory check) it asks for the
form's; when they differ, `data-stale="true"` on the page root and one plain line under the Solve bar ("The spot in
the form has changed since this solve: …"). A file opened (its spot unknown) clears the flag; a restored Postflop
spot keeps its arguments in the browser store. Styling is left to the redesign.

**Tests.** `cache::tests::spot_fingerprint_is_the_spot_not_the_solving` (same / different spot cases for
`postflop_solve` and `nash`, the stale answers, an unknown operation); golden case `spot_fingerprint` (new); the app's
page smoke `results/gui_merge_2026-12-16/smoke/pages/w7-stale.mjs` (10/10 in jsdom against this build: Postflop pot
edited -> stale and the line shown, pot back -> current, accuracy only -> current; Preflop Final table solved, then
the Cash form -> stale; the existing `postflop`, `preflop` and `w5-myhands` pages pass too). Found
on the way: removing keys from the canonical map in place changed the fingerprint (serde_json keeps insertion order
and `remove` moves the last key), so the map is filtered instead.

## Goldens: which changed and why (no other answer changed)

Full `golden_api` run before re-recording: exactly 4 of 60 cases differed; the path-level diff (want vs got):

| Case | Changed | Added |
|---|---|---|
| `my_hands` | `decisions[].action`, `best`, `mix[].label` (2 of 3; "Check" unchanged), `why.target`: chips -> bb | `action_chips`, `best_chips`, `played`, `mapped`, `mix[].label_chips`, `mix[].ev_bb`; `replays[].actions[].verb/text/chips` (52 actions) |
| `my_hands_icm` | the same fields (2 decisions) | the same fields |
| `postflop_study_quiz_categories` | nothing | `players.{oop,ip}.values` (2 steps) |
| `spot_fingerprint` | new case | |

No EV, loss, frequency, verdict, range or strategy changed in any case; the other 56 API cases are identical.
`golden_cli`: `ops_list`, `ops_json` and `call_unknown` list the new operation (nothing else changed). The fast pack
JSON, `fast_pack` outputs and every solve are unchanged.

## Files

- `check_pack.sn`: bug 1's check (exit 1 on any failure). `before_after.sn`: bug 2 / 4 before and after through two
  builds' HTTP APIs.
- Code: `crates/theta-study/src/{packs,postflop,myhands}.rs`, `crates/theta-api/src/{cache,lib}.rs`,
  `crates/theta-server/web/app/js/{stale,study,myhands,postflop,preflop}.js` (stale.js embedded in theta-website:
  `crates/theta-server/src/http.rs`, ASSETS); `results/break_mode_2026-12-17/make_pack.sn`.
- Docs: `docs/USAGE.md` (postflop_study, My hands, Fast packs, Solve cache: spot fingerprint), `docs/GUI.md`,
  `docs/operations.md` (generated).
