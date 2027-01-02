# theta-draw

WSOP Badugi engine (layer 1). Rules first: deal, blinds, limit betting, raise cap, draws, reshuffle, showdown, side pots. Ranking stays in `theta-cards` (`badugi`). Hold'em engines stay hold'em.

- `rules/`: one hand, dealt and played by the rules.
- `hands/`: hands by number, suit twins (`classes`), what a hand is worth to draw to (`draw_value`), ranges.
- `solve/`: the public tree (`tree`), the exact last round (`last_round`, `showdown`), a whole hand by dealt pairs (`pairs`) or by whole ranges (`ranges`), two to six players with whole ranges (`table/`: the game, what a decision looks like, the trainer, its strategy, and both on disk), the trained strategies a computer has (`library`), a saved strategy (`blueprint`), and a tiny game solved exactly to grade them (`referee`, tests only).

Play against a bot is `theta-play`'s `badugi`. File names in the notes below are those of their day.

See `docs/design/badugi.md`, Development progress.

## Think-through, solver and Play fixes (2026-12-30)

1. **Who else uses this?** `LastRound` is read only by `play.rs` and tests in this crate. `HuPlay` is read only by `theta-api/src/badugi_ops.rs` and `badugitool.js`. `Hand` is read by Play. No saves.
2. **Same logic twice?** The wrong opponent weighting was written three times (`walk`, `walk_avg`, `br`). All three now carry unnormalised counterfactual values. The solver's betting tree is a second copy of the rules in `hand.rs`; a test walks both together and compares legal actions and chips.
3. **Silent wrong:** values that do not sum to zero; exploitability measured by the same faulty walk; Play reading the wrong node; a split pot lost when tied hands use different card slots; a draw scored with cards already thrown. Tests: zero-sum check, a textbook polarised spot with a known answer, a pair-by-pair checker written separately, seat and line tests in Play, split-pot chip conservation.
4. **Must not change:** hold'em code and goldens, the ranking goldens, operation names and arguments.
5. **Tests first:** the polarised spot and the zero-sum check fail on the old walk.
6. **Small first:** a few dozen hands, then all 270,725.

## Think-through, draw continuation (2026-12-29, superseded)

1. **Who else uses this?** Play, `badugi_play_*`, Tools › Badugi. Hold'em Play is untouched.
2. **Same logic twice?** Draw choice lives in `draw_solver.rs`. Play calls it. Ranking stays in `theta-cards`.
3. **Silent wrong:** caching the last-round betting solve at the first draw would play Draw3 with the wrong pot. Draw continuation uses a separate EV cache. Draw3 betting still solves when that street starts. A stand-pat score that already assumed a later draw would tell Play to pat a 2-card hand. Each keep-set is scored by the remaining draw choices.
4. **Must not change:** last-round betting strategy, hold'em answers, `bunching: none` labelling.
5. **Tests:** nuts stand pat; a 3-card hand throws the dead card; four of a kind does not stand pat; first draw leaves `last_iterations` at 0.
6. **Small first:** last-draw choice against last-round EV, then Play.

## Think-through (2026-12-29)

1. **Who else uses this?** New crate. Shared files: workspace `Cargo.toml`, `scripts/check-arch.sh`, `docs/ARCHITECTURE.md`. Hold'em Play, `eval`, and `poker.rs` stay as they are.
2. **Same logic twice?** Ranking is only `theta_cards::badugi`. This crate does not re-rank. Shuffle for a full table lives here; the Tools tryout still uses `theta_cards::badugi::deal`. (One shuffle since 2027-01-01: `theta_cards::badugi::Shuffler`.)
3. **Silent wrong:** wrong actor order heads-up vs 6-max; raise cap left on at tournament heads-up, or lifted while other players remain; current-draw discards shuffled back in; a 3-card hand scored as a pat Badugi. Tests pin each of those.
4. **Must not change:** hold'em answers, hold'em Play, refusing `badugi` in `poker.rs` until a later slice.
5. **Tests:** `cargo test -p theta-draw` — refuse 9, HU and 6-max order, cap on/off, reshuffle, side pots, A234 beats a king-high pat.
6. **Small first:** one heads-up hand walked to showdown, then 6-max blinds and the cap.

## Rules this crate implements

- 2 to 8 players. 9 is refused. Default table size is 6.
- Deal 4 cards, starting at the small blind.
- 3+ players: SB left of the button, BB next. Heads-up: button posts SB and acts first pre-draw; BB acts first after each draw.
- Four betting rounds, three draws. Small bet on the first two rounds, big bet on the last two. BB equals the small bet. SB is half the BB (BB must be even).
- Pre-draw, the posted BB is the opening bet.
- Raise cap while more than two players remain in the tournament: one bet and four raises per round, even if the hand is already heads-up. Cap off only when the event is down to two.
- Draw 0 to 4 cards. Draw counts are public. Replacements wait until every live player has discarded or stood pat. Then one card is burned, even if everyone stands pat, and replacements are dealt in draw order.
- Reshuffle: current-draw discards stay out. Burns stay out. The last stub card is used if it can finish every remaining card of the round, including the burn; otherwise it is shuffled with the muck and earlier discards.
- Showdown: best Badugi wins. Identical ranks split. Side pots for all-in.

Tests: `cargo test --profile fast-test -p theta-draw`.

## Think-through, draw table by suit class and faster solves (2026-12-30)

1. **Who else uses this?** `DrawTable` and `LastRound` are read only by `play.rs` and tests.
2. **Same logic twice?** `for_hand` builds a round from its start or mid-round through one builder. The draw table scores each suit class once and copies the result to its twins.
3. **Silent wrong:** a discard mask copied to a twin without mapping suits; noise in the table ranking a weaker hand above a stronger one; a faster kernel that drifts. Tests: 16,432 classes, twins share a rank, mapped masks throw the same ranks, a stronger draw outranks a weaker one, the existing pair-by-pair checks.
4. **Must not change:** the last-round solver still solves every hand on its own.
5. **Tests first:** the ordering test fails on the 16-sample table.
6. **Small first:** measure one solve before and after.

Timings: `cargo test --profile fast-test -p theta-draw -- --ignored --nocapture`.

## Think-through, tiny exact game (2026-12-30)

