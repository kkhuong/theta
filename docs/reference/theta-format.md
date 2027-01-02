# The fields of a `.theta` file

Every field of a postflop file, of two players and of more, and of a hand before the flop with its meaning and unit, and the summary and header that all four kinds share. How a file is opened, solved on and refused: [saves.md](saves.md). (Reports: not listed yet.)

**Units.** `chips`: the chips the spot was given in. `% of the pot`: the pot before the bet. `value`: chips, or with tournament payoffs the unit the prizes were given in. Lists "by player" are in the order the players act after the flop (two players: OOP, IP); "by seat" are the table's.
Null: there is none, or it is not known.
Amounts typed are kept as the number they are (the shortest text that reads back to it): a third of a blind too (100/3 is 33.333333333333336 in `inputs`, for any number of players; the table under `payoffs` has the amounts as they are counted, 33.333333). A file made
from an `.hrcz` has the amounts of that file, which keeps whole hundredths of a chip (one that Theta wrote: the parts the hand was counted in): a third is 33.33 there, whatever was once typed, and nothing in the file can say that it was rounded. A bet in a line of play has the decimals it needs, six at most; there is one way
to write a line, and another (`b30.0`, `x--b30`) is refused.

## The header (64 bytes, little-endian)

| Bytes | What |
|---|---|
| 0 | "THETASAV" |
| 8 | version (u16): 3 |
| 10 | kind (u16): 0 before the flop, 1 after it (two players or more), 3 report (2: until 2027-01-02 of three players and more, refused) |
| 12 | length of the summary (u32) |
| 16, 24 | the directory: place, length (u64) |
| 32, 40 | the user's notes: place (u64), length (u32); 0: none |
| 44 | 16 bytes of zeros; anything else is a newer file |
| 60 | CRC-32 of bytes 0 to 59 and the summary |

The notes are one zstd frame of JSON: `text`, `tags` (a list), `tournament` (null, or `name`, `buy_in` with `amount` and `currency`, `entries`, each as the user typed it or null). No answer depends
on them, they can change without a solve, and what a newer Theta keeps there is written back as it is.

## The summary (all kinds)

For lists of many files: read without unpacking a number. Nothing opens a file by it.

| Field | What |
|---|---|
| `kind`, `players` | "postflop", "preflop", "report"; how many |
| `poker_game`, `betting` | "holdem", "no_limit": as in the list |
| `stacks`, `effective_stack` | by player, chips behind (null where only one stack was given); the second largest |
| `table_stacks` | by seat, chips |
| `big_blind` | chips: what a chip is worth, also under chip EV; null: nobody named it |
| `ante` | chips, 0: none; always a number. A player's, or the big blind's for the whole table |
| `positions` | by player ("BB", "BTN"); never a name that could be a person's |
| `board`, `pot` | cards in a row, "none" before the flop; chips |
| `payoffs` | `model` ("chip_ev", "icm", "fgs", ...), `fgs_depth` (hands), `bounties` (yes or no) |
| `contents`, `storage`, `iterations` | as below |
| `saved_on`, `writer` | day (UTC), program |
| `id`, `from_preflop` | the solve's id; the id of the saved hand its ranges came from, or null |
| `line_before_the_flop`, `pot_type` | as the spot gave them |
| `accuracy` | `gains`: by player, what playing the best response gains (value). Two players: `exploitability_pct_of_the_pot`, the mean gain. Three and more: `largest_gain` (value), `largest_gain_pct_of_the_pot` |

## The game: `settings.inputs`

The spot is built from this and nothing else. One list for any number of players, of one Rust type (`theta-study/src/spots/resolved.rs`): every field is there, null where there is nothing.

