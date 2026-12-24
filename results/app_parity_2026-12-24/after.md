90 operations, 1534 names with every nested argument; 374 of them repeat another block. Of the other 1160: in the app 970, partly 0, missing 0, left out 190.

## Missing

| Argument | Note |
|---|---|

## Partly

| Argument | Note |
|---|---|

## Left out, with the reason

| Argument | Note |
|---|---|
| `eval` | hand strength as a number: the hand categories and the equity tool show it |
| `eval.*` | hand strength as a number: the hand categories and the equity tool show it |
| `nash.equity.players` | the continuation model is not taken further (the owner's decision, 2026-12-24): its own numbers are only kept from an opened spot; FGS suits most tables |
| `nash.equity.steps` | the continuation model is not taken further (the owner's decision, 2026-12-24): its own numbers are only kept from an opened spot; FGS suits most tables |
| `nash.equity.max_active` | the continuation model is not taken further (the owner's decision, 2026-12-24): its own numbers are only kept from an opened spot; FGS suits most tables |
| `nash.postflop.nodelocks_in_rounds` | the app nodelocks the solved hand, and one with flop values cannot be sampled on |
| `nash.postflop.cache_dir` | the solves of the flops are kept in the theta folder |
| `nash.locks` | nodelocks are set on the solved hand, as steps |
| `nash.locks[].*` | nodelocks are set on the solved hand, as steps |
| `nash.models.dir` | the models folder is fixed in the app |
| `nash.lock_after` | nodelocks are set on the solved hand, as steps |
| `nash.rng_state` | only to repeat a run bit for bit |
| `nash.frequency_locks` | nodelocks are set on the solved hand, as steps |
| `nash.frequency_locks[].*` | nodelocks are set on the solved hand, as steps |
| `nash.subtree` | the postflop calculation from a decision does this (subtree_from) |
| `nash.subtree.*` | the postflop calculation from a decision does this (subtree_from) |
| `nash.lock_reset` | nodelocks are set on the solved hand, as steps |
| `nash.trace` | developer tool |
| `nash.add_branch` | branches and selected subtrees run on the open hand (branches.js, load) |
| `nash.add_branch.*` | branches and selected subtrees run on the open hand (branches.js, load) |
| `nash.solve_branch` | branches and selected subtrees run on the open hand (branches.js, load) |
| `nash.solve_branch.*` | branches and selected subtrees run on the open hand (branches.js, load) |
| `nash.estimate_limit` | preflop_memory answers it for the form |
| `nash.cache` | the app solves in live hands, which never answer from the solve cache |
| `convert.level` | the default level |
| `load.rng_state` | only to repeat a run bit for bit |
| `load.full` | for scripts: the app asks for the decision on screen |
| `load.raw` | for scripts: the app asks for the decision on screen |
| `load.runout` | for scripts: the app asks for the decision on screen |
| `subtree_from.runout` | for scripts: the app asks for the decision on screen |
| `subtree_from.threads` | the page solves the calculation as a hand of its own, with the run options of any hand |
| `subtree_from.sampling` | the page solves the calculation as a hand of its own, with the run options of any hand |
| `subtree_from.rng_state` | only to repeat a run bit for bit |
| `subtree_from.seed` | the page solves the calculation as a hand of its own, with the run options of any hand |
| `subtree_from.full` | for scripts: the app asks for the decision on screen |
| `subtree_from.target_ci` | the page solves the calculation as a hand of its own, with the run options of any hand |
| `subtree_from.ci_interval` | the page solves the calculation as a hand of its own, with the run options of any hand |
| `subtree_from.save_viewer` | the page solves the calculation as a hand of its own, with the run options of any hand |
| `hand_histories.seed` | only to repeat a run bit for bit |
| `hand_histories.threads` | Settings has the thread count for every run |
| `hand_histories.rng_state` | only to repeat a run bit for bit |
| `line_stats.seed` | only to repeat a run bit for bit |
| `line_stats.rng_state` | only to repeat a run bit for bit |
| `line_stats.player` | the player to act is the one shown |
| `bunching.seed` | only to repeat a run bit for bit |
| `bunching.rng_state` | only to repeat a run bit for bit |
| `tracker_import.now` | developer tool |
| `postflop_solve.oop_range.gtow` | the range editor reads GTO Wizard text and saved trees (gtow_range) and sends the hands |
| `postflop_solve.oop_range.gtow.text` | the range editor reads GTO Wizard text and saved trees (gtow_range) and sends the hands |
| `postflop_solve.oop_range.gtow.combos` | the range editor reads GTO Wizard text and saved trees (gtow_range) and sends the hands |
| `postflop_solve.oop_range.gtow.file` | the range editor reads GTO Wizard text and saved trees (gtow_range) and sends the hands |
| `postflop_solve.oop_range.gtow.line` | the range editor reads GTO Wizard text and saved trees (gtow_range) and sends the hands |
| `postflop_solve.oop_range.gtow.actor` | the range editor reads GTO Wizard text and saved trees (gtow_range) and sends the hands |
| `postflop_solve.oop_range.combos` | the form sends range text with every combo |
| `postflop_solve.bets.flop.donk` | the lead goes to OOP alone (bets.oop): IP never leads |
| `postflop_solve.bets.turn.donk` | the lead goes to OOP alone (bets.oop): IP never leads |
| `postflop_solve.bets.river.donk` | the lead goes to OOP alone (bets.oop): IP never leads |
| `postflop_solve.bets.ip.flop.donk` | IP never leads into OOP |
| `postflop_solve.bets.ip.turn.donk` | IP never leads into OOP |
| `postflop_solve.bets.ip.river.donk` | IP never leads into OOP |
| `postflop_solve.rake.type` | every kind of rake takes from a pot that saw a flop: no difference here |
| `postflop_solve.bunching.players` | the form sends seats.players; a hand's own line keeps its players |
| `postflop_solve.bunching.raiser` | a hand's line (My Hands), kept when it is opened; typed spots say it with seats |
| `postflop_solve.bunching.limped` | a hand's line (My Hands), kept when it is opened; typed spots say it with seats |
| `postflop_solve.bunching.left_out` | a hand's line (My Hands), kept when it is opened; typed spots say it with seats |
| `postflop_solve.bunching.dead_sb` | a hand's line (My Hands), kept when it is opened; typed spots say it with seats |
| `postflop_solve.bunching.reason` | a reviewed hand's own reason, kept when it is opened and shown |
| `postflop_solve.seats.raiser` | the first seat raised and the last one 3-bet; other lines come from a preflop solve or a hand |
| `postflop_solve.seats.three_bettor` | the first seat raised and the last one 3-bet; other lines come from a preflop solve or a hand |
| `postflop_solve.seats.left_out` | the first seat raised and the last one 3-bet; other lines come from a preflop solve or a hand |
| `postflop_solve.check_every` | the server picks how often it checks; it only moves the iteration a solve stops at, a little past the accuracy |
| `postflop_solve.check_timing` | the check interval changes only the speed of the solve; the server picks it |
| `postflop_solve.save` | Save writes the file, with its precision (postflop_save) |
| `postflop_solve.hands` | the grid asks postflop_node for the hands |
| `postflop_solve.equity.rake` | the rake fields send the same as rake |
| `postflop_solve.equity.rake.fraction` | the rake fields send the same as rake |
| `postflop_solve.equity.rake.cap` | the rake fields send the same as rake |
| `postflop_solve.equity.rake.type` | the rake fields send the same as rake |
| `postflop_solve.save_precision` | Save writes the file, with its precision (postflop_save) |
| `postflop_solve.settle.checks` | the window of the check, for experiments: the band, the floor and the first iteration are there |
| `postflop_solve.settle.span` | the window of the check, for experiments: the band, the floor and the first iteration are there |
| `postflop_solve.settle.smooth` | the window of the check, for experiments: the band, the floor and the first iteration are there |
| `postflop_node.file` | a file is opened first |
| `postflop_lock.check_every` | the server picks how often it checks; it only moves the iteration a solve stops at, a little past the accuracy |
| `postflop_lock.undo_all` | Undo goes back one edit at a time, Unlock all clears them |
| `postflop_locks.combos` | the chips name the nodelock; its decision shows the hands |
| `postflop_load.handle` | the page keeps one open spot |
| `postflop_load.resolve` | Re-solve on the opened spot goes on to the accuracy, also from a rounded file |
| `postflop_load.hands` | the grid asks postflop_node for the hands |
| `postflop_solve_multiway.seats.oop` | three players are in_pot |
| `postflop_solve_multiway.seats.ip` | three players are in_pot |
| `postflop_solve_multiway.seats.raiser` | the first seat raised and the last one 3-bet; other lines come from a preflop solve or a hand |
| `postflop_solve_multiway.seats.three_bettor` | the first seat raised and the last one 3-bet; other lines come from a preflop solve or a hand |
| `postflop_solve_multiway.seats.left_out` | the first seat raised and the last one 3-bet; other lines come from a preflop solve or a hand |
| `postflop_solve_multiway.others` | the page seats everyone (table_stacks and seat), which FGS needs too |
| `postflop_solve_multiway.save_precision` | Save… has the precision; the working file is exact |
| `postflop_load_multiway.check_every` | the server picks how often it checks; it only moves the iteration a solve stops at, a little past the accuracy |
| `postflop_load_multiway.threads` | reading a decision is quick |
| `postflop_load_multiway.memory_limit_mb` | the file was solved on this computer or is refused by the server |
| `upi` | PioSOLVER's command language, for scripts |
| `upi.*` | PioSOLVER's command language, for scripts |
| `rename_hand.check` | the dialog checks the name when it saves |
| `rename_hand.overwrite` | asks before it writes over a file: a new name instead |
| `mtt_stacks.structure_chips` | the average stack and the players left give them |
| `mtt_stacks.total_chips` | the average stack and the players left give them |
| `tree_preview.limit` | the preview shows the first lines and says how many there are |
| `tree_preview.lines` | the preview shows the tree by lines already |
| `library_spots.format` | the page filters the list it has |
| `library_spots.stage` | the page filters the list it has |
| `library_spots.favourites_only` | the page filters the list it has |
| `library_spots.on_disk_only` | the page filters the list it has |
| `hand_categories` | the Study tabs show them (postflop_study) |
| `hand_categories.*` | the Study tabs show them (postflop_study) |
| `postflop_study.file` | the page studies the open spot |
| `postflop_study.curve` | 100 points are enough for the screen |
| `postflop_quiz` | the quiz deals and grades from the node on screen (quiz.js words: study.js) |
| `postflop_quiz.*` | the quiz deals and grades from the node on screen (quiz.js words: study.js) |
| `postflop_report.limit` | the flop set says how many |
| `postflop_report.threads` | Settings has the thread count for every run |
| `postflop_report.villain_model.dir` | the models folder is fixed in the app |
| `postflop_report.standard_sizes` | the tree choice sends sizes |
| `my_hands.threads` | Settings has the thread count for every run |
| `postflop_best_size.limit` | the flop set says how many |
| `postflop_best_size.threads` | Settings has the thread count for every run |
| `postflop_auto_sizing.accuracy` | the form's accuracy and iterations go with the spot |
| `postflop_auto_sizing.max_iterations` | the form's accuracy and iterations go with the spot |
| `postflop_auto_sizing.handle` | the chosen tree opens under a new name |
| `postflop_patterns.limit` | the flop set says how many |
| `postflop_patterns.standard_sizes` | sizes standard says the same |
| `postflop_patterns.threads` | threads are set for the whole app (Settings) |
| `postflop_patterns.flop_rows` | the report itself lists every flop |
| `fast_pack.limit` | Run solves the whole pack |
| `spot_fingerprint.result` | the page compares the questions itself, not the answers |
| `postflop_turn_cards.file` | a file is opened first |
| `tune.save` | the app keeps what it measures; a trial run is for scripts |
| `postflop_exploit.threads` | Settings has the thread count for every run |
| `postflop_trust.check_every` | the server picks how often it checks; it only moves the iteration a solve stops at, a little past the accuracy |
| `postflop_trust.threads` | Settings has the thread count for every run |
| `postflop_resolve.check_every` | the server picks how often it checks; it only moves the iteration a solve stops at, a little past the accuracy |
| `postflop_why.threads` | Settings has the thread count for every run |
| `postflop_ladder.save_to` | the steps stay open and are saved with the tree |
| `postflop_ladder.keep_trees` | the steps stay open and are saved with the tree |
| `postflop_ladder.lines` | the ladder follows the line on screen |
| `postflop_ladders.file` | a file is opened first |
| `play_new.tournament.preset` | the form sends the levels it shows |
| `play_new.tournament.csv` | the form sends the levels it shows |
| `play_new.stateless` | the server keeps the session |
| `play_act.state` | the server keeps the session |
| `play_act.to_bb` | amounts go in chips (to) |
| `play_act.auto` | developer tool |
| `play_state.state` | the server keeps the session |
| `play_review.state` | the server keeps the session |
| `play_end.state` | the server keeps the session |
| `play_end.delete` | the session stays, to resume it |
| `model_list.dir` | the models folder is fixed in the app |
| `model_get.dir` | the models folder is fixed in the app |
| `model_save.dir` | the models folder is fixed in the app |
| `model_copy.overwrite` | asks before it writes over a file: a new name instead |
| `model_copy.dir` | the models folder is fixed in the app |
| `model_delete.dir` | the models folder is fixed in the app |
| `model_from_vault.db` | the tracker database of Settings |
| `model_from_vault.dir` | the models folder is fixed in the app |
| `postflop_play_as_model.check_every` | the server picks how often it checks; it only moves the iteration a solve stops at, a little past the accuracy |
| `postflop_play_as_model.dir` | the models folder is fixed in the app |

## In the app

| Argument | Module |
|---|---|
| `range` | play.js#range |
| `range.range` | play.js |
| `range.fill` | simsmodel.js |
| `range.fill_mode` | editor.js |
| `range.ranking` | editor.js |
| `equity` | simsmodel.js#equity |
| `equity.hero` | postflop.js |
| `equity.villain` | equitytool.js |
| `equity.third` | equitytool.js |
| `equity.by_hand` | equitytool.js |
| `icm` | autosizingmodel.js#icm |
| `icm.stacks` | postflopform.js |
| `icm.payouts` | icm.js |
| `nash` | preflop.js#nash |
| `nash.stacks` | spot.js |
| `nash.big_blind` | spot.js |
| `nash.small_blind` | spot.js |
| `nash.ante` | spot.js |
| `nash.ante_type` | spot.js |
| `nash.straddle` | spot.js |
| `nash.splash` | spot.js |
| `nash.skip_sb` | spot.js |
| `nash.moving_button` | spot.js |
| `nash.equity` | spot.js |
| `nash.equity.model` | spot.js |
| `nash.equity.rake` | spotform.js |
| `nash.equity.rake.fraction` | cash.js |
| `nash.equity.rake.cap` | spot.js |
| `nash.equity.rake.type` | spot.js |
| `nash.equity.seats` | spot.js |
| `nash.equity.seat_value` | spot.js |
| `nash.equity.extra` | spot.js |
| `nash.equity.other_stacks` | spot.js |
| `nash.equity.bounty` | spot.js |
| `nash.equity.bounty.type` | spot.js |
| `nash.equity.bounty.amount` | spot.js |
| `nash.equity.bounty.bounties` | spot.js |
| `nash.equity.bounty.factor` | spot.js |
| `nash.equity.other_bounty` | spot.js |
| `nash.equity.milestone` | spot.js |
| `nash.equity.milestone.target` | spot.js |
| `nash.equity.payouts` | spot.js |
| `nash.equity.method` | preflopsettings.js |
| `nash.equity.depth` | spot.js |
| `nash.equity.depth_3way` | spot.js |
| `nash.equity.depth_rules` | spot.js |
| `nash.equity.next_level` | spot.js |
| `nash.equity.next_level.at_depth` | spot.js |
| `nash.equity.next_level.big_blind` | spot.js |
| `nash.equity.next_level.small_blind` | spot.js |
| `nash.equity.next_level.ante` | spot.js |
| `nash.tree` | spot.js |
| `nash.tree.type` | spot.js |
| `nash.tree.source` | treeform.js |
| `nash.tree.settings` | spot.js |
| `nash.tree.max_bet` | spot.js |
| `nash.tree.max_bet_total` | preflopsettings.js#max_bet_total |
| `nash.tree.max_raises_per_street` | spot.js |
| `nash.tree.bet_increment` | spot.js |
| `nash.tree.min_bet` | spot.js |
| `nash.tree.postflop_max_bet` | spot.js |
| `nash.tree.postflop_max_bet_total` | preflopsettings.js |
| `nash.tree.postflop_max_raises_per_street` | spot.js |
| `nash.tree.postflop_bet_increment` | spot.js |
| `nash.tree.postflop_min_bet` | spot.js |
| `nash.tree.preflop_sizes` | treeform.js |
| `nash.tree.preflop_allin_threshold` | treeform.js |
| `nash.tree.allowed_flats_per_raise` | treeform.js |
| `nash.tree.allow_sb_complete` | treeform.js |
| `nash.tree.sizes_open_others` | spot.js |
| `nash.tree.sizes_open_bu` | spot.js |
| `nash.tree.sizes_open_sb` | treeform.js |
| `nash.tree.sizes_open_bb` | treeform.js |
| `nash.tree.sizes_open_bb_vs_sb` | treeform.js |
| `nash.tree.sizes_3bet_ip` | spot.js |
| `nash.tree.sizes_3bet_oop` | treeform.js |
| `nash.tree.sizes_3bet_bb_vs_sb` | treeform.js |
| `nash.tree.sizes_3bet_bb_vs_other` | spot.js |
| `nash.tree.sizes_3bet_sb_vs_bb` | treeform.js |
| `nash.tree.sizes_3bet_sb_vs_other` | spot.js |
| `nash.tree.sizes_4bet_ip` | treeform.js |
| `nash.tree.sizes_4bet_oop` | treeform.js |
| `nash.tree.sizes_5bet_ip` | treeform.js |
| `nash.tree.sizes_5bet_oop` | treeform.js |
| `nash.tree.preflop_add_allin_spr` | treeform.js |
| `nash.tree.allow_cold_calls` | treeform.js |
| `nash.tree.allow_flats_closing_action` | treeform.js |
| `nash.tree.caller_extra` | treeform.js |
| `nash.tree.seat_sizes` | treeform.js |
| `nash.tree.seat_sizes[].seat` | preflop.js |
| `nash.tree.seat_sizes[].open` | spotform.js |
| `nash.tree.seat_sizes[].threebet` | cash.js |
| `nash.tree.seat_sizes[].fourbet` | cash.js |
| `nash.postflop` | spot.js |
| `nash.postflop.type` | spot.js |
| `nash.postflop.postflop_geo` | spot.js |
| `nash.postflop.postflop_add_flop_bet_pot` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_add_flop_raise_pot` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_add_flop_cbet_pot` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_add_flop_donk_pot` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_allow_donk` | treeform.js |
| `nash.postflop.postflop_allow_donk_prev_aggression` | treeform.js |
| `nash.postflop.postflop_add_allin_spr` | cash.js |
| `nash.postflop.postflop_max_bets_per_street` | treeform.js |
| `nash.postflop.postflop_max_bet` | spot.js |
| `nash.postflop.postflop_max_bet_total` | preflopsettings.js |
| `nash.postflop.postflop_max_raises_per_street` | spot.js |
| `nash.postflop.postflop_bet_increment` | spot.js |
| `nash.postflop.postflop_min_bet` | spot.js |
| `nash.postflop.postflop_force_checkdown_after` | treeform.js |
| `nash.postflop.postflop_flop_bet` | cash.js |
| `nash.postflop.postflop_flop_raise` | cash.js |
| `nash.postflop.postflop_flop_donk` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_turn_bet` | cash.js |
| `nash.postflop.postflop_turn_raise` | cash.js |
| `nash.postflop.postflop_turn_donk` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_river_bet` | cash.js |
| `nash.postflop.postflop_river_raise` | cash.js |
| `nash.postflop.postflop_river_donk` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_low_spr_threshold` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_low_spr_bet` | treeform.js#postflop_allow_donk |
| `nash.postflop.postflop_low_spr_raise` | treeform.js#postflop_allow_donk |
| `nash.postflop.flops` | preflopsettings.js |
| `nash.postflop.rounds` | preflopsettings.js#rounds |
| `nash.postflop.round_iterations` | preflopsettings.js#round_iterations |
| `nash.postflop.bets` | preflopsettings.js#bets |
| `nash.postflop.bets.flop` | preflopsettings.js |
| `nash.postflop.bets.turn` | preflopsettings.js |
| `nash.postflop.bets.river` | preflopsettings.js |
| `nash.postflop.bets.raise` | preflopsettings.js |
| `nash.postflop.bets.donk` | preflopsettings.js |
| `nash.postflop.bets.allin` | preflopsettings.js |
| `nash.postflop.bets.cap` | preflopsettings.js#cap |
| `nash.postflop.target_pct` | preflopsettings.js#target_pct |
| `nash.postflop.max_iterations` | preflopsettings.js#max_iterations |
| `nash.postflop.min_frequency` | preflopsettings.js#min_frequency |
| `nash.postflop.floor` | preflopsettings.js#floor |
| `nash.postflop.max_spots` | preflopsettings.js#max_spots |
| `nash.postflop.damping` | preflopsettings.js#damping |
| `nash.postflop.smooth` | preflopsettings.js#smooth |
| `nash.postflop.average` | preflopsettings.js |
| `nash.postflop.three_way` | preflopsettings.js |
| `nash.postflop.tournament` | preflopsettings.js |
| `nash.postflop.icm` | preflopsettings.js |
| `nash.models` | preflop.js |
| `nash.models.seats` | spot.js |
| `nash.models.hero` | preflop.js |
| `nash.models.trust` | preflop.js |
| `nash.models.equilibrium_iterations` | models.js |
| `nash.engine` | spot.js |
| `nash.iterations` | spot.js |
| `nash.threads` | solve.js |
| `nash.memory_mb` | preflopsettings.js |
| `nash.sampling` | preflopsettings.js |
| `nash.runouts` | preflopsettings.js |
| `nash.algorithm` | preflopsettings.js |
| `nash.seed` | preflopsettings.js |
| `nash.device` | preflopsettings.js |
| `nash.max_active` | spot.js |
| `nash.bunching` | preflopsettings.js |
| `nash.check_nodes` | spot.js |
| `nash.abstraction` | spot.js |
| `nash.save` | spotform.js |
| `nash.full` | spot.js |
| `nash.export` | solve.js |
| `nash.export.format` | solve.js |
| `nash.export.node` | solve.js |
| `nash.export.action` | solve.js |
| `nash.export.title` | spot.js |
| `nash.export.display` | solve.js |
| `nash.export.file` | solve.js |
| `nash.export.board` | solve.js |
| `nash.export.detail` | solve.js |
| `nash.pio_export` | solve.js |
| `nash.pio_export.node` | solve.js |
| `nash.pio_export.output` | solve.js |
| `nash.json_export` | solve.js |
| `nash.json_export.output` | solve.js |
| `nash.json_export.scope` | treeform.js |
| `nash.json_export.depth` | spot.js |
| `nash.json_export.node` | solve.js |
| `nash.json_export.nodes` | solve.js |
| `nash.json_export.threshold` | exports.js |
| `nash.json_export.pretty` | exports.js |
| `nash.json_export.board` | solve.js |
| `nash.json_export.display` | solve.js |
| `nash.json_export.format` | solve.js |
| `nash.target_ci` | solve.js |
| `nash.ci_interval` | solve.js |
| `nash.save_viewer` | handtools.js |
| `nash.estimate_only` | treeform.js |
| `nash.detail` | solve.js |
| `nash.display` | solve.js |
| `nash.steps` | solve.js |
| `nash.steps[].iterate` | solve.js |
| `nash.steps[].iterate.iterations` | spot.js |
| `nash.steps[].iterate.reset` | solve.js |
| `nash.steps[].iterate.algorithm` | solve.js |
| `nash.steps[].iterate.seed` | solve.js |
| `nash.steps[].lock` | preflop.js |
| `nash.steps[].lock.node` | solve.js |
| `nash.steps[].lock.action` | solve.js |
| `nash.steps[].lock.range` | preflop.js |
| `nash.steps[].lock.of` | nodecmds.js |
| `nash.steps[].lock.board` | solve.js |
| `nash.steps[].lock.buckets` | treeform.js |
| `nash.steps[].unlock` | preflop.js |
| `nash.steps[].unlock.node` | solve.js |
| `nash.steps[].unlock.action` | solve.js |
| `nash.steps[].set_strategy` | preflop.js |
| `nash.steps[].set_strategy.node` | solve.js |
| `nash.steps[].set_strategy.ranges` | preflop.js |
| `nash.steps[].set_strategy.lock` | preflop.js |
| `nash.steps[].set_strategy.board` | solve.js |
| `nash.steps[].best_response` | preflop.js |
| `nash.steps[].best_response.node` | solve.js |
| `nash.steps[].best_response.action` | solve.js |
| `nash.steps[].frequency_lock` | preflop.js |
| `nash.steps[].frequency_lock.node` | solve.js |
| `nash.steps[].frequency_lock.targets` | preflop.js |
| `nash.steps[].frequency_lock.edge` | preflop.js |
| `nash.steps[].reset` | solve.js |
| `nash.steps[].prune` | nodecmds.js |
| `nash.steps[].prune.node` | solve.js |
| `nash.steps[].prune.action` | solve.js |
| `nash.steps[].prune_children` | nodecmds.js |
| `nash.steps[].prune_children.node` | solve.js |
| `nash.steps[].prune_children.action` | solve.js |
| `nash.nodes` | solve.js |
| `nash.nodes.open` | spotform.js |
| `nash.nodes.selected` | solve.js |
| `nash.nodes.depth` | spot.js |
| `nash.plots` | handtools.js |
| `nash.plots[].type` | spot.js |
| `nash.plots[].node` | solve.js |
| `nash.plots[].action` | solve.js |
| `nash.plots[].response_node` | plots.js |
| `nash.plots[].response_action` | plots.js |
| `nash.plots[].equity_node` | plots.js |
| `nash.plots[].equity_action` | plots.js |
| `nash.plots[].hands` | solve.js |
| `nash.mode` | solve.js |
| `convert` | solve.js#convert |
| `convert.input` | solve.js |
| `convert.output` | solve.js |
| `convert.precision` | solve.js |
| `convert.threads` | solve.js |
| `load` | handkit.js#load |
| `load.path` | handkit.js |
| `load.iterations` | solve.js |
| `load.threads` | solve.js |
| `load.sampling` | solve.js |
| `load.runouts` | solve.js |
| `load.seed` | solve.js |
| `load.save` | handtools.js |
| `load.node` | handkit.js |
| `load.lazy` | handkit.js |
| `load.add_branch` | branches.js#add_branch |
| `load.add_branch.node` | handkit.js |
| `load.add_branch.action` | solve.js |
| `load.add_branch.tree` | handkit.js |
| `load.add_branch.postflop` | branches.js#postflop |
| `load.add_branch.max_active` | branches.js#max_active |
| `load.add_branch.check_nodes` | branches.js#check_nodes |
| `load.add_branch.iterations` | solve.js |
| `load.solve_branch` | solve.js |
| `load.solve_branch.node` | handkit.js |
| `load.solve_branch.iterations` | solve.js |
| `load.solve_branch.reset` | solve.js |
| `load.target_ci` | solve.js |
| `load.ci_interval` | solve.js |
| `load.save_viewer` | handtools.js |
| `load.export` | solve.js |
| `load.export.format` | solve.js |
| `load.export.node` | handkit.js |
| `load.export.action` | solve.js |
| `load.export.title` | handkit.js |
| `load.export.display` | solve.js |
| `load.export.file` | handkit.js |
| `load.export.board` | solve.js |
| `load.export.detail` | solve.js |
| `load.detail` | solve.js |
| `load.display` | solve.js |
| `load.nodes` | handkit.js |
| `load.nodes.open` | handkit.js |
| `load.nodes.selected` | solve.js |
| `load.nodes.depth` | handkit.js |
| `load.reset` | solve.js |
| `subtree_from` | postflopcalc.js#subtree_from |
| `subtree_from.path` | postflopcalc.js |
| `subtree_from.node` | postflopcalc.js |
| `subtree_from.board` | postflopcalc.js |
| `subtree_from.round` | postflopcalc.js |
| `subtree_from.tree` | postflopcalc.js |
| `subtree_from.postflop` | postflopcalc.js |
| `subtree_from.check_nodes` | postflopcalc.js |
| `subtree_from.max_active` | postflopcalc.js |
| `subtree_from.abstraction` | postflopcalc.js |
| `subtree_from.iterations` | postflopcalc.js |
| `subtree_from.save` | postflopcalc.js |
| `filter_by_edge` | editor.js#filter_by_edge |
| `filter_by_edge.ev` | editor.js |
| `filter_by_edge.edge` | editor.js |
| `filter_by_edge.factor` | editor.js |
| `ev_graph` | plots.js#ev_graph |
| `ev_graph.ev` | plots.js |
| `ev_graph.reach` | plots.js |
| `ev_graph.factor` | plots.js |
| `import_hands` | importer.js#import_hands |
| `import_hands.text` | importer.js |
| `import_hands.path` | importer.js |
| `import_hands.include_text` | importer.js |
| `structures` | tools.js#structures |
| `structures.library` | structures.js |
| `structure` | structpick.js#structure |
| `structure.structure` | structpick.js |
| `structure.name` | structpick.js |
| `structure.bounty_type` | libmanager.js |
| `structure.bounty` | libmanager.js |
| `structure.progressive_factor` | libmanager.js |
| `structure.chips` | libmanager.js |
| `structure.save_to` | structpick.js |
| `saved_ranges` | editor.js#saved_ranges |
| `saved_ranges.file` | editor.js |
| `saved_ranges.add_name` | editor.js |
| `saved_ranges.add_range` | editor.js |
| `review_hands` | importer.js#review_hands |
| `review_hands.text` | importer.js |
| `review_hands.path` | importer.js |
| `review_hands.payouts` | importer.js |
| `review_hands.bounty` | importer.js |
| `review_hands.max_effective_bb` | importer.js |
| `review_hands.strict` | importer.js |
| `review_hands.normalize` | importer.js |
| `review_hands.warning_percent` | importer.js |
| `review_hands.mistake_percent` | importer.js |
| `review_hands.full` | importer.js |
| `hand_histories` | exports.js#hand_histories |
| `hand_histories.path` | exports.js |
| `hand_histories.hands` | exports.js |
| `hand_histories.batch_size` | exports.js |
| `hand_histories.format` | exports.js |
| `hand_histories.prefix` | exports.js |
| `hand_histories.postfix` | exports.js |
| `hand_histories.output` | exports.js |
| `hand_histories.first_hand` | exports.js |
| `hand_histories.tournament` | exports.js |
| `hand_histories.date` | exports.js |
| `hand_histories.from` | exports.js |
| `hand_histories.board` | exports.js |
| `pio_export` | solve.js#pio_export |
| `pio_export.path` | solve.js |
| `pio_export.node` | solve.js |
| `pio_export.all` | exports.js |
| `pio_export.output` | solve.js |
| `line_stats` | samplers.js#line_stats |
| `line_stats.path` | samplers.js |
| `line_stats.node` | samplers.js |
| `line_stats.board` | samplers.js |
| `line_stats.hands` | samplers.js |
| `line_stats.threads` | samplers.js |
| `line_stats.session` | samplers.js |
| `line_stats.scope` | samplers.js |
| `line_stats.display` | samplers.js |
| `line_stats_control` | samplers.js#line_stats_control |
| `line_stats_control.session` | samplers.js |
| `line_stats_control.action` | samplers.js |
| `bunching` | samplers.js#bunching |
| `bunching.path` | samplers.js |
| `bunching.node` | samplers.js |
| `bunching.action` | samplers.js |
| `bunching.samples` | samplers.js |
| `bunching.threads` | samplers.js |
| `bubble_factors` | icm.js#bubble_factors |
| `bubble_factors.path` | bubble.js |
| `bubble_factors.stacks` | icm.js |
| `bubble_factors.big_blind` | icm.js |
| `bubble_factors.small_blind` | bubble.js |
| `bubble_factors.ante` | bubble.js |
| `bubble_factors.skip_sb` | bubble.js |
| `bubble_factors.moving_button` | bubble.js |
| `bubble_factors.equity` | icm.js |
| `json_export` | solve.js#json_export |
| `json_export.output` | solve.js |
| `json_export.scope` | solve.js |
| `json_export.depth` | solve.js |
| `json_export.node` | solve.js |
| `json_export.nodes` | solve.js |
| `json_export.threshold` | exports.js |
| `json_export.pretty` | exports.js |
| `json_export.board` | solve.js |
| `json_export.display` | solve.js |
| `json_export.format` | solve.js |
| `json_export.path` | solve.js |
| `tracker_import` | tracker.js#tracker_import |
| `tracker_import.tracker` | tracker.js |
| `tracker_import.since` | tracker.js |
| `tracker_import.until` | tracker.js |
| `tracker_import.time_offset` | tracker.js |
| `tracker_import.limit` | tracker.js |
| `tracker_import.range` | tracker.js |
| `tracker_import.min_bb` | tracker.js |
| `tracker_import.max_bb` | tracker.js |
| `tracker_import.min_buyin` | tracker.js |
| `tracker_import.max_buyin` | tracker.js |
| `tracker_import.hero` | tracker.js |
| `tracker_import.effective_bb` | tracker.js |
| `tracker_import.players_min` | tracker.js |
| `tracker_import.players_max` | tracker.js |
| `tracker_import.marked_only` | tracker.js |
| `tracker_import.rows` | tracker.js |
| `tracker_import.include_text` | tracker.js |
| `postflop_solve` | postflop.js#postflop_solve |
| `postflop_solve.board` | postflop.js |
| `postflop_solve.pot` | postflop.js |
| `postflop_solve.stack` | postflop.js |
| `postflop_solve.oop_range` | postflop.js |
| `postflop_solve.ip_range` | postflop.js |
| `postflop_solve.bets` | postflop.js |
| `postflop_solve.bets.flop` | postflop.js |
| `postflop_solve.bets.flop.bet` | postflop.js |
| `postflop_solve.bets.flop.raise` | postflop.js |
| `postflop_solve.bets.turn` | postflop.js |
| `postflop_solve.bets.turn.bet` | postflop.js |
| `postflop_solve.bets.turn.raise` | postflop.js |
| `postflop_solve.bets.river` | postflop.js |
| `postflop_solve.bets.river.bet` | postflop.js |
| `postflop_solve.bets.river.raise` | postflop.js |
| `postflop_solve.bets.oop` | postflopsettings.js#oop |
| `postflop_solve.bets.oop.flop` | postflopsettings.js#flop |
| `postflop_solve.bets.oop.flop.bet` | postflopsettings.js#bet |
| `postflop_solve.bets.oop.flop.raise` | postflopsettings.js#raise |
| `postflop_solve.bets.oop.flop.donk` | postflopsettings.js#donk |
| `postflop_solve.bets.oop.turn` | postflopsettings.js#turn |
| `postflop_solve.bets.oop.turn.bet` | postflopsettings.js#bet |
| `postflop_solve.bets.oop.turn.raise` | postflopsettings.js#raise |
| `postflop_solve.bets.oop.turn.donk` | postflopsettings.js#donk |
| `postflop_solve.bets.oop.river` | postflopsettings.js#river |
| `postflop_solve.bets.oop.river.bet` | postflopsettings.js#bet |
| `postflop_solve.bets.oop.river.raise` | postflopsettings.js#raise |
| `postflop_solve.bets.oop.river.donk` | postflopsettings.js#donk |
| `postflop_solve.bets.ip` | postflopsettings.js#ip |
| `postflop_solve.bets.ip.flop` | postflopsettings.js#flop |
| `postflop_solve.bets.ip.flop.bet` | postflopsettings.js#bet |
| `postflop_solve.bets.ip.flop.raise` | postflopsettings.js#raise |
| `postflop_solve.bets.ip.turn` | postflopsettings.js#turn |
| `postflop_solve.bets.ip.turn.bet` | postflopsettings.js#bet |
| `postflop_solve.bets.ip.turn.raise` | postflopsettings.js#raise |
| `postflop_solve.bets.ip.river` | postflopsettings.js#river |
| `postflop_solve.bets.ip.river.bet` | postflopsettings.js#bet |
| `postflop_solve.bets.ip.river.raise` | postflopsettings.js#raise |
| `postflop_solve.cap` | postflop.js |
| `postflop_solve.allin_threshold` | postflopsettings.js |
| `postflop_solve.allin_commit` | postflopsettings.js#allin_commit |
| `postflop_solve.allin_commit.flop` | postflopsettings.js#allin_commit |
| `postflop_solve.allin_commit.turn` | postflopsettings.js#allin_commit |
| `postflop_solve.allin_commit.river` | postflopsettings.js#allin_commit |
| `postflop_solve.tree_preset` | postflopsettings.js |
| `postflop_solve.chip_unit` | postflopsettings.js |
| `postflop_solve.runout_bets` | postflopsettings.js |
| `postflop_solve.rake` | postflopform.js |
| `postflop_solve.rake.fraction` | postflopform.js |
| `postflop_solve.rake.cap` | postflopform.js |
| `postflop_solve.caps` | postflopform.js |
| `postflop_solve.caps.max_bet` | postflopform.js |
| `postflop_solve.caps.max_bet_total` | postflopsettings.js#max_bet_total |
| `postflop_solve.caps.max_raises_per_street` | postflopform.js |
| `postflop_solve.caps.bet_increment` | postflopform.js |
| `postflop_solve.caps.min_bet` | postflopform.js |
| `postflop_solve.bunching` | postflopform.js |
| `postflop_solve.bunching.folded` | postflopform.js |
| `postflop_solve.bunching.folded[].seat` | postflopform.js#lineFolds |
| `postflop_solve.bunching.folded[].range` | postflopform.js#lineFolds |
| `postflop_solve.bunching.default` | postflopform.js |
| `postflop_solve.bunching.three_bettor` | postflopform.js |
| `postflop_solve.bunching.in_pot` | postflopform.js |
| `postflop_solve.bunching.depth_bb` | postflopform.js |
| `postflop_solve.bunching.from_gtow` | bunchingform.js |
| `postflop_solve.bunching.from_gtow.file` | bunchingform.js |
| `postflop_solve.bunching.from_gtow.line` | bunchingform.js |
| `postflop_solve.bunching.from_preflop` | bunchingform.js |
| `postflop_solve.bunching.from_preflop.file` | bunchingform.js |
| `postflop_solve.bunching.from_preflop.node` | bunchingform.js |
| `postflop_solve.bunching.from_preflop.action` | bunchingform.js |
| `postflop_solve.bunching.by_default` | postflopform.js |
| `postflop_solve.bunching.read_from` | postflopform.js |
| `postflop_solve.bunching.method` | postflopform.js |
| `postflop_solve.bunching.counting` | postflopform.js |
| `postflop_solve.seats` | postflopform.js |
| `postflop_solve.seats.oop` | postflopform.js |
| `postflop_solve.seats.ip` | postflopform.js |
| `postflop_solve.seats.in_pot` | postflopform.js |
| `postflop_solve.seats.players` | postflopform.js |
| `postflop_solve.seats.big_blind` | postflopform.js |
| `postflop_solve.seats.depth_bb` | postflopform.js |
| `postflop_solve.seats.pot_type` | postflopform.js |
| `postflop_solve.seats.dead_sb` | postflopform.js |
| `postflop_solve.device` | postflopsettings.js |
| `postflop_solve.gpu_share` | postflopsettings.js |
| `postflop_solve.cash` | postflopform.js#cashGame |
| `postflop_solve.accuracy` | postflop.js |
| `postflop_solve.max_iterations` | postflop.js |
| `postflop_solve.threads` | postflop.js |
| `postflop_solve.memory_mb` | postflopsettings.js |
| `postflop_solve.estimate_only` | postflop.js |
| `postflop_solve.low_memory` | postflopsettings.js |
| `postflop_solve.storage` | postflopsettings.js |
| `postflop_solve.cfr_variant` | postflopsettings.js |
| `postflop_solve.prune` | postflopsettings.js |
| `postflop_solve.algorithm` | postflopsettings.js |
| `postflop_solve.isomorphic` | postflopsettings.js |
| `postflop_solve.handle` | postflop.js |
| `postflop_solve.equity` | payouts.js |
| `postflop_solve.equity.model` | payouts.js |
| `postflop_solve.equity.seats` | payouts.js |
| `postflop_solve.equity.seat_value` | payouts.js |
| `postflop_solve.equity.extra` | payouts.js |
| `postflop_solve.equity.other_stacks` | payouts.js |
| `postflop_solve.equity.bounty` | payouts.js |
| `postflop_solve.equity.bounty.type` | payouts.js |
| `postflop_solve.equity.bounty.amount` | payouts.js |
| `postflop_solve.equity.bounty.bounties` | payouts.js |
| `postflop_solve.equity.bounty.factor` | payouts.js |
| `postflop_solve.equity.other_bounty` | payouts.js |
| `postflop_solve.equity.milestone` | payouts.js |
| `postflop_solve.equity.milestone.target` | payouts.js |
| `postflop_solve.equity.payouts` | payouts.js |
| `postflop_solve.equity.method` | payouts.js |
| `postflop_solve.equity.players` | payouts.js |
| `postflop_solve.equity.steps` | payouts.js |
| `postflop_solve.equity.max_active` | payouts.js |
| `postflop_solve.equity.depth` | payouts.js |
| `postflop_solve.equity.depth_3way` | payouts.js |
| `postflop_solve.equity.depth_rules` | payouts.js |
| `postflop_solve.equity.next_level` | payouts.js |
| `postflop_solve.equity.next_level.at_depth` | payouts.js |
| `postflop_solve.equity.next_level.big_blind` | payouts.js |
| `postflop_solve.equity.next_level.small_blind` | payouts.js |
| `postflop_solve.equity.next_level.ante` | payouts.js |
| `postflop_solve.table` | payouts.js |
| `postflop_solve.table.stacks` | payouts.js |
| `postflop_solve.table.other_stacks` | payouts.js |
| `postflop_solve.table.table_stacks` | payouts.js |
| `postflop_solve.table.seats` | payouts.js |
| `postflop_solve.table.big_blind` | payouts.js |
| `postflop_solve.table.small_blind` | payouts.js |
| `postflop_solve.table.ante` | payouts.js |
| `postflop_solve.table.ante_type` | payouts.js |
| `postflop_solve.table.moving_button` | payouts.js |
| `postflop_solve.mode` | postflop.js |
| `postflop_solve.time_limit` | postflopsettings.js |
| `postflop_solve.spike_guard` | postflopsettings.js |
| `postflop_solve.spike_grace` | postflopsettings.js |
| `postflop_solve.settle` | postflopsettings.js |
| `postflop_solve.settle.early` | postflopsettings.js#early |
| `postflop_solve.settle.floor_pct` | postflopsettings.js#floor_pct |
| `postflop_solve.settle.band_pp` | postflopsettings.js#band_pp |
| `postflop_solve.settle.min_iterations` | postflopsettings.js#min_iterations |
| `postflop_solve.cache` | postflopsettings.js |
| `postflop_node` | simsreport.js#postflop_node |
| `postflop_node.handle` | simsreport.js |
| `postflop_node.line` | simsreport.js |
| `postflop_node.hands` | postflop.js |
| `postflop_lock` | postflop.js#postflop_lock |
| `postflop_lock.handle` | postflop.js |
| `postflop_lock.line` | postflop.js |
| `postflop_lock.strategy` | postflop.js |
| `postflop_lock.ranges` | postflop.js |
| `postflop_lock.frequency` | postflop.js |
| `postflop_lock.frequency.action` | postflop.js |
| `postflop_lock.frequency.frequency` | postflop.js |
| `postflop_lock.partial` | nodelock.js |
| `postflop_lock.unlock` | postflop.js |
| `postflop_lock.accuracy` | postflop.js |
| `postflop_lock.max_iterations` | postflop.js |
| `postflop_lock.hands` | postflop.js |
| `postflop_lock.freeze_line` | postflop.js |
| `postflop_lock.earlier` | postflop.js |
| `postflop_lock.all_runouts` | nodelock.js |
| `postflop_lock.unlock_all` | nodelock.js |
| `postflop_lock.undo` | exploit.js |
| `postflop_lock.fit` | postflop.js |
| `postflop_locks` | nodelock.js#postflop_locks |
| `postflop_locks.handle` | nodelock.js |
| `postflop_incentives` | incentives.js |
| `postflop_incentives.handle` | incentives.js |
| `postflop_incentives.line` | incentives.js |
| `postflop_incentives.incentives` | incentives.js |
| `postflop_incentives.all_runouts` | incentives.js |
| `postflop_incentives.clear` | incentives.js |
| `postflop_save` | postflop.js#postflop_save |
| `postflop_save.handle` | postflop.js |
| `postflop_save.save` | postflop.js |
| `postflop_save.precision` | postflop.js |
| `postflop_load` | postflop.js#postflop_load |
| `postflop_load.file` | postflop.js |
| `postflop_close` | postflop.js#postflop_close |
| `postflop_close.handle` | postflop.js |
| `postflop_solve_multiway` | multiway.js#postflop_solve_multiway |
| `postflop_solve_multiway.board` | multiwaymodel.js |
| `postflop_solve_multiway.pot` | multiwaymodel.js |
| `postflop_solve_multiway.players` | multiwaymodel.js |
| `postflop_solve_multiway.bets` | multiwaymodel.js |
| `postflop_solve_multiway.cap` | multiwaymodel.js |
| `postflop_solve_multiway.allin_threshold` | multiwaysettings.js |
| `postflop_solve_multiway.caps` | multiwaymodel.js |
| `postflop_solve_multiway.rake` | multiwaymodel.js |
| `postflop_solve_multiway.cash` | multiwaymodel.js#limitArgs |
| `postflop_solve_multiway.bunching` | multiwaymodel.js |
| `postflop_solve_multiway.seats` | postflopform.js |
| `postflop_solve_multiway.seats.in_pot` | postflopform.js |
| `postflop_solve_multiway.seats.players` | postflopform.js |
| `postflop_solve_multiway.seats.big_blind` | postflopform.js |
| `postflop_solve_multiway.seats.depth_bb` | postflopform.js |
| `postflop_solve_multiway.seats.pot_type` | postflopform.js |
| `postflop_solve_multiway.seats.dead_sb` | postflopform.js |
| `postflop_solve_multiway.equity` | multiwaymodel.js |
| `postflop_solve_multiway.table_stacks` | multiwaymodel.js |
| `postflop_solve_multiway.blinds` | multiwaymodel.js |
| `postflop_solve_multiway.moving_button` | multiwaymodel.js |
| `postflop_solve_multiway.iterations` | multiwaymodel.js |
| `postflop_solve_multiway.target_exploitability` | multiwaymodel.js |
| `postflop_solve_multiway.locks` | multiwaymodel.js |
| `postflop_solve_multiway.estimate_only` | multiway.js |
| `postflop_solve_multiway.memory_limit_mb` | multiwaysettings.js |
| `postflop_solve_multiway.threads` | multiwaymodel.js |
| `postflop_solve_multiway.device` | multiwaysettings.js |
| `postflop_solve_multiway.save` | multiway.js |
| `postflop_solve_multiway.cache` | multiwaysettings.js |
| `postflop_load_multiway` | multiway.js#postflop_load_multiway |
| `postflop_load_multiway.file` | multiway.js |
| `postflop_load_multiway.iterations` | multiwaymodel.js |
| `postflop_load_multiway.target_exploitability` | multiwaymodel.js |
| `postflop_load_multiway.lines` | multiway.js |
| `postflop_load_multiway.hand_evs` | multiway.js |
| `postflop_load_multiway.detail_depth` | multiway.js |
| `postflop_load_multiway.save` | multiway.js |
| `postflop_load_multiway.save_precision` | multiway.js |
| `gtow_range` | rangeviewer.js#gtow_range |
| `gtow_range.range` | rangeviewer.js |
| `gtow_range.range.text` | rangeviewer.js |
| `gtow_range.range.combos` | rangeviewer.js |
| `gtow_range.range.file` | editor.js |
| `gtow_range.range.line` | editor.js |
| `gtow_range.range.actor` | editor.js |
| `hand_config` | files.js#hand_config |
| `hand_config.path` | files.js |
| `hand_config.settings` | preflop.js |
| `hand_config.nash` | files.js |
| `hand_config.save` | preflop.js |
| `rename_hand` | handtools.js#rename_hand |
| `rename_hand.path` | handtools.js |
| `rename_hand.name` | handtools.js |
| `duplicate_hand` | solve.js#duplicate_hand |
| `duplicate_hand.path` | solve.js |
| `duplicate_hand.to` | solve.js |
| `duplicate_hand.overwrite` | solve.js |
| `add_postflop_data` | postflopcalc.js#add_postflop_data |
| `add_postflop_data.path` | postflopcalc.js |
| `add_postflop_data.save` | postflopcalc.js |
| `add_postflop_data.check` | postflopcalc.js |
| `change_abstraction` | postflopcalc.js#change_abstraction |
| `change_abstraction.path` | postflopcalc.js |
| `change_abstraction.abstraction` | postflopcalc.js |
| `change_abstraction.save` | postflopcalc.js |
| `change_abstraction.check` | postflopcalc.js |
| `fgs_depth` | settingsdialog.js#fgs_depth |
| `fgs_depth.players` | settingsdialog.js |
| `fgs_depth.rules` | settingsdialog.js |
| `fgs_depth.enabled` | settingsdialog.js |
| `fgs_depth.depth` | settingsdialog.js |
| `bubble_export` | icm.js#bubble_export |
| `bubble_export.path` | bubble.js |
| `bubble_export.stacks` | icm.js |
| `bubble_export.big_blind` | icm.js |
| `bubble_export.small_blind` | bubble.js |
| `bubble_export.ante` | bubble.js |
| `bubble_export.skip_sb` | bubble.js |
| `bubble_export.moving_button` | bubble.js |
| `bubble_export.equity` | icm.js |
| `bubble_export.format` | icm.js |
| `bubble_export.file` | bubble.js |
| `library_edit` | libmanager.js#library_edit |
| `library_edit.file` | libmanager.js |
| `library_edit.kind` | libmanager.js |
| `library_edit.action` | libmanager.js |
| `library_edit.selected` | libmanager.js |
| `library_edit.items` | libmanager.js |
| `library_edit.target` | libmanager.js |
| `library_edit.position` | libmanager.js |
| `library_edit.name` | libmanager.js |
| `library_edit.gather` | libmanager.js |
| `library_edit.range` | libmanager.js |
| `library_edit.structure` | libmanager.js |
| `library_edit.text` | libmanager.js |
| `library_edit.from` | libmanager.js |
| `library_edit.to` | libmanager.js |
| `mtt_stacks` | spot.js#mtt_stacks |
| `mtt_stacks.stacks` | tourneyform.js |
| `mtt_stacks.big_blind` | tourneyform.js |
| `mtt_stacks.other_stacks` | spot.js |
| `mtt_stacks.average` | tourneyform.js |
| `mtt_stacks.players` | tourneyform.js |
| `mtt_stacks.shape` | mttstacks.js |
| `mtt_stacks.randomize` | mttstacks.js |
| `mtt_stacks.seed` | mttstacks.js |
| `mtt_stacks.bounties` | spot.js |
| `mtt_stacks.other_bounty` | spot.js |
| `payout_ladder` | tourneyform.js#payout_ladder |
| `payout_ladder.text` | tourneyform.js |
| `payout_ladder.entries` | tourneyform.js |
| `payout_ladder.prize_pool` | tourneyform.js |
| `payout_ladder.paid_share` | tourneyform.js |
| `payout_ladder.wsop` | tourneyform.js |
| `sizing_notation` | treeform.js#sizing_notation |
| `sizing_notation.preflop` | treeform.js |
| `sizing_notation.postflop` | treeform.js |
| `tree_preview` | treeform.js#tree_preview |
| `tree_preview.nash` | treeform.js |
| `library_spots` | simslibrary.js#library_spots |
| `library_spots.library` | simslibrary.js |
| `library_spots.reference` | simslibrary.js |
| `library_spots.reference[].path` | simslibrary.js |
| `library_spots.query` | simslibrary.js |
| `library_spots.players` | simslibrary.js |
| `library_spots.depth` | simslibrary.js |
| `library_spots.kind` | simslibrary.js |
| `library_spots.sources` | simslibrary.js |
| `library_spots.limit` | simslibrary.js |
| `library_spots.charts` | simslibrary.js |
| `library_spot` | simslibrary.js#library_spot |
| `library_spot.library` | simslibrary.js |
| `library_spot.reference` | simslibrary.js |
| `library_spot.reference[].path` | simslibrary.js |
| `library_spot.id` | simslibrary.js |
| `library_spot.line` | simslibrary.js |
| `library_mark` | simslibrary.js#library_mark |
| `library_mark.library` | simslibrary.js |
| `library_mark.id` | simslibrary.js |
| `library_mark.favourite` | simslibrary.js |
| `library_mark.remove` | simslibrary.js |
| `postflop_study` | simspost.js#postflop_study |
| `postflop_study.handle` | simspost.js |
| `postflop_study.line` | simspost.js |
| `postflop_study.buckets` | nodelock.js |
| `postflop_study.nut_equity` | study.js |
| `postflop_report` | report.js#postflop_report |
| `postflop_report.spot` | report.js |
| `postflop_report.flops` | report.js |
| `postflop_report.estimate_only` | report.js |
| `postflop_report.refresh` | reportsettings.js |
| `postflop_report.why` | report.js |
| `postflop_report.device` | reportsettings.js#device |
| `postflop_report.villain_model` | reportsettings.js#villain_model |
| `postflop_report.villain_model.model` | reportsettings.js#model |
| `postflop_report.villain_model.player` | reportsettings.js#player |
| `postflop_report.villain_model.aggressor` | reportsettings.js#aggressor |
| `postflop_report.villain_model.trust` | reportsettings.js#trust |
| `postflop_report.lead_raise` | reportsettings.js |
| `postflop_report.sizes` | report.js |
| `postflop_report.cache` | reportsettings.js |
| `my_hands` | myhands.js#my_hands |
| `my_hands.text` | myhands.js |
| `my_hands.path` | main.js |
| `my_hands.payouts` | myhands.js |
| `my_hands.max_push_bb` | myhands.js |
| `my_hands.postflop` | myhands.js |
| `my_hands.max_postflop` | myhands.js |
| `my_hands.accuracy` | pagesettings.js#accuracy |
| `my_hands.max_iterations` | pagesettings.js#max_iterations |
| `my_hands.ranges` | pagesettings.js |
| `my_hands.bunching` | pagesettings.js#bunching |
| `my_hands.why` | pagesettings.js#why |
| `my_hands.postflop_icm` | myhands.js |
| `practice_round` | practice.js#practice_round |
| `practice_round.review` | practice.js |
| `practice_round.by` | practice.js |
| `practice_round.leak` | practice.js |
| `practice_round.hands` | practice.js |
| `practice_round.mix_right` | practicemodel.js |
| `practice_round.close_only` | practicemodel.js |
| `practice_round.close_bb` | practicemodel.js |
| `practice_round.only` | practice.js |
| `practice_round.seed` | practice.js |
| `practice_grade` | practice.js#practice_grade |
| `practice_grade.item` | practice.js |
| `practice_grade.choice` | practice.js |
| `practice_score` | practice.js#practice_score |
| `practice_score.answers` | practice.js |
| `postflop_best_size` | report.js#postflop_best_size |
| `postflop_best_size.spot` | report.js |
| `postflop_best_size.flops` | report.js |
| `postflop_best_size.sizes` | reportsettings.js |
| `postflop_best_size.player` | reportsettings.js#player |
| `postflop_best_size.refine` | reportsettings.js |
| `postflop_best_size.size_menu` | report.js |
| `postflop_auto_sizing` | autosizing.js#postflop_auto_sizing |
| `postflop_auto_sizing.spot` | autosizingmodel.js |
| `postflop_auto_sizing.streets` | autosizing.js |
| `postflop_auto_sizing.preset` | autosizing.js |
| `postflop_auto_sizing.pot_type` | autosizingmodel.js |
| `postflop_auto_sizing.bets` | autosizing.js |
| `postflop_auto_sizing.raises` | autosizing.js |
| `postflop_auto_sizing.single` | autosizing.js |
| `postflop_auto_sizing.allin` | pagesettings.js#allin |
| `postflop_auto_sizing.max_bets` | autosizingmodel.js |
| `postflop_auto_sizing.max_raises` | autosizingmodel.js |
| `postflop_auto_sizing.rounds` | pagesettings.js#rounds |
| `postflop_auto_sizing.bb` | autosizing.js |
| `postflop_auto_sizing.min_use` | pagesettings.js#min_use |
| `postflop_auto_sizing.choose_raises` | pagesettings.js#choose_raises |
| `postflop_patterns` | patterns.js |
| `postflop_patterns.spot` | patternsmodel.js#spot |
| `postflop_patterns.flops` | patternsmodel.js#flops |
| `postflop_patterns.sizes` | patternsmodel.js#sizes |
| `postflop_patterns.lead_raise` | patternsmodel.js#lead_raise |
| `postflop_patterns.device` | patternsmodel.js#device |
| `postflop_patterns.refresh` | patternsmodel.js#refresh |
| `postflop_patterns.level` | patternsmodel.js#level |
| `postflop_patterns.flop_class` | patternsmodel.js#flop_class |
| `postflop_patterns.line` | patternsmodel.js#line |
| `postflop_patterns.turn_class` | patternsmodel.js#turn_class |
| `postflop_patterns.turn_line` | patternsmodel.js#turn_line |
| `postflop_patterns.max_flops` | patternsmodel.js#max_flops |
| `postflop_patterns.max_turn_cards` | patternsmodel.js#max_turn_cards |
| `postflop_patterns.min_flops` | patternsmodel.js#min_flops |
| `postflop_patterns.cache` | patternsmodel.js#cache |
| `report_queue` | simsreport.js#report_queue |
| `report_queue.action` | simsreport.js |
| `report_queue.args` | simsreport.js |
| `report_queue.id` | simsreport.js |
| `report_queue.label` | simsreport.js |
| `report_queue.summary` | report.js |
| `postflop_report_save` | postflop.js#postflop_report_save |
| `postflop_report_save.path` | postflop.js |
| `postflop_report_save.flop` | postflop.js |
| `postflop_report_save.request` | postflop.js |
| `postflop_report_save.turn` | postflop.js |
| `postflop_report_save.river` | postflop.js |
| `postflop_report_save.title` | postflop.js |
| `postflop_report_save.overwrite` | postflop.js |
| `postflop_report_load` | postflop.js#postflop_report_load |
| `postflop_report_load.path` | postflop.js |
| `file_kind` | files.js#file_kind |
| `file_kind.path` | files.js |
| `fast_pack` | postflop.js#fast_pack |
| `fast_pack.action` | postflop.js |
| `fast_pack.pack` | postflop.js |
| `spot_fingerprint` | stale.js#spot_fingerprint |
| `spot_fingerprint.operation` | stale.js |
| `spot_fingerprint.args` | stale.js |
| `preflop_memory` | preflop.js#preflop_memory |
| `preflop_memory.nash` | preflop.js |
| `postflop_turn_cards` | simsreport.js#postflop_turn_cards |
| `postflop_turn_cards.handle` | simsreport.js |
| `postflop_turn_cards.line` | simsreport.js |
| `postflop_turn_cards.after` | simsreport.js |
| `tune` | tunesection.js |
| `tune.profile` | tunesection.js |
| `tune.show` | tunesection.js |
| `tune.reset` | tunesection.js |
| `postflop_exploit` | postflop.js#postflop_exploit |
| `postflop_exploit.handle` | postflop.js |
| `postflop_exploit.line` | postflop.js |
| `postflop_exploit.hands` | postflop.js |
| `postflop_trust` | postflop.js#postflop_trust |
| `postflop_trust.handle` | postflop.js |
| `postflop_trust.hero` | postflop.js |
| `postflop_trust.trust` | postflop.js |
| `postflop_trust.sweep` | postflop.js |
| `postflop_trust.accuracy` | postflop.js |
| `postflop_trust.max_iterations` | postflop.js |
| `postflop_resolve` | postflop.js#postflop_resolve |
| `postflop_resolve.handle` | postflop.js |
| `postflop_resolve.accuracy` | postflop.js |
| `postflop_resolve.max_iterations` | postflop.js |
| `postflop_why` | postflop.js#postflop_why |
| `postflop_why.handle` | postflop.js |
| `postflop_why.line` | postflop.js |
| `postflop_why.base` | postflop.js |
| `postflop_why.target` | postflop.js |
| `postflop_why.hands` | postflop.js |
| `postflop_why.aside` | postflop.js |
| `postflop_ladder` | postflop.js#postflop_ladder |
| `postflop_ladder.handle` | postflop.js |
| `postflop_ladder.line` | postflop.js |
| `postflop_ladder.leak` | postflop.js |
| `postflop_ladder.steps` | postflop.js |
| `postflop_ladder.earlier_at_theory` | laddermodel.js |
| `postflop_ladder.accuracy` | postflop.js |
| `postflop_ladder.max_iterations` | postflop.js |
| `postflop_ladder.precision` | postflop.js |
| `postflop_ladder.name` | postflop.js |
| `postflop_ladders` | postflop.js#postflop_ladders |
| `postflop_ladders.handle` | postflop.js |
| `postflop_ladders.index` | postflop.js |
| `postflop_ladders.format` | postflop.js |
| `postflop_ladders.remove` | postflop.js |
| `play_new` | play.js#play_new |
| `play_new.stack_bb` | playmodel.js |
| `play_new.ante` | play.js |
| `play_new.ante_bb` | playmodel.js |
| `play_new.ante_type` | play.js |
| `play_new.ante_mode` | playmodel.js |
| `play_new.time_ms` | playmodel.js |
| `play_new.iterations` | pagesettings.js#iterations |
| `play_new.first_button` | pagesettings.js#first_button |
| `play_new.duplicate` | pagesettings.js#duplicate |
| `play_new.seed` | playmodel.js |
| `play_new.resolve` | pagesettings.js#resolve |
| `play_new.tournament` | playmodel.js |
| `play_new.tournament.starting_stack` | playmodel.js |
| `play_new.tournament.levels` | play.js |
| `play_new.tournament.level_minutes` | playmodel.js |
| `play_new.tournament.level_hands` | playmodel.js |
| `play_new.tournament.count_thinking` | playmodel.js |
| `play_act` | play.js#play_act |
| `play_act.session` | play.js |
| `play_act.action` | play.js |
| `play_act.to` | play.js |
| `play_state` | play.js#play_state |
| `play_state.session` | play.js |
| `play_review` | play.js#play_review |
| `play_review.session` | play.js |
| `play_review.hand` | play.js |
| `play_end` | play.js#play_end |
| `play_end.session` | play.js |
| `play_structures` | play.js#play_structures |
| `model_list` | models.js#model_list |
| `model_get` | models.js#model_get |
| `model_get.name` | models.js |
| `model_save` | models.js#model_save |
| `model_save.name` | models.js |
| `model_save.profile` | models.js |
| `model_save.overwrite` | models.js |
| `model_copy` | models.js#model_copy |
| `model_copy.from` | models.js |
| `model_copy.to` | models.js |
| `model_delete` | models.js#model_delete |
| `model_delete.name` | models.js |
| `model_from_vault` | models.js#model_from_vault |
| `model_from_vault.player` | models.js |
| `model_from_vault.include_hero` | pagesettings.js#include_hero |
| `model_from_vault.site` | models.js |
| `model_from_vault.format` | models.js |
| `model_from_vault.tour_type` | models.js |
| `model_from_vault.min_players` | models.js |
| `model_from_vault.max_players` | models.js |
| `model_from_vault.min_bb` | models.js |
| `model_from_vault.max_bb` | models.js |
| `model_from_vault.since` | models.js |
| `model_from_vault.until` | pagesettings.js#until |
| `model_from_vault.min_n` | models.js |
| `model_from_vault.corrections` | pagesettings.js#corrections |
| `model_from_vault.save` | models.js |
| `model_from_vault.overwrite` | models.js |
| `model_from_vault.description` | models.js |
| `preflop_trust` | preflop.js#preflop_trust |
| `preflop_trust.hand` | preflop.js |
| `preflop_trust.trust` | models.js#trust |
| `preflop_trust.sweep` | preflop.js |
| `postflop_play_as_model` | models.js#postflop_play_as_model |
| `postflop_play_as_model.handle` | models.js |
| `postflop_play_as_model.model` | models.js |
| `postflop_play_as_model.player` | models.js |
| `postflop_play_as_model.aggressor` | models.js |
| `postflop_play_as_model.streets` | pagesettings.js#streets |
| `postflop_play_as_model.off` | models.js |
| `postflop_play_as_model.accuracy` | pagesettings.js#accuracy |
| `postflop_play_as_model.max_iterations` | pagesettings.js#max_iterations |