1. **Who else uses this?** New module `referee.rs`. Nothing calls it yet. `hand.rs` gains one crate-only setter for hole cards.
2. **Same logic twice?** The public tree and every payoff come from walking `Hand`, so betting rules are not copied. Ranking comes from `Combo::key`.
3. **Silent wrong:** chance weights that do not sum to one; a discard drawn back; an information set that leaks the opponent's cards; a best response that picks per deal. Tests: weights, no repeated cards, a draw spot with a hand-computed answer, agreement with `LastRound` when draws are off, and a best response checked by trying every pure strategy.
4. **Must not change:** `LastRound`, Play, the rules engine's public behaviour.
5. **Tests first:** the hand-computed draw spot and the `LastRound` comparison are written with the module.
6. **Small first:** a few deals and one-card draws before a wider deal list.

## Think-through, sampled solver (2026-12-30)

1. **Who else uses this?** New module `sampler.rs`, called only by tests. `referee.rs` is refactored to share its public tree.
2. **Same logic twice?** The public tree, payoffs and draw menus move to one place (`tree.rs`), read off `Hand`. Referee and sampler both use it. `last_round.rs` keeps its own one-round builder, tested against `Hand`.
3. **Silent wrong:** a biased sampling weight; a discard drawn back; a strategy read at the wrong node; a draw mask read in the wrong suit order. Tests: the referee grades the sampler's strategy exactly; a two-draw spot with a hand-computed answer; suit twins read the same strategy.
4. **Must not change:** `LastRound`, Play, the referee's answers.
5. **Tests first:** the referee's existing tests guard the shared tree. `harder_game_converges` failed before the fix to skipped branches.
6. **Small first:** the tiny game, then a short run on the full deck.

## Think-through, scaling the sampled solver (2026-12-30)

1. **Who else uses this?** Only `sampler.rs` tests and `tree.rs` readers (referee, sampler).
2. **Same logic twice?** Draw menus come from `draw_solver.rs`. The public tree stays in `tree.rs`.
3. **Silent wrong:** shared rows that mix decisions with different action lists; a biased weight when only some draw choices are tried; pruning that hides the best draw. Tests: each cut is graded on the tiny exact game, and the uncut mode keeps its old tests.
4. **Must not change:** the referee, `LastRound`, Play, and the uncut sampler.
5. **Tests first:** a cost test for each cut on the tiny game.
6. **Small first:** tiny game, then one draw and three draws on the full deck.

## Think-through, threaded sampling (2026-12-30)

1. **Who else uses this?** Only tests of `sampler.rs`.
2. **Same logic twice?** Serial and threaded training share one walk. Threads read a frozen table and return updates.
3. **Silent wrong:** updates landing in the wrong row; results that depend on thread timing. Updates are merged in a fixed order. Tests: same bits on a rerun, and the threaded result graded on the tiny game.
4. **Must not change:** serial training.
5. **Tests first:** the graded threaded run.
6. **Small first:** tiny game, then the full deck.

## Think-through, best-response estimate (2026-12-30)

1. **Who else uses this?** New method on `Sampler`, called by tests.
2. **Same logic twice?** It reuses the sampler's walk and policy.
3. **Silent wrong:** grading the responder on the deals it trained on overstates the gain; an untrained responder understates it. The gain is measured on fresh deals, and compared with exact exploitability on the tiny game.
4. **Must not change:** ordinary training and the trained table.
5. **Tests first:** the comparison with the exact figure.
6. **Small first:** tiny game, then one draw on the full deck.

## Think-through, faster convergence (2026-12-30)

1. **Who else uses this?** Only `sampler.rs` and its tests.
2. **Same logic twice?** One walk serves serial, batched and responder training.
3. **Silent wrong:** a change that speeds training but biases the answer. The tiny-game tests stay on, and variants are compared by `response_gain` and head to head.
4. **Must not change:** the uncut sampler used against the referee.
5. **Tests first:** the existing graded tests.
6. **Small first:** one draw on the full deck.

## Think-through, action values and cached menus (2026-12-30)

1. **Who else uses this?** Only `sampler.rs` tests. `strategy` shares its line walk with the new `action_values`.
2. **Same logic twice?** Cached two-choice menus come from `build_menu`.
3. **Silent wrong:** a wrong weight on the opponent's hands. Compared with plain play-outs.
4. **Must not change:** `strategy` answers; a draw in a betting spot is now refused.
5. **Tests:** `action_values_match_known_payoffs`, `cached_menus_match_built_ones`.
6. **Small first:** tiny game.

## Think-through, blueprint Play and review (2026-12-30)

1. **Who else uses this?** `badugi_ops.rs`, its golden `badugi_play`, `badugitool.js`, the Play tests. `LastRound` is also used by `badugi_solve_last_round`.
2. **Same logic twice?** Mask order (sorted vs hole order) is converted in `draw_solver.rs`; the blueprint reuses that. Shape of a table state comes from the same function `tree.rs` uses.
3. **Silent wrong:** seats swapped when the human is in the big blind; a stale cached blueprint read against a changed tree or buckets; a mask in the wrong card order. The file stores a fingerprint of tree, buckets and menus. Tests compare the bot's move with the blueprint from both seats.
4. **Must not change:** default `badugi_play_new` and its golden, `LastRound` answers, hold'em Play. The blueprint bot is opt-in.
5. **Tests first:** round trip and refusal of a mismatched file; blueprint Play from both seats; off-tree actions fall back; action values of `LastRound` mix back to `root_ev`.
6. **Small first:** a short-trained blueprint in tests.

## Think-through, tables folded to two players (2026-12-30)

1. **Who else uses this?** `Tree` is used by `sampler.rs`, `referee.rs`, `blueprint.rs`. `Shape::of` by the blueprint.
2. **Same logic twice?** Seat mapping lives in one function in `tree.rs`.
3. **Silent wrong:** dead money counted for one side only, or seats swapped. The stored payoff is half the difference of the two net results, and a test walks the tree beside the rules engine with planted cards.
4. **Must not change:** two-seat trees, node order and payoffs, so the cached blueprint still loads.
5. **Tests:** payoffs and actor order on a 6-max table folded to two; three live players refused; a known answer with dead money.
6. **Small first:** a short-stack tree.

## Think-through, sampled 3-way solver (2026-12-30)

