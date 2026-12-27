# A `.theta` file holds what the solve used, not what was typed (2026-12-26)

Why: a 2-way or 3+ way file was rebuilt from the call plus the program's defaults of the day. A default changed later closes the file (another tree) or, worse, opens it with
other payoffs and no word: with FGS and no blinds given the big blind is a tenth of the pot. The format is to stay as it is after the first public release.

## The rule

`resolve` is the only place that reads a default; `build` reads none. A solve is resolve and build, opening a file is build alone. What is saved is what `build` takes: the tree's settings, the
hands with their weights by name, rake, payoffs (seating, stacks, blinds, model with its depth and method), bunching (folded ranges as weights, method, deals, seed), rules, method of solving.
What was typed stays beside it, to fill the form again.

## What it touches, written before the first edit

- **Who uses it:** every solve (2-way, 3+ way), `load`, `resolve`, spots set aside for want of memory, private copies (ladder, WHY), warm starts, reports (each flop), the solve cache and its keys, My Hands, Play, the app's form.
- **Written twice:** 2-way in `build_and_solve`, `configure`, `set_up_tree`, `Payoffs::new`, `bunching::settle`; 3+ way in `parse` and `solve_with`. The words of a file (`named`) a third time.
- **Silent if wrong:** other payoffs on the same tree (blinds, smallest chip amount, FGS depth, ICM method), other weights, hands in another order. None changes a path, so nothing noticed.
- **Must not change:** any number of any solve; defaults; cache keys (an answer found again); speed and memory of the solve itself (only what happens before it is touched).
- **Which test notices:** `reference.mjs` (below); a program whose defaults are all others opens every file without a difference; each field taken out of a file is refused by its name; each field changed changes the fingerprint.

## Step 1: the record before the change

`node reference.mjs THETA_WEBSITE OUT.json` solves, saves, opens, solves on and saves again, and hashes the unpacked records of both files: every regret and sum of every decision. 240 cases, 120 in each rule set: 37 2-way
spots, most leaving out what the program fills in, 13 3+ way, 4 before the flop, 66 `.theta` files of 25 and 26 December. `before.json`: theta-files-land 40e7c361d, Linux x86-64;
two runs of the same program give the same 240. `--compare BEFORE AFTER` lists every difference. (The hashes hold on one kind of machine: another processor may round otherwise.)

Not in it: a continuation model of three players with its own 60 steps (minutes; 6 steps are), GPUs, threads above one.

## What was done, two players

| Step | Before | After |
|---|---|---|
| a program with every default another opens ten files that leave them out | 10 depend on the defaults, 7 of them read other EVs without a word | the same numbers, also solved on |
| the 240 cases | - | 238 the same to the bit; 2 are preflop hands whose chosen method of tournament ICM was lost on opening (what is shown changed, not the solve) |
| a bonus on a decision that faces a bet on a later street | the file did not open again ("no child 'b32'"), by reading also: the wrong decision where two sizes collide | comes back to its decision |
| a field taken out of a file | filled in by the program | refused by its name (61 kinds of field; each is used by at least one spot) |

With the header (step 7) the 132 cases that open files of 25 and 26 December are refused, as decided; of the 108 spots solved anew 106 are the same to the bit, and the 2 above. The 238 were counted before that step.

## Step 8: players as lists, and what a file says of the ends

| What | Checked by |
|---|---|
| every per-player field is a list by player; `needs`, unknown fields and unknown record parts | `no_field_is_named_for_one_of_two_players`, `a_newer_field_is_named_and_a_need_is_refused` |
| a field an older Theta would pass over in silence | `a_field_that_would_be_passed_over_in_silence_is_decided_on` (fails when a name is taken off its list) |
| `pot_worth`: a lost prize is said on opening, in files of strategies too | `a_file_says_what_does_not_fit_and_decides_its_rules` |
| a spot of HRC's rules from a file, solved on beside a normal solve | the same test: each gives what it gives alone |
| a list of inputs of a later version, also with a field unknown here | the same test: "update Theta" |

## Step 9: what two readers found, and the owner's word that no file of today has to open

| Fault | Now | Checked by (`what_a_file_says.rs` where no other) |
|---|---|---|
| the fingerprint had no board: on a river another board opened with a note, a small file with none | in it: refused | `another_board_is_another_game` |
| two bets could have one name (two decimals; a pot of 0.037 gave `b0`) | as many decimals as needed, six at most; whole cents are written as before | `every_bet_has_a_name_of_its_own_whatever_the_amounts`: pots and stacks with eighths, thirds and sevenths, units from 0.0001 to 1 |
| **the tree**: with fractional chips a bet could end 1e-15 below the stack, and was raised "all-in" again; found by that test. The reference tree always had a margin | the same margin of 1e-7 chips | the same test; the fuzzed reference trees |
| the build read the typed pot, stack and board beside the list | the list's | `what_was_typed_decides_nothing` |
| a solve that goes on took the algorithm from the call's settings, or today's automatic one | the file's `method` | `a_solve_goes_on_by_the_method_of_its_file` |
| sizes of -50%, weights of 1e30, 0 deals were solved | refused | `a_spot_that_cannot_be_is_refused_before_it_is_solved` |
| rake, ranges or tree changed by a raw command: the saved file never opened | refused at the save | `a_spot_a_raw_command_changed_is_not_saved_as_the_one_before` |
| stacks elsewhere and a satellite's target were in the engine's units for amounts finer than cents | chips | `amounts_of_the_field_are_chips` |
| storage, averages, contents and the like were guessed where a file did not say them; a flipped version bit read as "an older file" | refused by name; damage | `damage_and_newer_names_are_told_apart` |