| Field | What |
|---|---|
| `version` | 1: of this list itself, wherever it lies |
| `poker_game`, `betting` | the cards: "holdem"; how bets are made: "no_limit". One value each today; a file with another is of a game this Theta does not solve, and says which, before anything else of the list is read. In the `fingerprint` |
| `small_blind`, `big_blind` | chips, for any number of players and every payoff: what a chip is worth, so that a file opens in its own unit. No answer under chip EV or ICM depends on them: they are not in the `fingerprint` (two files of one game may name others). FGS and the continuation model play the next hands at them: there they are in it |
| `blinds_given` | true: the call, or its cash game, named the blinds; false: the program filled in 0.5 / 1, and what a chip is worth is not known. Words only, not in the `fingerprint`: where it is false, `tournament` states nothing in big blinds, and `settings.spot` names no blinds |
| `ante`, `ante_type` | for any number of players and every payoff: `ante`: chips, 0 for none; never null: a file without it is not written, and refused when read. It is what each player posts with "every_player", one amount for the whole table with "big_blind_ante_first" and "big_blind_blind_first", which the big blind posts before or after the blind. `ante_type` is null where nobody said it: with an ante above 0, now or at FGS's next level, a list without it is refused (`game.table` of a hand before the flop has the same names). Its chips are in `pot` already. As the blinds: no answer under chip EV or ICM depends on it, and there it is not in the `fingerprint`; FGS and the continuation model play the next hands with it: there it is |
| `dealt_in`, `seats` | how many were dealt in, those who folded too (null: nobody said); by player, the seat's name ("BB", "BTN"; null: not all are known). Words: the lists by player are in the order they act already, and neither is in the `fingerprint` |
| `tree.board`, `.pot`, `.stacks` | cards; chips; by player, chips each can still put in. Of two players the smaller of the two for both, of more each player's own |
| `tree.bets` | by player, then flop, turn, river: `bet`, `raise` (% of the pot), `reraise` (a list per later raise, the last repeating; empty: as `raise`), `donk` (null: as `bet`), `allin` (always offered) |
| `tree.bets_and_raises_per_street` | the first bet counts as one |
| `tree.allin_threshold` | a bet that leaves less than this fraction of the pot behind becomes all-in (the fraction of the pot to the nearest millionth of a chip; `allin_commit` too) |
| `tree.allin_commit` | flop, turn, river: a bet of at least this fraction of the player's chips behind becomes all-in; 0: off |
| `tree.chip_unit` | bets are multiples of it, chips; 0.0001 or more |
| `tree.caps` | `max_bet` (one bet or raise), `max_bet_total` (a player's bets on a street), `bet_increment`, `min_bet`: chips; `max_raises`: a street |
| `tree.runout_rules` | other sizes on some cards: `street`, `cards` (null: any), `line` (without its cards; null: any), `spr` (from, below), `bets` by player (null: as the tree's). Of two players: with more this Theta refuses them |
| `tree.sits_out` | by player: can only fold at the first decision. This Theta plays it with three and more |
| `tree.parts_of_a_chip` | amounts are counted in 1/100, 1/10,000 or 1/1,000,000 of a chip; under chip EV also in a whole fraction of those (300 where bets go in steps of 1/3). Of two players always 1,000,000 |
| `hands` | by player: pairs of a weight (above 0, 1 at most) and the hands that have it, by name |
| `invested` | chips put into the pot before the board that count against each other, which say who can win which part of it (docs/reference/multiway.md): `by_player`, without the ante a big blind pays for the table, and `folded`, what is known of the players who folded. What else is in the pot is the main pot's. Null but where a player's stack is 0. A file that has such a player and null, and does not show equal amounts (`payoffs.stacks` less `.behind`), was solved with this player winning the others' side pot too (until 2026-12-29), and is refused |
| `rake` | `fraction` of the pot, `cap` (chips), `on_folds` |
| `payoffs.behind`, `.stacks` | every player at the table, chips: behind, and with the player's share of the pot (three and more: what `invested` says; not said, as with two: an equal share each) |
| `payoffs.seats` | by player: the place in those lists |
| `payoffs.moving_button` | of the next hands (their blinds and ante are the spot's): how the button moves |
| `payoffs.parts_of_a_chip` | amounts are counted in 1/100, 1/10,000 or 1/1,000,000 of a chip, as the file says and not as a new spot is |
| `payoffs.model` | `name`, then its own: `payouts` (first place first, the user's unit), `bounty` (`amount`, or `bounties` by seat and `factor`, the share paid out), `other_stacks` (chips), `other_bounty`, `method` ("hrc", "de": what the solve ran with), `method_chosen` ("auto": Theta's rule gave it for this field, "by_hand": somebody chose it; not in the fingerprint); satellite: `seats`, `seat_value`, `extra`, `target`; FGS: `depth`, `depth_3way` (hands), `next_level`; continuation: `players`, `steps`, `max_active` |
| `bunching` | `folded` (per folded player, as `hands`), `method`, `counted`: `groups_of` players exactly, or `deals` dealt hands |

## Three and more players

The same list, built by `theta-api/src/postflop/multiway/inputs.rs`. What is not as above:

| Field | What |
|---|---|
| `inputs.rake.on_folds` | true: a pot won by a fold is raked too. This Theta knows no other |
| `inputs.bunching.method` | "marginal", always |
| `settings.target` | `accuracy_pct`, `max_iterations`, and `accuracy_of`: "largest gain" (the solve stops when every player's gain is within it; under a tournament model it runs its iterations out); `check_every` (iterations), `spike_guard` and `spike_grace` (more iterations where a last iterate spikes at the end), `mccfr_samples` (deals per iteration and player, for "mccfr"), `evaluator` (how a showdown is counted: one answer). A solve that goes on goes by them where the call names nothing |
| `settings.results` | `ev`, `mes`, and `largest_gain` |
| `storage` | "f32", "low_memory" (f32 without averages) or "16bit". `dead_rivers` is false, `trusted_read` "none", `incentives` empty, `method.pruning` false: no solve of three and more has them, and a file that says otherwise is refused |
| `settings.spot` | what was typed, every setting of a call (null: not typed), a choice by its own name (files of before 2026-12-30 may have another word a call takes for it, "dcfr_plus" for "dcfr+": it is read as that); the players' names and how it runs are read from it, nothing of the game |
| `settings.locks` | the nodelocks as given: `line`, `player` (place by player), `strategy` (by action: a range, or 1326 weights), `combos` (null: the hands the strategy names), `until_iteration` (null: to the end). As they hold, they are in the records; a file whose records have other nodelocks than these is refused. An answer gives `player` by name, as a call does |

Side pots are not in the file: they follow from the stacks and what each player put in (before the board: `inputs.invested`), by one rule for any number of players (`PayoffModel::end_state`, checked for 4 to 9 players against a count of
its own: `theta-postflop/tests/side_pots.rs`).

**What is refused.** More than 300 raises on one street (raises by a sliver of the pot with no limit); both for two players and more. More chips together than 2^53 parts of a chip (three and more, and every table with prizes); one amount above 1e12 chips (two players).

**How many players.** The format has no limit of its own; a tournament table in it holds 10. This Theta solves and opens pots of 2 to 4 (`inputs::SOLVES`). A file of more is read and summed up,
and opening it says that this Theta does not solve so many, not that it is damaged.

## Which solve it is (all kinds)

| Field | What |
|---|---|
| `id` | 32 letters (128 bits), made when the solve is first saved. The same in every file of it: solved on, nodelocked (`settings.locked` and `changes` tell those apart), its strategies alone, under another name. Another for a solve from the start, also of the same game: what two files have in common as games is the `fingerprint` |
| `from_preflop` | null, or the saved hand before the flop the spot was made from (`bunching.from_preflop`): `id` of its file, `line`, `fingerprint` (null where it has none). It opens nothing: a hand that is gone is no fault. Null for ranges typed or from another program |

## How it was solved and what it is worth

| Field | What |
|---|---|
| `fingerprint` | SHA-256 of the game as built, its board too (saves.md): one recipe for any number of players, and one spot has one, whichever of Theta's solvers built it (`theta-postflop/tests/betting_rules.rs`). The rake in it, for any number of players: the fraction (f64), the cap in whole millionths of a chip (i64; no cap, or one of 1e9 chips and more: the largest i64), one byte 1 where pots won by a fold are raked; 17 zeros without a rake. Then the list: everything in `inputs` that changes an answer and is not in the game as built (saves.md, "The fingerprint") |
| `storage`, `written_as`, `precision`, `contents` | what the numbers were solved in; what lies on the disk; "f32" or "strategy16"; "full" or "strategy" |
| `players` | how many are in the pot |
| `isomorphic`, `suit_twins`, `dead_rivers`, `compressed` | suit twins left out; "equal": twins were kept alike while it solved; rivers no hand can tell apart merged; 16-bit rows |
| `method` | what a solve that goes on goes by, never what is automatic that day. `algorithm`: a variant of CFR by the name `cfr_variant` takes ("dcfr", "dcfr-g4": averages weighted by t^4; "dcfr+", "pcfr+": regrets kept at 0 or above; ...), or one of Pio's by the name `algorithm` takes ("pio_auto": its own choice). `pruning`: regrets far below 0 are left out for a while. `answer`: "average", or "last iterate" where no averages are kept. `random_state` ("mccfr", three and more; else null): where its generator stands, 16 hex digits: xorshift64 (`a ^= a << 13; a ^= a >> 7; a ^= a << 17`), from 0x2545F4914F6CDD1D for a new solve |
| `checks` | what the solve measured at its regular checks since the game last changed, so that one that goes on judges a spike as if it had never stopped: `accuracy_of` (as in `settings.target`); `counted_from`: the iteration from which such a solve counts, for where its looks are and how the error falls: 0, or for two players where the clock stood when the game last changed (a nodelock sets it back to 10); null: nothing solved since; `made`: a list of `iteration` (the game's) and `pct` (% of the pot), in order |
| `iteration`, `averaging`, `averages_restart` | iterations done; the power of t the averages are weighted by (null: none such); whether they start again |
| `trusted_read` | "none", or `hero` (place by player), `trust` (0 to 1) |
| `incentives` | per decision `line` and `per_action`: chips added to each action |
| `settings.results` | `ev`, `mes` (EV of the best response), by player, value; `exploitability`: the mean of `mes` - `ev`. Measured again on opening and compared |
| `settings.pot_worth` | null (chip EV), or `won_by`: by the player who takes the pot with no more chips put in, then by player, what each has then (value); `all_in_won_by`: the same with everybody all-in, which shows a bounty (three and more: the others tie for what the winner cannot win). Two players: before rake; three and more: after it, at a showdown. Compared on opening: a difference over a millionth is said |
| `settings.locked`, `.held` | lines of the decisions nodelocked; of those held as they were |
| `settings.locked_by_commands` | lines of the decisions locked by a PioSolver command only (`lock_node`, `lock_line`, `combo_lock_node`); the locks themselves are in the records, as every nodelock. A file whose records have others than `locked` and these name is refused |
| `settings.played_as_model` | `{"player": "OOP", "fit": "folds", "name": "..."}`: the player whose decisions a player model holds (they are among `locked_by_commands`) and how its numbers were fitted (`folds`, `ev` or `scale`, docs/reference/models.md); null: no model. `name`: what the model is called ("player model": it has no name), never where it came from. |
| `settings.stale` | null, or why the numbers are not yet solved after a nodelock |
| `settings.ladders` | exploit ladders with their results, as `postflop_ladder` answers |
| `settings.target` | of the last solve: `accuracy_pct` (% of the pot, or of what it is worth), `accuracy_of`: "largest gain" (the solve stops when every player's gain is within it) or "mean gain" (when the mean of the two is: by choice, and Pio's algorithms), `max_iterations`, `time_limit_s`, `reached_pct` (where it ended, by that rule; null: no iteration was done, or a lock of Pio's commands makes the number say nothing); `check_every`: iterations between two looks at the accuracy, or `part_of_those_done` within `least` and `most`; `check_timing`: "predict" (looks before the target can be met are left out) or "fixed"; `spike_guard`, `spike_grace` (more iterations, as a part of the limit, where a last iterate spikes at the end). A solve that goes on goes by all but the time limit where the call names nothing. A file without `accuracy_pct`, `accuracy_of` or `max_iterations` is refused |
| `solved_with`, `changes` | per stretch the program, kind of machine, `algorithm`, iterations, seconds; every change of storage, device or algorithm and the iteration it came at; `strategies`: a decision solved on by itself |
| `may_be_passed_over` | names of settings an older program may leave out: they change no answer |
| `needs` | names of what a reader must have to read the file rightly (none yet) |

**Words for a reader, which open nothing:** `game` (the game again, for programs that do not know `inputs`), `tournament`, `layout` (how the numbers lie, with the names of the hands; their order is checked), `writer`, `settings.spot` (what was typed, to fill the form).

## A decision's numbers

One record for any number of players (`theta-postflop/src/decision_numbers.rs`), in 32-bit little-endian words: kind, player, actions, hands, flags; then by kind
1: regrets and sums (f32); 2: the scale of the regrets and of the sums (f32), then the regrets (i16) and the sums (u16), two a word, a regret's value `code x scale / 32767`, a sum's `code x scale / 65535`;
3: the average strategy alone (u16, parts of 65535). Each is `actions x hands`, action by action.

**In the sums' place of a last iterate**, which keeps none (`method.answer`), stands what gives its answer: in kind 1 the regrets with those below 0 as 0, and so in a file of the compact storage without averages and of two players'
16-bit rows without sums, which are both written as kind 1; in kind 2 (three and more) the strategy itself, `code / 65535`, with the scale 1.

**Packing.** 16-bit numbers lie two to a word, the first in the lower half; of an odd count the last word's upper half is 0, and the next list begins with a new word. A bit per hand: 32 to a word, the first hand in
the lowest bit, the last word filled up with 0.

Then what the flags say, in this order:

| Flag | What | Players |
|---|---|---|
| 1 | the whole node is locked (nothing follows) | two |
| 2 | a nodelock: its strategy (f32), a bit per hand | any |
| 4 | the predictive variants' predictions (f32) | any |
| 8 | the adaptive step's sums (f32, 2 x hands) | any |
| 16 | the free player of a trusted read: his regrets and sums (f32; in kind 3 his strategy, u16) | two |
| 32 | hands that do not learn, a bit per hand | two |

A flag that is not here is a newer Theta's, and the file is refused. So is a regret that is no number, and a sum below 0.

## Where the numbers are

**The directory** is one zstd frame, at the place the header names. Unpacked, little-endian, one after the other without gaps:

| Bytes | What |
|---|---|
| 4 | length of the words (u32) |
| that many | the words: the JSON object this page describes |
| 16 for each of `chunks` | where the chunk begins in the file (u64), its length there (u32), its length unpacked (u32) |
| 14 and the line, for each of `decisions` | its chunk, where its record begins in the unpacked chunk, the record's length (u32 each), the length of its line (u16), the line (UTF-8, empty at the root) |

(A hand before the flop has its tree between the words and the tables.) Decisions are in the order of a walk that goes down the first action first, a deal's cards in their order; a record never spans two chunks.

**A chunk** is one zstd frame of records laid as byte planes: of n words, first the lowest byte of every word, then the second byte of every word, the third, the highest. Word i is made of the bytes i, n + i, 2n + i and 3n + i.
Both frames carry zstd's checksum.

## A hand before the flop: `settings.inputs`

The hand is built from this list and nothing else: a new solve makes it and is built from it, a file opens from it, `hand_config` turns it into the call that solves the hand again (`theta-save/src/inputs.rs`, `setup.rs`). Every field is there, null where there is nothing; one left out
or unknown is refused by its name. Lists of players are by seat in the order they act before the flop, the big blind last, 2 to 10 of them; nothing counts to a fixed number of players. A pair is [two in the pot, more than two].

Filled in by: **C** the call, as it is; **D** a default of Theta's where the call says nothing (written down, so a later default changes no file); **T** worked out by Theta.

| Field | What | By |
|---|---|---|
| `version` | 1: of this list | T |
| `poker_game`, `betting` | the cards: "holdem"; how bets are made: "no_limit". One value each today; a file with another is of a game this Theta does not solve, and says which, before anything else of the list is read. In the `fingerprint` | T |
| `algorithm` | "monte_carlo"; "fictitious_play", "cfr_plus": the enumerated engine (every deal counted), whose numbers are under `enumerated` below | D |
| `table.stacks` | by seat, chips, before blinds and antes | C |
| `table.big_blind`, `.small_blind`, `.ante`, `.splash` | chips; `splash`: dead money in the pot before the deal. An ante of null is refused | C; D: `splash` (0) |
| `table.ante_type` | "every_player"; the big blind for all: "big_blind_ante_first", "big_blind_blind_first" (which of the two is paid first by a short stack). Null where there is no ante, now or at FGS's next level, and nobody named the big blind for it; with an ante, null is refused | C |
| `table.straddle` | "none", "single" (first seat, two big blinds), "double" (first seat two, second four), "button" | D |
| `table.dead_small_blind`, `.moving_button` | nobody posts the small blind; how the button moves (the next hands of FGS) | D |
| `table.parts_of_a_chip` | the hand is played in 1/100, 1/10,000 or 1/1,000,000 of a chip, the coarsest that holds the amounts and was fine enough for the big blind when the hand was solved (USAGE.md, Conventions). The file decides, not the program that opens it; its settings solved as a new call name it (`parts_of_a_chip`) where a new hand is counted otherwise. What no millionth holds (a third of a blind) is played at the nearest: typed in blinds and in chips it is the same tree, but the two solves part after enough deals as two seeds do, and meet again as they converge | T |
| `table.bet_caps` | before, after the flop: `max_bet` (one bet or raise), `max_bet_total` (a player's bets on a street), `bet_increment`, `min_bet`: chips; `max_raises`: a street, after the opening bet. Null: none | C |
| `payoffs` | `name`, then its own. "chip_ev": `rake` (null, or `fraction` of the pot, `cap` in chips, `taken`: "every_pot", "at_a_showdown", "at_a_showdown_or_after_a_3bet"). "icm": `payouts` (first place first, the user's unit), `bounty` (null; "knockout": `amount`; "progressive": `bounties` by seat, `factor`, the share paid out). "mtt_icm": also `other_stacks` (chips), `other_bounty` (of each of them), `method` ("hrc", "de": as used), `method_chosen` ("auto": Theta's rule gave it for this field, "by_hand": somebody chose it; not in the fingerprint). "milestone": `seats`, `seat_value`, `extra`, `target` (chips). "fgs": also `depth`, `depth_3way` (hands), `next_level` (null, or `at_depth`, `big_blind`, `small_blind`, `ante`). "continuation": `players`, `steps`, `max_active` | C; D: `taken`, `factor`, `method`, both depths, the three of "continuation" |
| `tree.before_the_flop` | how the tree was grown. `type` "push_fold", "simple", "general" with every setting of `nash`'s `tree` by its name there: sizes in the call's notation, `preflop_allin_threshold` (% of the effective stack from which a raise is all-in), `preflop_add_allin_spr` (stack to pot), `allowed_flats_per_raise` (against limps, opens, 3-bets, ...), `caller_extra` (share), `seat_sizes`. "script": a tree script, whose text is the user's and not in the file; "hrc": a file of HRC's | C, D |
| `tree.after_the_flop` | `type` "off", "basic", "general" with every setting of `nash`'s `postflop` by its name there, the common ones under `rules`; "script", "hrc" | C, D |
| `tree.players_in_a_pot` | 2 to the number of players: more must fold | D |
| `tree.folds_beside_a_check` | by street, what a player who may check is offered besides: "none", "fold", "fold_once" (and never again), "fold_then_checked_down". Null: a file of HRC's | D |
| `start` | null: from the deal on. Else a calculation from a later street: `board`; `line`, the actions before it with the cards ([saves.md](saves.md), "A line of play"); `hands` by seat, who folded too: pairs of a weight (above 0) and the hands that have it, by name; null: any two cards | C |
| `card_groups` | null: the 169 hands on every street. Else `by_street` (flop, turn, river): `made_by` "table" with its SHA-256 (`table`), "perfect", "strict", "balanced", "relaxed", "relaxed_canonical", or "off"; and `checksum` | D |
| `folded_cards` | "dealt": everybody has cards. (Enumerated engine: "drawn" from the folding ranges, "in_the_deck") | D |
| `flop_values` | null: a flop is worth what the tree plays. Else "realization" or "leafnet" (`type`): `rounds`, `round_iterations` (deals), `nodelocks_in_rounds`, `flops`, `bets` (% of the pot), `min_bet` (the smallest bet of the flop solves and with it no-limit's smallest raise, in big blinds; left out where there is neither, as in every file from before 2026-12-30), `target_pct` (% of the pot), `accuracy_of` (as in a postflop file's `target`; left out where it is "mean gain", so that Theta from before 2026-12-28 opens the file), `max_iterations`, `min_frequency` (share of the deals), `floor` (weight), `damping`, `max_spots`, `smooth`, `average`, `icm`, `tournament`, `three_way`, and the leaf `nets` (null: none): `of_two` (null, or `name`: "chip", "tournament", "icm", and `fingerprint`), `of_three` (the same; `name`: "chip") | C, D; `nets`: T |

**The tree itself is in the file** and is what opens, with branches added since. Each end says the street it is on (its `street` byte: 16 and the street, 0 to 3; 255: not known, a hand from an `.hrcz`): the actions do not tell where the last streets are dealt without a decision, and a rake that asks for a flop needs it. It is in the fingerprint; `tree` says what it was grown from. **Trust the read** and player models are for the enumerated engine: `enumerated` below.

**The checksum of the card groups.** A strategy is kept by the number of its group: other groups under the same numbers would give every number to other hands. A table's name is the SHA-256 of its numbers in HRC's layout (per canonical board in ascending order the group of each hand without a
card of the board, 16 bits, little-endian), checked when it is loaded; `checksum` (a calculation from a later street) is the SHA-256 over every street from the first on, every board that can come (later cards ascending), every player who can still act and every hand: the group, 32 bits, little-endian, -1 for
a hand the board blocks. A file made with others is refused in words. The tables Theta ships stay for ever.

| Beside `inputs` | What |
|---|---|
| `settings.fingerprint` | SHA-256 of the hand as built and of what the list says beside: payoffs, card groups, `folded_cards`, `flop_values` ([saves.md](saves.md)). A file made from an `.hrcz` has it too; null is refused |
| `settings.method` | `sampling` ("plain", "explore", "pruned"), `boards_per_showdown`, `seed` (of the call that made the hand): how it is dealt on unless the call says otherwise. `updates`: of all decisions so far, mixed into the seed so that going on deals new hands ([saves.md](saves.md), "Random numbers"). A hand made from a file of HRC's, which says none of it: as a new hand's. Null: the enumerated engine |
| `settings.stale` | null, or why `state.eqpost` is not of the strategies as they are: nodelocks, strategies or actions changed, a reset, or deals below one decision only, and nothing dealt over the whole tree since. The next deals make it null. The enumerated engine works its EVs out anew: always null |
| `settings.accuracy` | what was measured of the strategies; left out: nothing (files of before 2027-01-01 never have it). `learnt_from` and `deals_each` (deals of the solve, and new ones for each player), `gains` by seat (`at_least`, `error`, `at_most`, unit of `state.eqpre`), `decisions`: for each that is not rare its `line`, how often it is `reached`, `visited_enough`, and `moved` (`points`, `ev_noise`; null: not known). An older Theta refuses the field in words |
| `settings.rare_spots` | the last pass over the rare spots, or null: none ran, or the hand was reset since. `seed` (of its random numbers), `deals_each` (aimed at each decision), `under_visits` (it took the marked decisions with fewer visits), and how many decisions it `finished`, `refused` (the ranges there never fit together) and had `left` when it was stopped. The enumerated engine: null |
| `settings.hrc` | the hand in HRC's words (`settings.json` of an `.hrcz`), to write one from this file and for the app's form: the same hand as `settings.inputs`, held to it by `settings.sha256` |
| `settings.sha256` | of `settings.inputs`, `settings.hrc`, `state` and, where it is there, `settings.accuracy`, no order of names in it: a word of them changed alone is refused |
| `state.eqpre`, `.eqpost` | by seat, value before the hand and as the last run sampled it (null: nothing was ever sampled over the whole tree; `settings.stale` says where it is of earlier strategies). Chip EV: chips times `parts_of_a_chip` / 100 (so chips, for a hand counted in 1/100); else the prizes' unit. The values at the ends, the regrets and the sums of values are in the same unit: plain chips would move one end in eight by a rounding of the single precision they are stored in. `eqpre` and the ends are compared on opening: a difference over a millionth is said with both numbers, and the file's stay |

**A hand that learnt nothing** at a decision (dealt once at most) has no strategy there: its sums are all 0 or all equal to the last bit (after the flop of a whole hand, kind 25, its regrets are all 0), in 16 bits its fractions are all 0; a strategy that takes its actions equally often is therefore written one part in 65,535 off there. Nothing else says it, and no reader may show it as every action equally often. How often a decision was updated is the first of its
numbers, in 16 bits too: with the strategies on the way there it says whether a rare spot is solved.

**The numbers of a decision** are in single precision. A row that resets have made smaller than that holds (each scales what was learnt by 1e-20) is written larger, by a power of two: only the proportions of such a row mean anything, and one new deal outweighs it.
A row's regrets go with their weight. No other kind of file narrows its numbers: a postflop file has them as the solve's storage holds them, `enumerated` in double precision, and strategies in 16 bits are fractions of each hand's own total.

**The values of FGS's next hands** (`next_hands`, at the top of the file's words; absent: there are none, or an older Theta wrote the file). What every hand that can follow this one is worth to each player, to the bit, as the solve had it: opening the file simulates none of them again.

| Field of `next_hands` | What |
|---|---|
| `at`, `length`, `unpacked`, `hands` | the place of its zstd frame (behind the chunks), its bytes there and unpacked, how many hands |
| `worked_out_from` | all that the values depend on: `method` (the number of the way they are worked out, `theta_preflop::fgs::known::METHOD`), `parts_of_a_chip`; in those parts `stacks`, `big_blind`, `small_blind`, `ante`, `next_level`; `ante_type`, `straddle`, `dead_small_blind`, `moving_button`, `bet_caps`, `payouts`, `depth`, `depth_3way` |
| `sha256` | of `worked_out_from` as it is written there, then of the unpacked frame |

The frame, per hand in 64-bit little-endian words: players, 1 where nobody posts the small blind, the number of words of the bounties; the stacks (i64, parts of a chip); the bounties (f64: none, one amount, or one per seat and the factor); the values (f64). As byte planes: every first byte of the words, then every second, ...
Only the hands right after this one are there: nothing asks for a later one once they are known. They are used where `worked_out_from` is what this Theta would work them out from, whatever computed them (processor or GPU); else, or where they are damaged, they are worked out again and `file_info.notes` says so and why.
A file without them opens as ever and has them once it is saved again. An older Theta opens a file with them, names the field (`file_info.not_known_here`) and works them out. A viewer save and an `.hrcz` have none.

**A hand of the enumerated engine** (`enumerated`, at the top of the file's words; absent: a hand of the Monte Carlo engine). List, tree, fingerprint, summary, notes and `next_hands` are those of every hand before the flop; no node
has a record. All numbers of the solve lie in frames of their own in double precision: such a file answers as the solve did and goes on as if it had never been closed, to the bit.

| Field of `enumerated` | What |
|---|---|
| `iterations` | done, also those before the file |
| `seed` | of the call that made the hand: a later step that goes over to "cfr_plus" draws by it unless it names one (what "cfr_plus" draws next is in the numbers) |
| `accuracy` | `gains`: by seat, what the best response gains (unit of `state.eqpre`); `largest_gain`; `accuracy_of`: "largest gain". A solve of this engine runs its iterations out: there is no target |
| `nodelocks` | words: `line` of each decision with a nodelock, `actions` by their place. The locks themselves are in the numbers |
| `trusted_read` | null, or `trust` (0 to 1) and `seats` (places in the list). The reads and the free strategies are in the numbers |
| `player_models` | null, or what the answer says under `models`: per seat `kind` and evidence, per decision what was used. `model` is its name ("player model": it has none), never where it came from |
| `at`, `frames` | the place of the first frame; per frame its length and that unpacked: a million bytes of 64-bit little-endian words as byte planes, one zstd frame each |
| `sha256` | of the list, the fingerprint, `state`, the words above and the frames: a setting changed alone, or another hand's numbers, are refused |

`state.eqpost` is each seat's EV. The order of the words is that of `theta-preflop/src/nash/state.rs`, which writes and reads them in one walk: the algorithm's own state (iteration, step or decay, the generator of "cfr_plus"), the trusted
read, then node by node, each before its children: of a decision its strategy, nodelocks, step state or regrets, read and free strategy, the folded players' weights; of an end its values, the running sums of how often it is reached and
the folded ranges its table was made from (at a three-way showdown: of the folders and of the three players, with the iteration and how finely the shift was measured). The sums are stored because every iteration adds its changes to them: added up again from the strategies they differ in the last bits. Opening compares the ends, the starting values, the EVs and the
gains with what this Theta works out; a difference over a millionth is said with both numbers, and the file's stay. A file with a tree script's tree opens; the script is not in it.
Such a file has one precision. An `.hrcz` cannot hold it, and operations that walk the records of a Monte Carlo hand (`line_stats`, `bunching`, self-play, a postflop calculation) refuse it by name; `load`, live sessions, `pio_export`, `json_export`,
`convert` to `.theta`, `hand_config` and `bubble_factors` read it. The continuation model's table is worked out again on opening (it follows from the list).

## What cannot be changed later

A new field, model, storage or kind can always be added. A new program gives a file without it the value it had when there was none, written down in the reader and not taken from the defaults. What an older program does with a field it does not know:

| Where | It |
|---|---|
| at the top of the file's words, and in `settings`, `target`, `results`, `pot_worth`, `method`, `layout` of a two-player file: a new measured result, say each player's chance of a seat | opens the file and names the field (`file_info.not_known_here`); a file it saves is without it, and the save says so (`warnings`) |
| `inputs` (also before the flop, with `settings.method`) | refuses the file by the field's name: another game |
| the call's settings (`settings.spot`; 3+ way: `settings`) | refuses it by its name, but for those on `may_be_passed_over`, which it names |
| anything named in `needs` | refuses the file by that name |
| a part of a decision's numbers, bytes left over in a record, bytes of the header | refuses the file |
| the summary; inside `game`, `tournament`, `solved_with`; `settings.hrc` of a hand before the flop; the parts of a report | says nothing: what has to be known there goes on `needs`(`a_field_that_would_be_passed_over_in_silence_is_decided_on` fails until a new name there is decided on; a report's rows are not looked at). A file of a newer Theta says so once, by its version |

**Every word is a field of a struct** in one module per kind of file, and nothing else looks a word up by its text (`scripts/check-file-words.sh`): `theta-postflop/src/file_words.rs` (the top of a
postflop file), `theta-study/src/spots/contents.rs` (settings, two players), `theta-api/src/postflop/multiway/saving.rs` (three and more), `theta-save/src/inputs.rs` and `enumerated.rs` (before the
flop), `theta-runtime/src/file_notes.rs` (the solve's own words, every kind). They are read by `theta_runtime::words`: a word that is missing, misspelled, of another kind or not one of its few is an
error that names its place and the file. So a field that comes later needs its value for older files put in there before they are read. What passes all the same is on a list with its reasons in the
tests that walk every word: `theta-study/src/spots/words_tests.rs`, `theta-api/tests/words_of_a_file.rs`.

These cannot be added to or changed without a new version, or without old files needing their old reader:

- the header's places, its checksum and what the four numbers of kinds mean (16 bytes are free);
- the frame of the directory and of the chunks (zstd, byte planes), and a record's first five words; new parts of a record need a free bit of `flags`;
- what the fingerprint is made of, and the order of hands and decisions: anything more in it gives every old file another one. A new field of the list is in it by itself where it is not null: null has to be what older files mean. A second fingerprint beside it is possible;
- the meaning and unit of a field that is there: it gets a new name instead;
- the way a line of play is written.