1. **Who else uses this?** New module `multiway.rs`. It reads `Hand`, `DrawTable` and the bucket builder; the heads-up solver is untouched.
2. **Same logic twice?** Buckets and the two-choice draw menu are shared with `sampler.rs`. Showdown settlement is written once more for speed and checked against the rules engine.
3. **Silent wrong:** side pots or folded players settled wrongly; a best response that peeks at hidden cards. Tests compare settlements with the engine and check that chips sum to zero. The exact grader on a tiny game groups hidden deals by what the player sees.
4. **Must not change:** heads-up answers and the cached blueprint.
5. **Tests:** settlement against the engine; training lowers the largest best-response gain on a tiny 3-way game; a known answer.
6. **Small first:** tiny 3-way game before the full deck.

## Think-through, one list of bet words (2026-12-30)

1. **Who else uses this?** `play.rs`, `last_round.rs`, `badugi_ops.rs`.
2. **Same logic twice?** Bet words were written four times. `BetAction::word` and `BetAction::parse` are now the only copy.
3. **Silent wrong:** a word that no longer parses. A test round-trips every action; the goldens hold the API words.
4. **Must not change:** API answers and error texts.
5. **Tests:** `bet_words_round_trip`, goldens.
6. Small enough to do directly.

## Think-through, buckets split by draw count (2026-12-30)

1. **Who else uses this?** `make_buckets` serves `sampler.rs`, `blueprint.rs` and `multiway.rs`. `bet_freq` assumes bucket ids are below `buckets`.
2. **Same logic twice?** One builder, with a switch.
3. **Silent wrong:** a cached blueprint read with other buckets. The fingerprint covers the bucket of every hand.
4. **Must not change:** buckets with the switch off, so the cached blueprint loads.
5. **Tests:** split buckets never mix draw counts and stay in range.
6. **Small first:** head to head on one and three draws before adopting.

## Think-through, grading the blueprint's last round (2026-12-30)

1. **Who else uses this?** `LastRound` gains a way to load an outside strategy; training is untouched.
2. **Same logic twice?** Grading reuses `LastRound::exploitability`.
3. **Silent wrong:** actions or seats mapped crosswise. The loader matches actions by name, and a test loads a solved strategy back and gets the same exploitability.
4. **Must not change:** solves that load nothing.
5. **Tests:** `a_loaded_strategy_grades_the_same`.
6. **Small first:** 40 hands.

## Think-through, longer match on fewer hands (2026-12-30)

1. **Who else uses this?** Test-only path in `play.rs`; `DrawTable` gains a leaf for a subset of hands.
2. **Same logic twice?** The subset leaf uses the same scores and slope.
3. **Silent wrong:** a strategy read for the wrong hand. The dealt hands stand for their own suit class, and a test checks the bot's strategy comes back for them.
4. **Must not change:** normal Play.
5. **Tests:** `reduced_solves_play_out`.
6. Small first: a few hands.

## Think-through, 3-way threads and best-response estimate (2026-12-30)

1. **Who else uses this?** Only `multiway.rs` tests.
2. **Same logic twice?** One walk for serial, batched and responder training. The storage mirrors `sampler.rs`; sharing it would mean reworking the heads-up solver, so it stays separate for now.
3. **Silent wrong:** a responder that trains the fixed seats, or a gain measured for the wrong seat. Compared with the exact gains on the tiny game.
4. **Must not change:** serial results.
5. **Tests:** thread count does not change the result; the estimate tracks the exact gain.
6. **Small first:** tiny game.

## Think-through, WSOP burn before replacements (2026-12-30)

1. **Who else uses this?** `Hand::draw` is the rules path for Play, the public tree, and the 3-way tree. The sampler, the referee, and the 3-way solver deal their own replacements.
2. **Same logic twice?** The burn lives in the rules engine for dealt hands, and once in each chance walk that samples replacements. The draw table stays a showdown heuristic and does not deal the hand.
3. **Silent wrong:** replacements dealt before the other player has drawn, or a pat round that leaves the stub unchanged. Tests check the stub before and after the round, and that a burned card is not dealt.
4. **Must not change:** reshuffle, current-draw discards staying out, and the last-card rule. Burns stay out of the reshuffle.
5. **Tests first:** a pat round burns one card; replacements wait until both players have drawn.
6. **Small first:** heads-up rules, then the chance walks.

## Think-through, pricing the other cuts on three draws (2026-12-30)

1. **Who else uses this?** Only an ignored test in `sampler.rs`. Play and the cached blueprint keep `SamplerSpec::full_hand`.
2. **Same logic twice?** The head-to-head uses `Sampler::versus`, the same path as `split_cost`. Each variant changes one field of the full-hand spec.
3. **Silent wrong:** a wider draw menu whose tree the match cannot follow. Draw children are indexed by card count, so a count the other tree can reach is still a child. A variant that cannot grow its tree, or that passes `max_rows`, is reported as not fitting.
4. **Must not change:** the full-hand defaults, the Play blueprint, and the burn rule.
5. **Tests:** the measurement is ignored. A short fit run prints rows and nodes before the 6 M head-to-head.
6. **Small first:** a few thousand iterations of each variant on three draws.

## Think-through, adopting split buckets (2026-12-30)

1. **Who else uses this?** `SamplerSpec::full_hand` trains the Play blueprint and the sampler tests. `multiway.rs` still builds unsplit buckets.
2. **Same logic twice?** One builder. The full-hand spec is the only switch that turns split on.
3. **Silent wrong:** Play reading the old unsplit blueprint. The fingerprint covers every hand's bucket, and the file name carries a new version, so the old file is refused and trained again.
4. **Must not change:** unsplit buckets when the switch is off; the cached unsplit file stays on disk under the old name.
5. **Tests:** existing split test; a saved blueprint still round-trips; the old file is refused.
6. **Small first:** head to head already measured on one and three draws.

## Think-through, training every hand at once (2026-12-31)

`vector.rs`: each walk carries both players' whole ranges over hand buckets (the live cards, and how many cards the hand would draw) instead of one dealt pair.

1. **Who else uses this?** It fills the same [`Sampler`] table, so `versus`, `response_gain`, the blueprint file and Play read it unchanged. Nothing trains with it until it wins a match.
2. **Same logic twice?** Tree, payoffs, menus and regret matching are the sampler's. New: the chance that two buckets can be held together, and what a bucket becomes after a draw. Both are counted from the 270,725 hands, never typed.
3. **Silent wrong:** card removal is averaged within a bucket and applied once, at the end of the hand; a sampled line weighted wrongly; a bucket written to another bucket's row. Tests: pair chances and draw results against direct counting, zero-sum values, and a known spot. The judge is a match on real cards, where nothing is averaged.
4. **Must not change:** the dealt-pair sampler, its bucket numbers, and the cached blueprint.
5. **Tests first:** the counts, before the first training run.
6. **Small first:** one draw left, then three draws, head to head at the same training time.