## Step 10: three and more players

One list as for two (`multiway/inputs.rs`): a call is filled in once, a solve and a file are built from the list. The old parse and build is gone; the table, hands, rake and folded players are the same
code for both. 106 of the 108 spots are the same to the bit, the 26 of three and four players among them.

Found on the way: DCFR+ was written by a name nobody could read back (this comparison); the folded players' tables were built for the typed board (`a_file_is_the_game_of_its_list`).
Side pots of 4 to 9 players: 395 ends counted apart from Theta; those left out have a rake rule of hands before the flop, or a player folded who faced no bet.
A list goes to the solve beside the call, never in it: `inputs` typed into `postflop_solve_multiway` won over the pot and hands typed with it, without a word (seen before it was pushed; `a_call_cannot_bring_a_list_of_its_own`).
The settings of a two-player file name the decisions locked by PioSolver commands too (`locked_by_commands`): solved again on another tree, those locks were lost without being named.
The reading of a typed call is a file of its own (`multiway/filled_in.rs`), the only one here that asks a default.
The words of a file are counted before they are read as values (`stored::words`, one reader for all three kinds): a small file with 12 million numbers in its directory took 850 MB under a limit of 300.
A third reader's points: a changed bounty or folded hands opened without a word (`all_in_won_by`; `settings.results` for three and more too); a solve that went on took today's target, checks, samples and guard (`settings.target`); one uncapped rake had two fingerprints; raises of 0.01 % without a limit overflowed the stack, with two players also; every stretch of solving was an entry of its own in `solved_with`, as the free memory was part of it.
A solve that goes on looks at its accuracy as its file says (`settings.target`: `check_every`, `check_timing`, the spike guard; two players too), and a step typed for the first solve holds when it is solved on. A note on opening no longer takes the place of the comparison of the results.
Not done: solving 5 and more; an `averaging` field of its own (`method.algorithm` says it); turns of four players beyond one small file.

## Step 11: one setup for every program

The tree, hands and rake of the list lie in the engine's crate now (`theta-postflop/src/inputs.rs`, three and more `multiway/inputs.rs`), each with one function that checks and builds the game. A solve, a file, the flops of realization and of the
leaf nets' labels (two players and three), the size by which their device is chosen, and Play's turns and rivers all go through it. `scripts/setup_places.txt` has no setup of its own left but the parked `.cfr`; Play before the flop and on it is a matrix
game, no postflop spot, and is listed as that. A program that solves many spots of its own: `resolved::Parts` -> `Inputs::of_parts` -> `Inputs::game`, `save::fingerprint_of` (`a_game_of_the_list_is_the_one_a_call_solves`).

