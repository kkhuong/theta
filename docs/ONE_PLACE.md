# One place for each job

Look here before you write a helper, a reader, a formula, a constant or a walk, then search main and the open branches for the job under other names
(`git grep`). Something nearly fits: change that one. You make a new one that others may need: add its line. `scripts/check-copies.mjs` (check-arch group
15) finds copied code; it cannot see the same job written differently. That is what this page is for. It also checks that every place named here exists.

A line: the job, then `file: names` (`theta-x/src/..` is in crates/, `js/..` is the app's, crates/theta-server/web/app/js/), then what to know. "Also in":
a second place that should go, in `docs/design/doubles_2027-01.md`; don't copy it, don't add a third.

## Amounts and numbers
- an amount of chips, counted exactly; whole or not: `theta-runtime/src/amount.rs: Amount, Step, is_whole, steps, CHIPS_APART`; big blinds as text: `theta-runtime/src/amount.rs: big_blinds_text`
- the parts a chip is counted in for a hand: `theta-preflop/src/grain.rs: Grain`; by its amounts: `theta-study/src/equity.rs: grain_of, rounding_warnings`
- reading amounts a person typed, app: `js/payouts.js: numbersIn` (a list); `js/tourney.js: chipsOf, parseBlinds` ("2.5K", "100/200(200)"). Also in: tourney.js parseStacks, importer.js, bubble.js, icm.js
- bb or chips in the app's forms: `js/amounts.js: exact, chipsOf, shown, kept, blindOf`; in an answer: `js/answerunit.js: inView, setView, unitOf`
- writing a number, app: `js/ui.js: fmt`; of the Sims screen: `js/simsmodel.js: bb, signed, pct`; in a cell of a grid: `js/gridnumber.js: fitNumber, canvasNumber`
- chips in an action's name: `theta-postflop/src/tree.rs: fmt_chips`; big blinds in it: `theta-runtime/src/amount.rs: big_blinds_text`. Also in: theta-library sims/line.rs, theta-api simslib.rs
- rounding for an answer (none for NaN): `theta-study/src/flop_report.rs: round`. Also in: about sixty places written out
- HRC's and Java's way to write and round numbers: `theta-library/src/jfmt.rs: fixed, double_to_string`, `theta-runtime/src/jmath.rs: round`
- EV units (chips, bb, prize money): `theta-payout/src/evunits.rs: ev_units, prizes_left`, `theta-library/src/units.rs: Unit`

## Cards, boards, hands, ranges
- cards, boards and combos read and written: `theta-cards/src/cards.rs: parse_card, parse_cards, parse_board, card_name, is_card_name, board_str, combo_index, combo_cards, combo_str`
- a typed board, app: `js/boardtext.js: parseBoard`; the cards of one: `js/simsmodel.js: boardCards`; a combo's index: `js/range.js: cardIndex, comboIndex`
- the 169 classes: `theta-cards/src/hands.rs: class_name, class_index, class_of_cards, class_weight, combos`; in the order of a 13x13 grid: `theta-cards/src/combo_range.rs: grid_class_name`; app: `js/range.js: CLASS_NAMES, classOfCombo, combosOf, classMeans`
- a range from text, HRC's notation, strict: `theta-cards/src/range.rs: parse_whole`; what it did not read: `theta-cards/src/range_warn.rs: unread`; Pio's notation: `theta-cards/src/combo_range.rs: ComboRange`
- a range from text, HRC's or GTO Wizard's, as 1,326 weights: `theta-library/src/gtow.rs: range_from_text, combos_of`. Also in: nash/args.rs combo_weights, study/postflop.rs range_weights
- a range as text: `theta-cards/src/range.rs: format_range, format_combo_range`; app: `js/range.js: rangeText, comboRangeText`
- hand strength: `theta-cards/src/eval.rs: evaluate`; made hands and draws: `theta-cards/src/categories.rs: categorise`; a badugi hand read, written and ranked: `theta-cards/src/badugi.rs: parse_hand, hand_text, evaluate, showdown`; its cards shuffled by a seed, Theta's tryout and Play's deck alike: `theta-cards/src/badugi.rs: Shuffler`
- suits that are alike: `theta-cards/src/iso.rs: canonical_boards, permute_combo`; every renaming of suits that some swaps make: `theta-postflop/src/twins.rs: suit_maps`; the 1,755 flops with their counts, and sets of them: `theta-study/src/flopsets.rs: all_flops, subset`
- whether hands can be dealt together: `theta-cards/src/deal.rs: short_of_cards`
- cards of the players who folded: `theta-cards/src/bunching.rs: Bunching, BunchingMethod`; a call's `bunching`: `theta-study/src/spots/bunching.rs: build, from_seats`

## Seats, blinds, actions
- names and order of the positions: `theta-cards/src/positions.rs: Position, names, seat_names, hrc_names`; app: `js/positions.js: seatLabels, positionOf, seatOf, afterFlop`
- the chips of a hand before the flop after a path of actions: `theta-preflop/src/betting.rs: after`; the same with who acts and what he may do: `theta-preflop/src/betting.rs: replay`
- who acts first after the flop: `theta-cards/src/positions.rs: postflop_place` by the place at the table, `after_flop` by the seat's name; whether players can sit and are listed so: `Table::check_order`, `check_places`; app: `js/positions.js: afterFlop`
- blinds and ante of a postflop call: `theta-study/src/spots/blinds.rs: Blinds`; of a hand before the flop: `theta-preflop/src/betting.rs: HandSetup`
- blinds as text: `theta-play/src/session.rs: blinds_text`; app: `js/tourney.js: blindsText`. Also in: playmodel.js, usedmodel.js
- colours and order of actions, most aggressive first: `js/actions.js: decorate, ACTION_COLORS, inkOn`; in an answer: `theta-study/src/practice.rs: rank`; by the words of a report: `theta-study/src/patterns.rs: key_order`
- what an action of an answer is: `theta-study/src/spots/action.rs: Action, Taken, Node`; in the words of a report ("bets b75"): `theta-study/src/report_summary.rs: short_key, verb`; on the Sims screen: `js/simsmodel.js: postflopLabel, postflopShort`
- an action's path before the flop as text: `theta-preflop/src/betting.rs: format_path`; a path of a save: `theta-save/src/line.rs`; a typed line after the flop: `theta-postflop/src/line.rs: chips`

## Hidden for now
- features the app does not offer, and what their pages say: `js/paused.js: PAUSED_FEATURES, isPaused, pausedPageText`

## Betting, pots, payoffs
- what may be bet, which of a menu's sizes are offered, what a donk bet is, and who acts next after the flop, 2 to 9 players: `theta-postflop/src/betting_rules.rs: Turn, Offer, Limits, act, new_street, next_to_act`
- bets and raises a street by the tree's cap and a live game's limits, `allin_commit`: `theta-study/src/spots/caps.rs: wagers_a_street, allin_commit`
- the same before the flop and in HRC's trees: `theta-preflop/src/betting.rs: BettingState, Position, least_raise`; Play, two players: `theta-play/src/rules.rs: Table`
- rules of the game as switches: `theta-runtime/src/rules.rs: TDA_RAISES`
- side pots, uncalled bets, who busts whom: `theta-preflop/src/betting.rs: end_states_of`; multiway after the flop: `theta-postflop/src/multiway/payoff.rs: PayoffModel`. Also in: history/writer.rs pots
- an odd chip of a split pot: `theta-cards/src/pots.rs: chop`
- the boards an all-in before the river ends on, 3 and 4 players: `theta-postflop/src/multiway/runouts.rs: Runouts, all_in_payoff`; what one is worth: `theta-postflop/src/multiway/river.rs: price_all_in`; counted once for all rounds: `theta-postflop/src/multiway/kept.rs: KeptAllIns`; where a walk for a player ends, and whether a fold settles what they lose, 3 and 4 players: `theta-postflop/src/multiway/solver.rs: end_for`, `theta-postflop/src/multiway/payoff.rs: folds_are_settled`
- the learning walk and DCFR's update of a decision, two to four players: `theta-postflop/src/street.rs: enter, play, learn, learn_regrets, learn_sums` (solves against a trusted read walk on their own, `rnr_walk.rs`, and learn by these). A change of the rule also goes into: `variants.rs: update_k` and `walk_si`, `multiway/solver.rs: learn`, `gpu_split.rs: top_walk`, the GPU kernels; the f64 `solver.rs: cfr` checks it; what a game brings to it: `theta-postflop/src/river.rs` (two players), `theta-postflop/src/multiway/river.rs: Round` (two to four in the general solver); the update of the rules that predict or floor regrets, three and four: `theta-postflop/src/multiway/solver.rs: learn`; the measuring walk (what average strategies are worth, as played and with the best answer), two to four players: `theta-postflop/src/street/measure.rs: Measured, Worth` (apart: `rnr_walk.rs: values`, two kinds of opponent; `group_walk.rs`, many groups at once); the cards of a measured deal, two players: `theta-postflop/src/fast.rs: walked_cards, from_twins, sum_of_cards, take_out`
- rake: `theta-preflop/src/betting.rs: Rake`; of a postflop call, and never with prizes: `theta-study/src/spots/resolved.rs: rake_of`; the live games: `theta-study/src/cash.rs: require`, `js/cashgames.js: cashGame`
- ICM: `theta-payout/src/equity.rs: icm, icm_with_busted, icm_many`; a table in a field of any size: `theta-payout/src/mtt_de.rs: equities_many, equities_with_busted`
- bounties: `theta-payout/src/bounty.rs: Bounty, add_bounty_pool`; satellites: `theta-payout/src/satellite.rs: payouts`; payout ladders and a pasted lobby: `theta-payout/src/ladder.rs: standard, parse_lobby`
- bubble factor and risk premium: `theta-library/src/bubble.rs: bubble_factors`
- the `equity` argument, one vocabulary: `theta-study/src/equity.rs: EquityArgs, check_payouts, check_table`; app: `js/payouts.js: equityFields`

## Equity and values of a solve
- a showdown with 2 to 4 players, each hand's value with exact cards: `theta-postflop/src/multiway/showdown.rs: route, eval_routed`; the judge, every deal counted: the same file: `brute`; four players: `theta-postflop/src/multiway/showdown/four.rs: sweep_four` (with `theta-postflop/src/multiway/showdown/deals.rs: Deals` or, for few hands, `theta-postflop/src/multiway/showdown/few_hands.rs: FewHands`; an opponent's hands by their cards, for both: `theta-postflop/src/multiway/showdown/holdings.rs: Holdings`), `theta-postflop/src/multiway/showdown/ordered.rs: any_four`; a hand that can hardly be dealt: `theta-postflop/src/multiway/showdown/exact.rs: count_exactly`, with care `theta-postflop/src/multiway/showdown/hardly_dealt.rs: count_with_care`; whether a hand is weaker, equal or stronger, as a class: `theta-postflop/src/multiway/showdown.rs: compare`; two opponents' pairs of hands beside some cards: `theta-postflop/src/multiway/showdown/pairs.rs: Pairs`; the cards of a mask, two cards as a mask: `theta-cards/src/cards.rs: cards_in, mask_of_two`
- in a showdown: a player's hands by strength: `theta-postflop/src/multiway/showdown.rs: by_strength`; the payoff by weaker, tied, stronger: `payoff_by_class`; what counts as 0: `SNAP`, for four players `NOISE` in exact.rs
- equity before the flop: `theta-preflop/src/preflop.rs: range_matchup, class_equities`; three ranges: `theta-study/src/rangetools.rs: three_way`
- hands dealt below a decision before the flop (or on its board) and played to the end: `theta-preflop/src/mc/hands_from.rs: HandsFrom`; whole hands written down: `theta-preflop/src/mc/playout.rs: SelfPlay`
- equity realised: `theta-postflop/src/eqr.rs: eqr, eqr_pot, values`
- EV and equity of hands at a decision, 2-way: `theta-postflop/src/node_values.rs: node_hand_evs, node_equity`; multiway: `theta-postflop/src/multiway/solver.rs: node_ev`
- going through every decision of a player in a solved tree, with both players' reach and average play, and locking there: `theta-postflop/src/decisions.rs: lock_decisions, SolvedDecision, unlock_decisions`; what the locks cost: `theta-postflop/src/estimate.rs: decision_lock_bytes`
- what an action is worth to every hand against groups of the other player's hands, and the smallest groups the tree knows: `theta-postflop/src/open_decision.rs: open_decision, values, smallest_groups`
- checking a nodelock and making each hand's frequencies add up: `theta-postflop/src/locks.rs: nodelock`
- EV per action, and an action the solve never plays: `theta-study/src/spots/action.rs: Taken`, `theta-study/src/spots/lock.rs: values_of_hand, worth` to compare and grade (by the hand's best later play), `action_values` to put a hand's actions in order for a nodelock (its own EVs, the best play only where one is missing); which hands take an action set to a share of the range: `theta-study/src/spots/by_frequency.rs: give_out`, and who folds to a bet hardly ever made: `theta-study/src/spots/call_value.rs: CallValue` (the player models' fits are their own: `theta-study/src/models/postflop.rs`)
- EV per action before the flop: `theta-preflop/src/nash/view.rs: action_evs`
- a weighted mean over hands, those without a value left out: `theta-study/src/spots.rs: mean`
- a decision's strategy from its sums (negative to 0, divided by the total; even where there is none): `theta-postflop/src/fast.rs: positive_shares` (a new vector), `regret_match_into`, `average_into` (into a row, for the walks). Apart on purpose: `solver.rs: regret_match, average` of the f64 walks and the Pio session (times `1 / total`: another last bit)
- how often a range takes each action: `theta-postflop/src/settle.rs: range_frequencies, range_frequencies_by_row` (empty: no hand is there, which is not 0 %)
- a hand's strategy before the flop as it is shown, none for a hand never dealt there: `theta-preflop/src/mc/view.rs: shown, NOT_SOLVED, or_nothing`; the mean of those that
  have one, and the share without: `theta-preflop/src/mc/view.rs: mean_of_the_solved, without_strategy, share_of, share_of_classes`; in an answer: `theta-api/src/nash/unsolved.rs: Unsolved`
- a range after its hands took an action, by class: `theta-preflop/src/rare.rs: play_on`; the range at a decision: `theta-preflop/src/mc/branch.rs: reach_classes`, of many: `theta-preflop/src/rare.rs: range_at`; the share of all hands in a range: `theta-preflop/src/rare.rs: share_of_all_hands`
- a rare decision's mark (not solved yet, rare line) and its numbers: `theta-preflop/src/rare.rs: Mark, mark, SOLVED_VISITS, AIMED_DEALS, OLD_COUNTS_AS, ROUNDS`; its words: `theta-api/src/nash/detail.rs: mark_rare` (`mark_text`, `study.how`, `gain_text`, `solvable`), shown by `js/rarespots.js: markOf`; hands without a strategy, app: `js/rarespots.js: unsolvedText`; deals aimed at rare spots, one or all: which, `theta-study/src/rarespots.rs: at, all`; the deals, `theta-preflop/src/mc/aimed.rs: aim_at` (any decisions in groups, it knows nothing of rare); whether a hand may be written just now: `McSolver::is_half_learnt`; how they learn together: `theta-preflop/src/mc/together.rs: take_turn`; what a decision has learnt, kept, put back or counted for less: `theta-preflop/src/mc/learnt.rs: learnt_below, put_back, count_at_most`; what a decision could still gain, by what it learnt: `theta-preflop/src/mc/view.rs: gain`; deals in parts with a stop: `theta-preflop/src/mc/progress.rs: sample_until`
- grading a choice: `theta-study/src/postflop.rs: grade`, `js/trainer.js: grade` (twins); Play and the hand review, by another rule: `theta-grade/src/lib.rs: grade`
- a decision or an action of a hand before the flop by its name or number: `theta-api/src/nash/selection.rs: decision, action`; the rule for names and for two actions being the same: `theta-preflop/src/betting.rs: Named, is`

## Small, equal, exact enough
- small numbers of the study services (nothing to divide by, worth a sentence, a mistake): `theta-study/src/tolerances.rs: NOT_ZERO, WORTH_SAYING, LOSES`
- played at all, for a split of reasons: `theta-study/src/why/split.rs: is_learned, is_level`; a rare line before the flop: `theta-preflop/src/rare.rs: RARE, reached_text`; a bet too rare to be a range (1 %): `theta-study/src/spots/call_value.rs: BETS_AT_LEAST`, or to be nodelocked up (3 %): `theta-study/src/spots/rarely_played.rs: HARDLY_MADE`
- which accuracy a solve is held against, and whether it got there: `theta-runtime/src/gains.rs: Rule, Gains, worst_gain`; in words: `theta-study/src/accuracy.rs: not_reached`, `js/problem.js: weakerSide, stopText`, `js/stoprule.js: heldPct`
- whether the first decisions have settled: `theta-postflop/src/settle.rs: Settle`; whether the error still falls: `theta-postflop/src/convergence.rs: assess, Guard`
- what an engine cannot do, with the reason: `theta-postflop/src/support.rs: refusal, Ask`
- the update rules (DCFR, CFR+, Monte Carlo ..) by name, for any number of players: `theta-postflop/src/method.rs: CfrVariant`; which solver has which, and which are offered: `theta-postflop/src/support.rs: variants, shown, named`; the draw games' own (crates/theta-draw): the rules of one hand, its pots, the two who face each other: `theta-draw/src/rules/hand.rs: Hand, side_pots, facing`; what may be done at a decision, and the hand after it: `theta-draw/src/solve/table/spec.rs: bets, acts, after`; rows of numbers by hand bucket (a strategy of what is known, a decision's worth and regrets, a choice drawn by weight): `theta-draw/src/solve/bucket_rows.rs: normalise, played, best, regrets, learned, sample`; ranges by bucket (who meets and beats whom, a draw from either side, a trained player's own draw): `theta-draw/src/solve/hand_buckets.rs: clear, against, settle, sent, replaced, draw_choices, own_draw`; a dealt pair of hands played on: `theta-draw/src/solve/pairs.rs: fresh, step, play_from, worth_of`; work of a solver on threads, in an order that never depends on them: `theta-draw/src/solve/side_by_side.rs: numbered, each`; files of trainings and strategies, with a sum at the end: `theta-draw/src/solve/checkpoint.rs: write, Input, Sums`; a type shown by its `word`: the macro shown_by_word of `theta-draw/src/rules/hand.rs`

## Files, jobs, settings, errors
- writing a file whole, replacing, copying, names every system accepts: `theta-runtime/src/files.rs: write_whole, write_whole_with, replace, copy_whole, temporary_beside, portable_name`
- a sampling before the flop, in one part or many, on the CPU and the GPU: `theta-preflop/src/mc/stretch.rs: Stretch`
- bet sizes after the flop, any number of players: the type `theta-postflop/src/street_sizes.rs: StreetSizes`; read from a call, its schema, the players' names in it: `theta-study/src/spots/bets.rs: menus, SizeList, schema, two_players`; app: `js/betsizes.js: betsArg, formSizes, sizeText`, the settings of a tree on both pages `treeSettings`, the fields `js/betsizeform.js: betSizeFields`
- writing over a file: refused by `theta-runtime/src/files.rs: ask_before`, the app's way `js/api.js: askingToReplace`, its question `js/ui.js: askToReplace`
- that an operation was told to stop, in its answer: `theta-runtime/src/control.rs: mark_stopped, was_stopped`
- a board as a file and an answer write it: `theta-cards/src/cards.rs: board_as_written`
- a file that is read, changed and written back (a list, a queue), one at a time over all programs: `theta-runtime/src/files.rs: change, held`, `files/turn.rs: Turn`; a person's list of ranges or structures: `theta-library/src/own_file.rs: change`
- writing over a file is asked for: `theta-runtime/src/files.rs: ask_before`; which operations write one: `theta-api/src/door/files.rs: FILES`
- a temporary folder: `theta-runtime/src/tempdir.rs: TempDir`; the cache's folder, the person's home, the settings' folder: `theta-runtime/src/cache.rs: cache_dir, subdir, home, config_dir`
- the numbers in a `.theta`, of every kind of file (records, chunks, the tables of where they are), written and read: `theta-runtime/src/stored/numbers.rs: groups, Tables, put_f32s, put_u16s, put_bits, Record, records_from, read_chunks, OneChunk`; a strategy in 16 bits: `theta-postflop/src/save.rs: quantize`. 64-bit words as byte planes (the tape of an enumerated hand in enumerated.rs, the values of the next hands in next_hands.rs): `theta-runtime/src/stored/numbers.rs: planes_of_words, words_of_planes`. Also in: native.rs (its rows are HRC's, f64)
- a solve's `.theta`: `theta-postflop/src/save.rs`, `theta-postflop/src/multiway/save.rs`, `theta-save/src/native.rs`; its words: `theta-runtime/src/file_notes.rs`; read strictly: `theta-runtime/src/words.rs: read, part`
- Pio's algorithms, what they share of a decision's rows (a hand's lane, locks on lanes, equal strategies, the last action as the rest): `theta-pio/src/walk/rows.rs: Lanes, HeldLanes, combo_lock_mask, rows_on_lanes, class_lanes`; chips in a node's 16 bits: `theta-pio/src/walk/mod.rs: shorts_of`; the preflop count tables and the walk that makes them: `theta-pio/src/pf_tables.rs: Deck, enumerate, write`; their walk of the tree: `theta-pio/src/walk/pass.rs: walk, Algorithm, Pass`
- what a spot is built from: `theta-study/src/spots/resolved.rs: Inputs`; a hand before the flop: `theta-save/src/inputs.rs: Inputs`, `theta-save/src/setup.rs`
- a setting of the thread for the length of one call: `theta-runtime/src/scoped.rs: for_now`
- what an argument may be (kind, range, words, null, `~/`): `theta-api/src/door.rs: enter`, from the schema; ranges and units by a field's name: `theta-api/src/door/numbers.rs: NUMBERS`
- what works in this program: `theta-runtime/src/running.rs: Work, State`; the list: `theta-api/src/control.rs: list`
- progress and Cancel: `theta-runtime/src/control.rs: under, current, cancelled, Pace`; app: `js/ui.js: runJob`; things kept in memory between calls: `theta-runtime/src/registry.rs: Registry`
- threads and memory of a solve: `theta-runtime/src/resources.rs: threads, threads_for, resolve_threads`; which device: `theta-runtime/src/device.rs: decide`; words and numbers put on a card through CubeCL: `theta-runtime/src/cubecl_device.rs: of_words, of_floats`
- how large the next part of a long job is, by how long the last one took: `theta-runtime/src/part_size.rs: next_size`; a GPU step cut into commands: `theta-postflop/src/gpu_commands.rs: CommandSize, in_commands`
- environment variables: `theta-runtime/src/environment.rs: TABLE`
- defaults of a spot: `theta-study/src/defaults.rs: now`; accuracy and iterations: `theta-study/src/mode.rs: default_accuracy_pct, default_max_iterations`; app: `js/defaults.js: SOLVER, APP`
- a setting that is one of a few words: `theta-runtime/src/choice.rs: Choice`; an argument that is an object: `theta-runtime/src/objects.rs: call, held`
- an error and its plain words: `theta-runtime/src/fault.rs: Fault`, `theta-runtime/src/fault/said.rs: board`; a warning: `theta-runtime/src/warnings.rs: Warning`; app: `js/problem.js: Problem, problemOf, asProblem`
- SHA-256 as text, of bytes, of a file, piece by piece: `theta-runtime/src/sha256.rs: hex, hex_of_file, Sha256`; base64: `theta-api/src/datagen/arrays.rs: b64_encode, b64_decode`; SplitMix64, numbers that are the same everywhere for a seed: `theta-runtime/src/split_mix.rs: SplitMix64`, also in play session.rs, mttstacks.rs, mc.rs, fp8.rs, multiway/run.rs, tree.rs (its mixing step). Also in: theta-api cache.rs, source_id.rs (build.rs compiles it alone)
- the day as text: `theta-runtime/src/stored.rs: today`. Also in: six other places
- a call to an operation, files and paths, app: `js/api.js: run, splitPath, joinPath`; to this computer: `js/filebrowser.js: downloadFile`, `js/handkit.js: downloadBlob`; settings drawn and sent: `js/advancedmodel.js: sendSettings, readSettings`
- optional arguments of a command into its call: `theta-cli/src/main.rs: put_given`
- a cell without a strategy, hatched on a canvas: `js/hatch.js: hatch`
- range grids: `js/rangeviewer.js: createRangeViewer`; a chart of lines: `js/linechart.js: lineChart`; heat colours: `js/heat.js: heatFill, divergingFill`