## Think-through, fixes from the independent review (2026-12-31)

A reader that did not write the code (commit cc49de312) found these; each has a test in `hand.rs`, `play.rs` or `deck.rs` unless noted.

1. **Who else uses this?** `Hand` is read by Play, the trees and the 3-way solver. The review is read by `badugi_play_review` and the page.
2. **Same logic twice?** Reopening lives only in `hand.rs`; `last_round.rs` has its own heads-up tree, where it cannot happen.
3. **Silent wrong:** a large mistake called good because an untrained strategy takes it a third of the time; 200-chip values shown for a 15-chip stack; a raise allowed after an all-in of less than half a bet; a bot hand holding a card the human threw.
4. **Must not change:** heads-up rules, cached blueprints.
5. **Left open:** whether the 3% kept on hands the model rules out inflates review values after a rare action (not settled). Recovery after a fault while training is not tested.
6. Every hand of Play now starts with 200 chips each, the only stacks the blueprint knows.

## Think-through, whole ranges for two to six players (2027-01-01)

1. **Who else uses this?** `table.rs` is new and nothing trains with it but `train_table`; Study reads its files through `library.rs`. `hand_buckets.rs` was cut out of `ranges.rs`, which still trains heads-up with it; reading a strategy needs only `bucket_of`, so opening one no longer builds the trainer's tables.
2. **Same logic twice?** `ranges.rs` and `table.rs` are one method with and without a stored tree. The heads-up one is twice as fast and its long training is under way, so both stay for now; with two players they must play alike (`two_players_play_like_the_heads_up_trainer`: after 6,000 passes of the one-draw game 0.03 ± 0.03 chips a hand apart). If `table.rs` catches up in speed, `ranges.rs` goes. Pots and bets come from the rules engine in both.
3. **Silent mistakes:** a pot split wrongly (checked against counting hand by hand, with a side pot, a folded player's chips, two- and three-way ties), lines merged that differ (the legal bets are part of a `View`), a guess filed under the wrong player (guesses go by place in the view), a strategy read for another game (fingerprint of stacks, draws, caps and grouping).
4. **What could change that should not?** Heads-up training, bit for bit: `a_stopped_training_goes_on_as_if_it_never_had` and the running training's files, which still open.
5. **Which test fails if a place is forgotten?** `pots_are_split_as_the_rules_split_them`, `the_answer_does_not_depend_on_threads`, `a_stopped_table_training_goes_on_as_if_it_never_had`, `a_grouped_table_knows_who_is_in_a_pot_for_two`.
6. **Small first:** one-draw games. Three players, one draw: what a responder wins fell from 5.5 to 2.0 chips a hand between 500 and 2,000 passes, still falling. With pots in steps of 50% it was 1.7, and such a player won 0.1 to 0.5 chips a hand more than one who sees exact pots after equal time. Decisions of a whole deep hand: 146,000 for three players, 66,000 grouped for four, 71,000 for five, 137,000 for six.

Not promised: with three or more players no method has to reach an equilibrium. What a responder wins is the measure, and it is a lower bound inside the same grouping.

## Think-through, more digits in the strategy sums (2027-01-01)

1. **Who else uses this?** `Row::sums` is written by `add`, read by `strategy` and the training files. Strategy files do not change. A training takes 45% more room on disk and about 3.5 GB more memory at 6-max.
2. **Same logic twice?** `ranges.rs` has `f32` sums too; its trainings ended far below the passes where it matters.
3. **Silent mistakes:** past some ten million passes an `f32` sum is so large that one more pass is rounded away, and the average strategy stands still without a word. `late_passes_still_count` fails with `f32`.
4. **What could change that should not?** Trainings under way: files with short sums (`THBDTT05`) are read and go on with the same regrets and guesses (`a_training_with_shorter_sums_goes_on`). A real 2-max training of 109,660 passes, gone on with by both programs for 1,600 more, plays alike within 0.002 chips a hand.
5. **Regrets stay `f32`:** where a choice is close they swing around 0 and stay small beside what a pass adds.

## Think-through, how much early passes count (2027-01-02)

1. **Who else uses this?** `trainer::add` writes the sums of every table training and of the responders of `grade_table`. Strategy files are shares and do not change. The live solver between two players (`duel::fade`) has weights of its own.
2. **What was tried:** the same training averaged by `t`, `t^2` and `t^4`, so that only the average differs. Beside each other at a table the more forgetful win: `t^4` takes 0.36 chips a hand from `t` at 2-max with 12 big blinds after 20,000 passes, 0.35 to 0.46 at 3-max with 10 after 50,000. But a perfect opponent wins more from them, on the same lines, in % of the pot:

| 3-max, 10bb, 50,000 passes | `t` | `t^2` | `t^4` |
|---|---|---|---|
| draw 1 alone | 2.88 | 3.10 | 3.78 |
| draw 2 alone | 3.81 | 4.46 | 5.93 |
| draw 3 | 3.70 | 4.01 | 4.49 |

   After millions of passes (3-max, 6bb; 2,365,160 by `t`, 4,117,840 by `t^4` from there on): draw 1 1.09 against 1.40, draw 2 1.20 against 1.44, draw 3 2.01 against 2.12. So passes count `t`. Regrets by `t^1.5` or `t^2` were no better than by `t`.
3. **A lesson:** who wins a match is not who is harder to beat. Averages are compared by what a perfect opponent wins from them, on the same lines (`grade_spots … LINES_OF`).
4. **Silent mistakes:** a training gone on with that was averaged otherwise: its sums by `t^4` would outweigh every later pass for good, or by `t` be nothing beside later ones. Files now say how they were averaged; those before (`THBDTT06`) give it away by how much their first decision weighs, and sums are scaled to what so many passes weigh now (`a_training_averaged_otherwise_goes_on`).

## Think-through, one solver for larger tables, in parts (2027-01-01)

1. **Who else uses this?** `multiway.rs` (three players, by dealing) was used by its own tests alone; `table` plays any number of players, was checked against counting by hand and by two reviews, and is what is trained. It is gone, and with it the exact best response on tiny three-player decks: what a responder wins (`grade_table`) is the measure on the full deck.
2. **`table.rs` is a folder** by what its parts know: a view knows nothing of training, a strategy nothing of trainers. `BlueprintError` was the error of every kept file and is `StoreError`.
3. **What could change that should not?** The bytes of files and views: `a_file_says_what_it_is_of`, `views_are_made_as_they_always_were` and the strategies of trainings under way, which still open.
4. **A strategy stays in its file** in Study (`open_filed`): it is checked whole once, then read a decision at a time. Trainers and matches hold it in memory (`open`).

## Think-through, the strip of actions in Study (2027-01-01)

1. **Who else uses this?** The strip's cards were inside `simscreen.js`; the 2-way, 3-way, preflop and Library pages draw them through it. They are in `strip.js` now and Badugi uses the same ones, so there is no second strip.
2. **Same logic twice?** `line()` walks a line once and keeps its decisions; `spot()` is its end. Both strategies, the heads-up one and the tables', answer in the same shape.
3. **Silent mistakes:** a mix beside the wrong action (choices are reordered for the eye, `badugi_model.mjs` checks each keeps its number), a seat or a pot of the decision after instead of before (`a_line_keeps_its_steps`), a stack shown at a table where stacks mean nothing (`never_all_in`, null in the answer).
4. **What could change that should not?** The Hold'em strip: its model tests, and a river walked in the browser before and after.

## Think-through, draw 3 solved exactly in Study (2027-01-01)

1. **Who else uses this?** `last_round.rs` solves the round as it does for Play; `draw_three.rs` only brings it the two ranges, pot, stacks and cap of a trained line. Nothing that trains or is filed changes.
2. **Same logic twice?** The line is walked by `TableStrategy::walk` in both answers, and a decision has one shape (`Step`, `Spot`), so the page and the strip do not know which they draw.
3. **Silent mistakes:** ranges handed to the wrong player, or a cap other than the trained one (`a_solved_round_goes_on_from_the_trained_line`); calling the whole line exact when its ranges come from training (the page says so); an exact answer shown beside a trained mix on the strip (`badugi_model.mjs`).
4. **How good is the trained play there?** Small blind raises and bets each round, big blind calls, one card each time: a perfect opponent wins 1.3% of the pot from the 3-max strategy of 99,720 passes, 2.6% from the 6-max one of 15,180. On a line hardly ever taken (raise, then check every round) it was 38%: training knows little where nobody goes. Solving is done to 0.2% of the pot, in 12 s on four busy cores.

## Think-through, what more training can and cannot mend (2027-01-01)

`grade_spots` measures the play after draw 3 on many lines: what a perfect opponent wins, as a share of the pot, the ranges being given.

| Strategy | Passes | As it is played |
|---|---|---|
| 2-max | 12,000 | 3.25% |
| 2-max | 223,240 | 3.07% |
| 3-max | 181,920 | 3.99% |
| 5-max | 923,920 | 3.28% |
| 6-max | 15,180 | 3.66% |
| 6-max | 829,900 | 3.08% |

1. **It stops near 3%.** A view remembers the latest draw, the pot and who bet last in the round before; the ranges depend on every draw and bet. More passes do not mend that. Over the whole hand they do help: 829,900 passes win 0.2 to 3.5 chips a hand among 15,180 at 6-max.
2. **Sending opponents down rare ways more often,** each visit counting for less, did not help (4.5% and 4.2% with 5% and 20% of the visits, after 12,000 passes). It is not kept.
3. **One more draw remembered** (`Detail::earlier_draws`) makes 2-max 13 times as large and 3-max three times. In a game of two bets a round it gave 3.3% against 3.8% after 12,000 passes: little, and within the noise. No kept table uses it.
4. **So rounds are solved again from the spot,** with both ranges as the line made them: to 0.2% of the pot after draw 3, or what the page asks for. Earlier rounds are next.
5. **By street:** `grade_table … "draw 2"` trains a responder who plays the strategy itself before that round (`a_responder_starts_where_it_is_told`).

## Think-through, the rest of a hand solved from draw 2 (2027-01-01)

1. **Who else uses this?** `table/rest.rs` walks with the trainer's own pieces (`settle`, `Ranges::with`, `policy`, a `View` and its row), so the rules of a pot, a draw and card removal stay in one place. Trainings and their files do not change. `SolvedRounds` and `DrawThree` answer with the same `Line` as a trained strategy.
2. **Same logic twice?** Three walks: `trainer.rs` samples and keeps guesses, `rest.rs` plays every line to grade any strategy, `duel.rs` solves for two players on a tree laid out once. They share the rules engine, `side_pots`, the draws of `BadugiHandBuckets` and its `settle`, which the heads-up trainer uses too. `rest.rs` stays apart from `duel.rs` on purpose: it checks it.
3. **Silent mistakes:** two lines of the rest sharing a view (between two players the last bettor and the exact pot tell all the betting of a round, one earlier draw is remembered); a wrong price of a strategy. The price is counted by independent code: from draw 3, hand by hand in `last_round.rs` and by buckets in `rest.rs`, 1.56% and 1.54% of the pot on one line; from draw 2, by `duel.rs` and `rest.rs`, 0.636% and 0.637%. Tests hold both together.
4. **How good, how soon?** Four cores, a 2-max line from draw 2: 3.6% of the pot after 20 passes (2 s), 0.64% after 50 (5.5 s), 0.17% after 100 (11 s), 0.06% after 200. The trained play gives up 7.9% there. Linear weights with both players learning at once needed 200 passes for 2.3%.
5. **Not solved:** the ranges that get to draw 2, pots for more than two, draw 1 (a pass is some 150 times as long).

What the trained play gives up, 200 lines each (`grade_spots`), as it is played and on rarer lines (the middle one):

| Strategy | From | As it is played | 1 in 10,000 | 1 in a million | 1 in a billion |
|---|---|---|---|---|---|
| 2-max, 279,200 passes | draw 3 | 3.35% | 3.4% | 3.4% | 3.3% |
| 4-max, 2,687,400 passes (120 lines) | draw 3 | 4.04% | 2.3% | 3.4% | 6.8% |
| 3-max, 240,920 passes | draw 3 | 4.13% | 3.1% | 3.4% | 3.4% |
| 2-max, 279,200 passes | draw 2 | 8.05% | 9.3% | 13.3% | 27.8% |
| 4-max, 2,687,400 passes (120 lines) | draw 2 | 7.31% | 6.4% | 19.7% | 30.4% |
| 3-max, 240,920 passes | draw 2 | 9.35% | 9.1% | 13.5% | 30.0% |

One round alone, the rest played as trained (120 lines each):

| Strategy | Draw 2 | Draw 3 |
|---|---|---|
| 2-max, 279,200 passes | 4.1% | 3.0% |
| 3-max, 240,920 passes | 4.2% | 4.1% |
| 4-max, 2,687,400 passes | 3.7% | 4.0% |
| 6-max, 1,000,740 passes | 4.5% | 4.5% |

## Think-through, lessons for a net that values draw 2 (2027-01-01)

1. **Why?** Draw 1 alone gives up 1.1% of the pot as it is played at 2-max and 3-max and 2.0% at 6-max (12 lines each), and up to 20% on rare lines. Solved like draw 2 it has some 150 times the lines: minutes and 8 GB a spot. With the worth of every draw 2 spot at hand it is as small as draw 3.
2. **Who else uses this?** Nobody yet. `duel::worth` is the solver of draw 2 that gives values in place of a strategy.
3. **Silent mistakes:** values of the wrong player (the first to act comes first in both halves), or that do not add up (`a_lesson_shares_out_the_pot`); a net shown ranges no lesson had (so lessons start from good and blind lines alike and go on by made-up rules); hands grouped otherwise than where the net is used (`buckets_print` is kept with the lessons).
4. **Small first:** 56 lessons on four cores in 65 s, each solved to 0.5% of the pot.
5. **Only for deep stacks,** where nobody can be all in: a stack that runs out would be one more number to learn.

## Think-through, draw 2 on a graphics card (2027-01-01)

1. **Why?** A net needs tens of thousands of lessons, and Study on a Mac should not wait. `scripts/badugi/draw_two_gpu.py` is one PyTorch program for CUDA and Metal; the lessons and the net are made with it.
2. **Same logic twice?** It is `duel.rs` with all lines side by side, so the method is written twice, in two languages. The tables come from this crate (`lessons::tables`) and not from a second count, and `draw_two_lessons` alone makes up spots. `check` solves the program's own lessons again.
3. **Silent mistakes:** both went wrong alike, and an independent review found it: a bucket its player does not hold had no average strategy, played every choice alike and was recorded up to 0.8 pots too low, a third of all numbers. Every check had weighed by the range. Every bucket is now held a billionth of the time (`TRACE`), `buckets_nobody_holds_are_played_well_too` looks at each bucket, and so does `check`: after 100 passes values are 0.10% of the pot from the program's where held and 0.22% over all buckets (12 lessons, M3 Pro). The review also dealt four million hands of real cards by this strategy and met its values within 0.1% of the pot.
   A file of lessons now has one source, its settings beside it, and is never added to by another; a run stops at the first wrong or torn lesson; the made-up ranges hold more pat hands, a quarter of the lessons being the trained strategy's own play up to draw 2.
4. **Speed, spots solved to some 0.4% of the pot (60 passes):** an RTX 4090 41,000 an hour ($0.89), an M3 Pro beside a training some 2,400, four cores some 3,000. Four fifths of the card's time go to small steps between the products, so a native kernel that joins them has most to win; `torch.compile` made it slower, 16-bit products were not tried.

## Think-through, other stacks in Study (2027-01-02)

1. **Who else uses this?** `library::Table` (players and big blinds each) is the key of everything read or solved and kept, in place of the number of players, so an answer of one depth cannot be shown at another. `badugi_study` is the only caller. The old names stay: `3max.bin` is the usual stack, `2max-12bb.bin` another.
2. **Silent mistakes:** a file under the wrong name, which its own description refuses (it holds the stacks); a depth answered by its neighbour, so `played_like` gives another file only where nobody can be all in (above 24 big blinds with four bets a round, above 48 at 2-max), and says which stacks there are otherwise.
3. **Checked:** random lines at 5, 8, 12, 20 and 60 big blinds, 2,420 decisions, 388 with someone all in, 43 solved on from where they stood: no error, every mix adds up.
4. **Not yet:** stacks that differ below that limit. Rules, side pots, views and trainer take a stack for each seat; `Table`, the file names and `train_table` take one for all.

## Think-through, Play at a table (2027-01-02)

1. **Who else uses this?** `theta-play/src/badugi/table.rs` is a sitting of its own beside the heads-up one, and `sessions::Game` is either; the operations and the page ask both the same. `PlayView` has lists by seat in place of pairs. `play` here now starts from any point of a hand, not the deal alone.
2. **Same logic twice?** The bots, the responders' matches and the played-out review take their turns by one pair, `choice_of` and `passive`. A decision is judged in one place (`review::judge`).
3. **Silent mistakes:** hands dealt to the others that the line rules out (they come from the ranges the walk leaves), or that hold a card of ours, of each other's or one we threw (`Hand::redealt`); cards drawn twice by who has drawn this round already; a human who did what the strategy never does (nobody asks for that seat's range: `walk_with`); luck taken for skill, so each choice is played out with the same cards and the error is of the gap. `played_out_and_counted_to_the_end_agree` holds it to the exact count.
4. **Seats:** the button keeps its chair and the human moves on, as the strategy is read by seat.
5. **Limits:** the others are dealt together from their ranges, and a deal in which two hold the same card is dealt anew as a whole, as ranges are only right that way. With six hands out that is 284 deals of 285. Where the strategy has nothing to say, a decision is not judged.