What was compared: `theta-play/tests/setup_bits.rs` (by hand, release, one thread, Linux x86-64), recorded twice before and once after: flops with chips, rake, ICM, a value curve, turn subgames, three players, the devices' sizes, Play's turns and rivers.
The same bytes. Times: no part slower (a flop of 3 s 3 s, Play's river built in 0.02 to 0.04 ms as before; single runs on a shared machine, not a benchmark).

One number changed on purpose: PioSolver's `set_rake` reads 32-bit numbers, so 5 % was 0.05000000074505806 in a two-player solve and 0.05 with three. Theta's kernel has the list's number now: a pot of 100 with 5 % and no cap gives OOP 40.93996487, was 40.93998525.
Raked two-player files have another fingerprint for it. Pio's own algorithms keep Pio's number. The other 106 reference spots are the same to the bit.
Every raked spot whose cap does not bind can move in its last digits like this: the two rakes differ by 0.00000007 chips in a pot of 100, and rounding sends two unfinished solves (20 iterations here, 3 % from the end) different ways.
Solved on, both numbers meet, which is the proof that the new one is no error: OOP after 20 / 200 / 2,000 / 20,000 iterations 40.93996 / 41.93601 / 41.95369 / 41.952748 with 0.05 and 40.93999 / 41.94145 / 41.95360 / 41.952744 with the old number; the last two are 0.000004 apart where the solve is 0.00007 chips from the end.
A spot of Pio's own algorithms is solved with the 32-bit number, so its list says that one (`Rake::as_pio_reads`), and a save compares the game's rake with the list's to the bit: after a `set_rake` through `upi` a file of Theta's kernel was written that never opened (`a_file_opens_with_the_rake_its_game_has`).

## Step 12: the poker game's name

A file said nowhere that it is of no-limit hold'em; a later Theta that also solves PLO could not have told its files from today's. Two fields in every list, in the summary and in the fingerprint: `poker_game` "holdem", `betting` "no_limit" (`theta-runtime/src/poker.rs`).
- Who else reads it: the three readers of a list (two players, more, before the flop) and the three fingerprints. The `.cfr` settings file and the API's calls have nothing new.
- What would be silent: another game's file read as hold'em. So the name is looked at before the list is read, the answer names the game ("This Theta does not solve PLO4") and says the file is whole. A missing name is refused by the field's name.
- What moves: every fingerprint, once. The 108 reference spots are the same to the bit; the 48 files are recorded again.
- Which test notices: `theta-api/tests/poker_game.rs`, for each kind: known, other, missing, and the fingerprint computed from the file's own words.

A reader's finds, the same night: the name was asked for after other words of the file, so a Badugi file with a new action code or a new version of the list was "damaged" or "unknown". `file_notes::needs`, which every file goes through first, asks for it now, and one of the two names is enough. And `postflop_solve_multiway` had `load`, which put a file's numbers into the game of the call: other folded players, other payouts and most other algorithms than the file's were not seen. It is gone; a saved pot goes on by `postflop_load_multiway` alone, as the game its file says.

## Step 13: a program's own spots are refused as a call's are

`resolved::Inputs::of_parts` and `Inputs::game` (for the generator of training data) took what a call refuses. Silent until now: a table with 150 behind under a tree of 200 (the payoffs took a final stack of -50 for 0), players who put more in than the pot has, two ranges no hands can be dealt from, a hand with the weight 1.5, a rake of 150 %. All are refused where the game is built, for two players and for more; the guard (`check-setup.sh`) counts `Spot::game` and `put_on` too.
And a save asks the game that was built, not the settings of the next one: with `upi`, `set_cap 1`, `build_tree`, `set_cap 4` gave a file that did not open.

## Step 14: a file says its ante

The owner: an ante is never guessed. The calls do it since 56bdc25ef; a list does now. FGS, the continuation model and every hand before the flop refuse `ante` null (it was played as 0), and an ante above 0, now or at the raised level, without `ante_type`, by the field's name. `ante_type` is null where nobody said it and nothing is posted: "every_player" stood there, which nobody had said. No number changes. Test: `a_list_that_plays_the_next_hands_says_its_ante`.

Three readers' finds on steps 13 and 14, mended in one commit: what each player put in may be rounded by hand (6.67 three times in a pot of 20; 1 % of the pot); a tree's stack may be two counted parts over what is behind, not a whole bet unit; after a `upi` command that leaves the game as it is the spot keeps its own pot (Pio's text has whole chips, so 10.5 was lost, and `set_pot` gave the file the worth of the next tree's pot); a hand's arguments and a file's words name no payer of an ante of 0.

## Step 15: one fingerprint, one answer

The fingerprint left out what the ends pay and who folded: one spot under chip EV, under ICM and with folded players had one fingerprint and three answers. Everything in the list is in it now but for what is named as left out, with its reason (`theta-runtime/src/answers.rs`, saves.md has the bytes): a field somebody adds later is in it by itself, and null counts as not there, so older files keep theirs.
- What would be silent: a field left out by mistake. So the tests change every field of every list: `every_field_of_a_file_is_needed_and_used` (two players, three and four) fails where a changed file opens with another answer, `every_field_of_a_hand_is_in_its_fingerprint` where a changed hand opens and the field is not on the list.
- A file whose payouts somebody edits is refused now; it opened with a note that the ends are paid otherwise. That note stays for what it is for: a later Theta that computes them otherwise.
- Numbers are read to the last bit in every program (serde_json's `float_roundtrip`), as the hash is of their bits.
- What moves: every fingerprint, for the last time before the release. The 108 reference spots are the same to the bit.

After any `upi` command a spot now shows the game that is there, from the game or its list, never from Pio's text (`as_built`), whatever commands went before; and `still` asks for the prizes and the folded players too: Pio's `build_tree` makes a tree that pays chips, which went into an ICM file. The nodelocks of a tree that is gone are off the spot's list.

A last reader's finds: with three and more players a short stack that only calls stood in no decision (`x-x-b100-c` with 50 or 60 behind), so two games had one fingerprint. Every stack and the parts of a chip are in it now, and before the flop the line a later street starts from. The test had asked each field once over all spots; it asks once per payoff model and number of players now, and each stack alone; without the stacks in the fingerprint it fails on that very case. After a raw command the spot's scale and units are those of the game that is there, too: a rebuilt ICM tree counts chips and says so.

And the last of its kind: with at most one player who has chips there is no decision, so the pot of three and more stood nowhere. The pot is beside the stacks now, and the list's own `tree` and `start` are in the fingerprint of every kind of file, so nothing rests on "the decisions show it". The price: bet settings that happen to give the same decisions give two fingerprints.

## Step 16: no file without an ante

The owner: 0 is fine, blank is not. `ante` is a number in every list and summary, under every payoff; a list where it is null is refused by its name (`blinds::of_a_file`), as a call that saves without one is refused before it solves (575169449). A spot in memory may still leave it unsaid: nothing it answers depends on it. The 48 files are recorded again with an ante of 0; no number changes.