## Think-through, EVs of a typed hand with any number of players (2027-01-02)

1. **Who uses it:** `badugi_study` with `hand`, and the field "Your hand" of Badugi study where the chart has no EVs. It is `TableStrategy::tried`, which Play's review uses already.
2. **Silent mistakes:** a wrong share of the cards between three hands, or a walk that gives a wrong range, would shift every EV a little and look fine. So whole hands are dealt from a full deck and played, those along the line kept, and what they win is held against what is said of the same hands, with three and four players, deep and short, before and after a draw (`what_is_said_of_many_players_is_what_dealt_hands_win`). Choice by choice, in chips (a large run, 200,000 deals, after 300 passes):

| Table | Decision | Choice | Dealt hands | Said | Off by luck |
|---|---|---|---|---|---|
| 3-max, 40bb | first | call, raise | -7.69, -7.46 | -7.64, -7.43 | 0.43, 0.46 |
| | raise, call, call: draw 1 | pat, draw | 15.40, 28.58 | 15.51, 28.12 | 0.53, 0.45 |
| | after draw 1 | check, bet | 12.15, 20.92 | 12.24, 21.28 | 0.56, 0.69 |
| 3-max, 6bb | first | call, raise | -10.19, -6.70 | -10.27, -6.42 | 0.33, 0.38 |
| | raise, call, call: draw 1 | pat, draw | 17.34, 23.71 | 17.70, 23.98 | 0.43, 0.37 |
| | after draw 1 | check, bet | 19.56, 22.62 | 20.54, 23.07 | 0.52, 0.59 |
| 4-max, 40bb | first | call, raise | -11.91, -11.26 | -11.62, -11.06 | 0.43, 0.44 |
| | raise and three calls: draw 1 | pat, draw | 16.25, 31.05 | 16.40, 30.90 | 0.41, 0.37 |
| | after draw 1 | check, bet | 19.61, 27.44 | 20.46, 28.34 | 0.86, 1.10 |

   After a draw what is said lies above in all six, by 0.6 chips on average, each within what luck allows. Probably because what the others threw is back in the deck here, so that they draw a little worse than they do (left out, below); not shown yet.
3. **A lesson on the way:** the first two runs of that test were 2 to 4 errors apart, and the test was at fault. It met every hand with the same 250 deals, so its errors were larger than it said, and it shuffled and played by the same small seeds.
4. **Cards thrown** before are typed beside the hand (`thrown`): nobody else holds or draws them. The solve between two players does not know them, and the page says so. **Left out:** the cards the others threw, and folded hands are held against each hand by itself.

## Think-through, what every choice wins (2027-01-02)

1. **Who else uses this?** `Row::values` is empty unless asked for, so every reader of a line sees what it saw. `rest.rs` counts them with the walk that grades a strategy (`loss`), `last_round.rs` with the one Play's review asks (`action_values`, now a column of `values_at`).
2. **Same logic twice?** Two engines on purpose: to the end by buckets, and after draw 3 hand by hand. `choices_are_worth_the_same_by_bucket_and_by_hand` holds them to each other on one strategy.
3. **Silent mistakes:** values counted from the deal, from the round or from here (all are from here: folding is 0); a number for a draw the hand does not make (None); what follows draw 1 where a net solved draw 1 alone (the strategy holds nothing after it and would be played at random: no values); a stopped walk, whose numbers mean nothing (an error).
4. **Limits:** two players, after the first draw. Before it the walk to the end takes minutes, with three players longer.

## Think-through, a live solve that can be stopped (2027-01-02)

1. **Who else uses this?** Every solve between two players: `duel::solved`, `DrawOne::solve`, `DrawThree` ask `stop::go_on` between two passes and say how far they are (`stop::so_far`). The trainers and examples run under no control, so nothing changes for them.
2. **What was wrong:** one lock for all rests, held during a solve: who moved on waited for an answer nobody wanted, and so did every other user of a server. Now each rest has its own (`library::Slot`), and who waits for it can leave. Tables, nets and rests are kept in `theta_runtime::registry`, with limits.
3. **Silent mistakes:** a half solved rest kept as a finished one (nothing is kept when a solve leaves off); a coarse answer given to who asked for a finer one; the last answer shown for the wrong decision (the page drops what it did not ask for last); a damaged `2max.bin` passed over for the small strategy trained on the spot, or a damaged net for none: both are named now.
4. **Tests:** `who_waits_for_a_rest_can_leave_and_other_rests_are_not_held_up`, `a_damaged_file_is_named_once_and_read_again_when_it_is_another`, `a_solve_told_to_stop_leaves_off`.

## Think-through, draw 1 in Study (2027-01-01)

1. **Who else uses this?** `library::exact` is the one door, for `badugi_study`. `rounds.rs` (was `draw_two.rs`) holds what two solvers share: a solved part, how it was reached, and how a line is told through it. Draw 2 and draw 3 take the ranges of whatever was solved before them, and the trained ones where nothing was.
2. **What changes for who has no net?** Nothing: `can_solve` offers draw 1 only where `draw2.net` is found and fits the table's hand buckets.
3. **Silent mistakes:** a net's word taken for a count, so `exact_by_net` goes with it to the app, which says so; a net asked about a game it has no lessons of, such as 2-max with eight bets a round, which `Net::open_for`, the one way to open it, refuses; ranges of draw 2 from the training though draw 1 was solved (`draw_two_goes_on_from_draw_one`).
4. **Time:** about a minute for 200 passes on four cores of a cloud machine, some seconds more for draw 2 after it. Solved rounds are kept, two of each.

## Think-through, lessons from the net's own questions (2027-01-01)

1. **Why?** With the average ranges, draw 1 in the net's own eyes is solved to 0.1 to 1.0% of the pot, and really to 0.2 to 2.4% (11 lines of 3-max): what is left is the net's, 0.2 to 0.85% off about the spots it is asked. Its lessons were 0.41% off on ranges like those it learned from. So the spots come from solving draw 1 with the net (`lessons::Asker`, NET of `draw_two_lessons`), solved without it.
2. **Who else uses this?** `DrawOne::solve` is `watched` with nobody watching. The files have the same form, and `asked_by_a_net` in the .json says which sort it is.
3. **Silent mistakes:** spots of the first passes, which nobody asks about later, would crowd out the rest (a spot is of pass 6 to 59, rather late than early); common lines bring the same draw 1 again and again (half the time both bring other ranges to it, and no spot is kept twice); the net never rates its own answers, as the card solves each spot without it.
4. **How we would know:** the grade on the same lines with a net taught both sorts, against the one taught made-up spots.

## Think-through, draw 1 with a net (2027-01-01)

1. **Who else uses this?** `table/duel.rs` can now stop after a round (`laid_until`); everyone else lays out to the end as before. `net.rs` is the one place that reads and runs a net, `table/draw_one.rs` solves with it, `draw_one.rs` and the example `grade_draw_one` say how good that is.
2. **Same logic twice?** The net is written in Python, where it is trained, and here. Each file brings a spot with its answer, and a reader that does not find it again refuses the file. Ranges, pots and values of a spot are put in the net's terms in one place (`Place::asked`, `Place::answer`), for lessons and for questions.
3. **Silent mistakes:** players swapped between the tree and the net (both put the first to act first, and a start in the middle of the round is refused); a net wrong about what follows, which the solver cannot see, as it reckons its own loss by the net too. So `Grader` solves all 144 spots that follow without the net and counts the loss by those.
4. **The net:** the first had a number of its own for every bucket and learned 4,600 lessons to 1.17% of the pot for hands held. One small net that answers for every bucket, told how it stands and turned by a second net that sees the spot, came to 0.71% with the same lessons, 0.54% with 9,000 and 0.41% with 35,000 in eight minutes each, still falling.
5. **Which ranges the net is asked about** decides more than the net. Asked for the play of each pass, which goes all one way and then the other, the solve stopped at 1.2% of the pot in its own eyes however long it ran. Asked for the average play so far it goes on falling (one 3-max line, 25 to 800 passes: 3.8, 0.85, 0.35, 0.30, 0.19, 0.12) and a perfect opponent really wins 0.29% there in place of 1.37%. Keeping an answer for several passes fails at once (3 to 30%), as both then run after values that no longer hold; one answer a pass for both players in place of two is no cheaper for the same result.
6. **Where it is used:** only on lines that come up less than 1 in 100 times (`library::RARE`); training plays the others better than the net's error allows (the grades are in `results/badugi_draw_two_card_2027-01-01`). Draw 2 is solved from the trained ranges there.
7. **Limits:** two deep players. A perfect opponent's gain after draw 2 is left out of the grade: those spots are themselves some 0.06% from solved.

## Think-through, the card's solver in this program (2027-01-01)

1. **Why?** In PyTorch four fifths of a card's time go to small steps between products. `table/card.rs` does a whole round of betting in one thread for each bucket, and a showdown row by row as the processor does. It is CubeCL: one source for CUDA, Vulkan and Metal.
2. **Same logic twice?** The rules, lines and payoffs are read off the trees of `duel.rs`, the fading is one function, and lessons take either solver (`lessons::Question`). The walk itself is written twice, and a test holds both together, bucket by bucket (`card_gaps`), before rounding grows. Grown rounding is no mistake: a processor given its ranges changed by a millionth ends somewhere else too, and a lesson is no surer than that. Two spots, three such solves each, in % of the pot:

   | Passes | Apart, hands held | Apart, worst bucket | A perfect opponent wins |
   |---|---|---|---|
   | 50 | 0.08 to 0.36 | 2.2 | 1.1 to 1.3 |
   | 100 | 0.04 to 0.29 | 1.7 | 0.38 to 0.45 |
   | 200 | 0.02 to 0.11 | 0.70 | 0.12 to 0.14 |
   | 400 | 0.01 to 0.05 | 0.53 | 0.04 to 0.06 |
   | 800 | 0.00 to 0.03 | 0.20 | 0.02 |

3. **Found on the way:** the processor leaves out ways the other's whole range never takes, and what is known there does not fade. The card walks them all. Both settle equally well (after 40 passes 0.41 and 0.42, 0.56 and 0.52 chips from perfect). `Duel::skips` turns it off to compare.
4. **Lessons come once each.** A review found one in ten repeated, as common lines were made up again and again.
5. **Silent mistake a second review found before any lesson was made:** players were numbered by seat, and the card took who acts first from the first spot of a batch. With the button in, the higher seat acts first; with it out, the lower. Such a batch was solved as another game, and the share a perfect opponent wins looked fine, as it was counted in that game too. Both tests were of two players, who always sit alike. Now `duel.rs` numbers the players by who acts first, so all spots have one tree, `Batch::new` refuses one that goes another way, the tests mix seats, and `draw_two_lessons ... check` holds a card to the processor on spots as they are made.
6. **And a third, found by that check on an RTX 4090 before any lesson:** some spots were up to 22% of the pot off. The card added a regret to what the choice is worth and then took off what the strategy is worth, so a regret of 1e-10 in a way all but never taken was lost beside 0.01, and a hand with one choice left played all alike. The gain is now one number before it is added (`card::learn`). The tests' ranges were too even to show it; one spot is now between two of sharp ranges, and fails with the old sum (1.7% of the pot after 20 passes).

## Think-through, no code twice (2027-01-01)

1. **Who else uses this?** Both whole-range trainers, the solver and the grader of a rest, the card, lessons, Study and Play. Trainings on disk go on, and the card makes lessons meanwhile, so no number may move.
2. **Same logic twice?** Some 26 places. The sums over rows of buckets are now in `bucket_rows`, threads in `side_by_side`, a trained player's own draw in `BadugiHandBuckets::own_draw` (both trainers), the cards of a dealt pair in `Game::fresh`, a file's sum in `checkpoint`, the card's repeated lines in small `#[cube]` functions. `rest.rs` and `duel.rs` still walk apart, as one checks the other; they share what a decision is worth once its choices are known.
3. **Silent mistakes:** a sum in another order, a random number more or less, a byte of a file. Held before and after, bit for bit: trainings of 2, 3 and 6 players, responders and the older trainers (the bytes of their files), 12 lessons, three rests graded, draw 2 and draw 3 solved in Study's way, and what the card knows after 4, 8 and 12 passes.
4. **Speed:** the trainers and the solver take as long as before with one codegen unit, as releases are built. With four, whether the compiler joined the innermost loops was luck, and a showdown took up to five times as long. They now count where they zipped, and sum in an array of their own.

## Plan, once the first version stands (decided by the owner, 2027-01-02)

1. Grade the first version: 3-max, 6-max and heads-up, common and rare lines apart, more than two players too. These grades are what every later model has to beat.
2. Lessons everywhere: a broad set over all tables, stacks and lines.
3. Lessons where it is weak: rare lines, the worst graded, and the spots people look up (kept on their computer, with the table's version and the target reached), many of each kind.
4. Train on both together, neither left out.
5. A new model takes the old one's place only if it is better on spots neither has seen, on the chosen kinds, and no worse on the ordinary ones. Otherwise the old one stays. Every version is kept.
6. Later, not now: more stacks trained (8 and 12 first), and one in between tried without training, from the nearest table's ranges and a live solve with the real stack, held against a trained one that was hidden from it.

### Ideas for cards that are gone (asked for by the owner, 2027-01-02; none decided)

Counted today: cards in two hands at once, folded ranges (each against each hand by itself), and cards thrown by the typed hand. Not counted: what the others threw, and what one threw oneself in the strategy.
1. Measure first: a few thousand spots, how often the thrown cards change the best choice and what that is worth.
2. Cards thrown in the live solve: draw 3 hand by hand for the two ranges and the cards the typed hand threw.
3. What the others threw, from their ranges: who draws two rarely throws an ace, so the deck is the poorer or richer for it.
4. In training, how many low cards one has seen (few, some, many) beside the hand bucket: up to three times the table.
5. All folded hands at once in place of each by itself, as the bunching of hold'em does.
