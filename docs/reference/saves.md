# Saves: what a file says and how it is opened

For whoever changes a storage, a tree shape, a default, or what a solve keeps. Written 2026-12-25, after a 16-bit spot solved on the CPU did not open
where its settings led to a GPU: the opener had built the tree it would solve today, not the one in the file.

## The rule

**A file says how it was built. Opening builds that, puts the numbers in, checks every decision's shape, and only then does what today's settings
ask for, or stays as it is and says why.** No opener works out the tree or the storage from the settings, the device, the tuning file, or the
memory of the machine it runs on.

**A file is opened on another person's computer.** Users share them. So nothing of the writer's machine or person goes into one (no path, device, thread
count, memory limit, user or computer name, no time of day), and an older file that has such a thing is opened without it. Arguments that name a file go in as what the
file held (`inputs::resolve`); `inputs::without_paths` then takes the names themselves out, on the way into a file and out of an older one. The device, the threads and the memory are
the reader's: `postflop_load` takes a `device`, and without one a solve that goes on runs where a new one would.

No path, serial number, user name or computer name is ever written into a `.theta` file.

**Everything in a `.theta` file is named**, also where it is today's default: opening a file asks no default of the program. A two-player file holds what the spot was BUILT FROM (`inputs`, below), not the call that led to it; a solve is built from the same thing. A hand before the flop too ([theta-format.md](theta-format.md)). (3+ way
files and the settings beside a `.cfr` still hold the call: "Not done yet".) The meta's `game` says it in words; `storage` is what the numbers were solved in, `written_as` what lies on the disk.

**Files from before the first release do not open** ("saved by a Theta from before the first release: solve the spot again"), and every release was to open every file since the first public one (the owner, 2026-12-26). The format is not frozen yet, though (the owner, 2026-12-29):
**files of 3 and more players with the bet sizes of before 2027-01-01 are refused** (they had a form of their own), **so are files of two players that give seats and hold one player's own sizes as `oop` or `ip`** (they stand under the seat now), **files that name the rules they were solved by (`rules`, until 2027-01-01: HRC's own or Theta's) are refused**, Theta plays by its own alone; and **files from before 2026-12-29 are refused where they lack what a solve needs to go on as it was**: a hand before the flop without its seed or the streets its lines end on, a solve by `mccfr` without the state of its random numbers. The words say the way out: solve again, or for a Monte Carlo hand by an `.hrcz` made with the older Theta. All other files after the flop open.

| File | It says | Written by | Opened by |
|---|---|---|---|
| `.theta` after the flop: its words, its index, a decision's numbers | `players` and what follows, by one struct (`Words`) for any number of them | `theta-postflop/src/file_words.rs`, `save.rs`, `decision_numbers.rs` | `save::Index`; which operation: `players` |
| the same, two players | reduced or full (`isomorphic`), `dead_rivers`, `storage` (since 2026-12-25), `averaging`, iterations, precision; the settings with the bunching method | `theta-postflop/src/save.rs` (`Index::built` reads it back) | `theta-study/src/spots/opening.rs`, for `postflop_load`, spots set aside, ladders, the solve cache |
| the same, three or more | `isomorphic`, `storage`, `averaging`, iterations, precision; the settings | `theta-postflop/src/multiway/save.rs` | `theta-api/src/postflop/multiway.rs` (`load`) |
| `.theta`, before the flop | what the hand is built from (`inputs`), its tree and every number | `theta-save` | `theta-save/src/native.rs`, `theta-hrc/src/lib.rs` (`solver`) |
| `.hrcz` | HRC's settings, tree and every number, a hand typed in big blinds in chips a hundred times larger (`handdata.chipScale`, which HRC does not know: it shows big blind 100 for 1); what they leave out is the program's of the day (its rules, the way tournament ICM is computed) | `theta-hrc` | `theta-hrc` |
| `.cfr` | **parked: neither opened nor saved by any operation** ([cfr-parked.md](cfr-parked.md)); what this page says of it holds for the code behind. The layout of Pio's files: strategies only, no regrets; the settings lie beside it (`.cfr.theta.json`) | `theta-pio` | `load_tree`, always f32 on the CPU |
| a report | **parked** ([reports-parked.md](reports-parked.md)); what this page says of report files holds for the code behind |

## The opening order (two players)

1. Read the header (its checksum, its version, its kind), the settings and what the file says of its tree and storage (`Built`).
2. Build it from `inputs`, with that storage and that averaging weight; no default is read. The one exception: a storage that does not fit the memory limit here
   gives way to another that holds the same numbers (f32 averages into 16 bits, regrets alone into compact).
   A file of strategies only (`strategy16`, every fast pack's) goes into any storage, whatever its own spot was solved in: f32, or the first that fits. Saved again in f32 it stays such a file (`contents`: "strategy") and keeps the names of its solve.
3. Put the numbers in (`save::install`): the names and order of the hands, the fingerprint of the built game, and every decision's line, player, actions and hands must match, or nothing is changed.
   Then the results are measured, and compared with the file's: a difference over a thousandth of the pot is said (`file_info`, `file_notes`).
4. The settings stay the caller's: a spot that is saved again or solved anew does not inherit "full tree" from the machine that wrote it.
   A nodelock no solve has followed yet stays that: the file says `averages_restart` and why its strategies are `stale`, and the next iteration starts the averages again.
5. When a solve goes on: the device the reader asks for. A kernel that needs the full tree writes it out then; where both trees do not fit, the CPU goes on,
   with the reason.

## What a two-player spot is built from (`inputs`)

Every field with its unit: [theta-format.md](theta-format.md).

`theta-study/src/spots/resolved.rs`. `of` fills in what a call left out, and is the only place that asks `theta-study/src/defaults.rs`; everything after it builds from `inputs` and asks nothing. Every field has to be there, null where there is nothing, and one this
Theta does not know is refused by its name.

| Field | What |
|---|---|
| `tree` | board, pot, `stacks` (what each player can still put in, chips; between two the smaller one for both); per player and street the bets, raises, later raises, donk bets (% of the pot; null: as the bets) and whether an all-in is always there; bets and raises per street, all-in rules, chip unit, caps, runout rules |
| `hands` | OOP, IP: each weight with the hands that have it, by name. What is not there has none |
| `rake` | null, or fraction, cap (chips, null: none), whether a pot won by a fold is raked |
| `payoffs` | null (chip EV), or the table as it was valued (every stack, `seats`: which of them are the players', the blinds and the ante are the spot's, parts of a chip counted) and the model with every number and the method used |
| `bunching` | null, or each folded player's hands with weights, the method, and how they were counted (exactly in groups, or how many dealt hands) |

What was typed (`spot`) stays beside it, to fill the app's form: it alone has the words of the call (`oop_range`, `ip_range`).

**Any number of players.** What a file says of players is a list in the order they act, never a field named for one of two: hands, sizes, stacks, seats, EVs, gains, the two values of a ladder; a trusted read's `hero` is a place in that order
(`no_field_is_named_for_one_of_two_players`). So a two-player file is the case of two of the form that three and more get. One kind of file, one struct of words, one record of a decision, one fingerprint: what only two players can have (dead rivers, a trusted read, bonuses, hands that do not learn) has its place, and is refused in a file of more.


**A tournament model computed otherwise, or folded hands counted otherwise, by a later Theta** changes values without changing the game: the note on opening then says that this Theta reads other values than the one that solved the file. The strategies are the ones that fitted the
old values: solve on, or solve the spot again. The file's results are compared with those measured on opening where all its numbers are there in the storage they were solved in: not in a file with the strategies only, nor in one
opened in another storage, whose rounding is its own. A difference below 0.1 % of the pot is not said.

**How dealt hands are sampled** (`inputs.bunching.counted.deals`) is part of the game: the same number of deals means the same deals in every version. A program that deals them otherwise needs a new name beside `deals`.

**The fingerprint** (`fingerprint`, SHA-256, `theta-postflop/src/save.rs`) is of the game as it was built: the poker game (`poker_game`, `betting`), board, hands and weights, rake, and every decision's line, player, pot, chips in it and actions (for three and more: line, player, pot and actions, and before them the pot and each player's stack in whole millionths of a chip and the parts of a chip that are counted, i64 each); and of what the list says beside. A file from which this Theta would build another game is refused.
What is computed for the ends is not in it: those functions differ in the last bit between machines. What it is computed from is. `pot_worth` says what each player has with the pot lost and won, with no more chips put in and all-in; where this Theta pays otherwise, the note on opening says so, with both numbers.
Before the flop (`settings.fingerprint`, `theta-save/src/fingerprint.rs`) it is of the poker game, the rules, the whole table (stacks in the order of the seats, blinds, ante and who pays it, straddle, splash, how the button moves, bet caps, parts of a chip), the board and weights of a calculation from
a later street, and every node's line, street, player, card groups and actions. The groups themselves have their own checksum. A hand given other card groups afterwards (`change_abstraction`) or made from an `.hrcz` gets its own when its `.theta` is written; one without is refused (until 2026-12-29: opened unasked).

The list's part, for every kind of file (`theta-runtime/src/answers.rs`): SHA-256 over the 64 hex digits of the game's own fingerprint, then the bytes of the list (`settings.inputs`) without the fields below. So one fingerprint is one game: the same spot under chip EV and under ICM has two. Another unit is another fingerprint too, before and after the flop: the same hand typed in blinds and in chips has two. In bytes: an object is `{`, then its fields in the order of
their names' bytes, each the name, a 0 and the value, then `}`; a field that is null is as one that is not there. A list is `[`, its values, `]`; a number `n` and its 64 bits (f64, little-endian); a text `s`, its bytes and a 0; `t` true, `f` false, `z` null in a list.

| Not in it | Why |
|---|---|
| `version`, `algorithm` | the form of the list; how a hand is solved |
| `poker_game`, `betting`, `hands`, `rake`, `table` | the game's own fingerprint has every field of them, as built (`tree` and `start` are in both: bet settings that give the same decisions still give two fingerprints) |
| `blinds_given`, `method_chosen`, `dealt_in`, `seats` | words |
| `accuracy_of` of `flop_values` | how exact the flop solves are, no part of the hand (a postflop file's `target` is outside the list) |
| nodelocks, bonuses for actions, a trusted read, iterations | not in the list: they are of the solve, and the file names them (`settings.locked`, `incentives`, `trusted_read`). Two files of one game may differ in them, and their answers do |
| `small_blind`, `big_blind`, `ante`, `ante_type`, `payoffs.moving_button` | after the flop, but for FGS and the continuation model, which play the next hands; `ante_type` also there, and before the flop, where no ante is above 0 |

## A line of play

One way in every `.theta` file, for any number of players (`theta-postflop/src/line.rs`): `x` check, `c` call, `f` fold, `b30` a bet or raise to 30 chips **on this street**, `/7h` a card, joined by `-`; empty at the root. The number is in the file's chips; an all-in is a bet of
what is left.

- `x-b30-c-/7h-x-b60`: check, bet 30, call; the 7h; check, bet 60.
- `b30-b90-b200-c-/2c-x-x`: bet 30, raise to 90, all-in for 200, call.

The operations name decisions of a two-player spot as before (`r:0:c:b30:c:7h:c:b90`): there a bet counts the chips of all streets.

## The container

`theta-runtime/src/stored/header.rs`, the same for all four kinds: 64 bytes (magic, version 3, kind, places of the summary, the directory and the user's notes, a checksum over header and summary), the summary, the numbers, the directory, the notes. Every zstd frame has its own checksum.
The version changes only when the header, the directory or the chunks do. Bytes that are free today are zero, and a file with anything else there is refused with "update Theta".

**The user's notes and tags** (`Remarks`) lie at the end and are no part of the game or its fingerprint. `set_remarks` adds the new ones at the end, puts them on the disk, and then writes the header: a change that fails leaves the old ones, and no number is read or moved. They stay when a spot, a
hand or a report is saved again. Damaged ones are said and close nothing. No operation and no page writes them yet.

## Going on with a saved solve (decided by the owner 2026-12-25)

- **The game never changes:** ranges, bets, stacks, payouts, FGS depth, bunching, rake. Another game is a new solve.
- **The method is kept:** algorithm, averaging weight, storage. It changes only where it cannot run here: too little memory (a smaller storage that holds the same numbers), a GPU that cannot
  run the storage (converted, or the CPU goes on), a method theta no longer has (the closest).
- **The machine is the reader's:** device, threads, memory.
- **Never silently:** a switch is said in the answer and written into the file with the iteration it happened at, and the old accuracy does not count until it is measured again.
- **The averaging weight never changes by itself.** Who asks for another on a loaded solve starts the average anew and keeps the regrets.
- A `.cfr` without a note of its averaging is solved on with today's default.
- An opened `.cfr` is the game that was solved: its tree, rake, payoffs, table and folds come from the settings beside it (until 2026-12-26 the rake did not: such a spot was
  shown, and solved on, without it, and said it was accurate; open it again).
  Its EVs, accuracy and gains are Theta's own measure, in payout units under ICM and bounties (until 2026-12-26 such a spot showed chips as payouts, an accuracy of
  several hundred % of the pot and no gain).

**A hand of the enumerated engine** (push/fold and other preflop trees with every deal counted; [theta-format.md](theta-format.md), `enumerated`) goes on exactly: `load` with `iterations` or `steps` gives the answer the first call
would have given with as many more, to the bit, on the same device (the GPU's three-way sums are not the CPU's to the bit). `crates/theta-api/tests/exact_saves.rs` compares both for every payoff, bunching, nodelocks,
player models and trust the read, and changes every setting of the file alone.

## A spot's own file, read back in the same session

Set aside for want of memory, or copied for a ladder, a spot is still its user's running spot. The file says nothing of the machine, so `opening::read_back` takes that from the open spot:
`device` (`gpu_only` and `both` too), `gpu_share`, `threads`, `memory_mb`. The device is chosen by that limit; the tree, in memory until then, comes back also where a nodelock has made it larger since and this
machine has the room. The set-aside spot's own settings, with the files it was named from, never leave memory.
Such a file has a number for a name, never one made of the spot's, and what it says of its spot is compared with what was written (`aside.rs`): until 2026-12-25 "BTN vs BB" and "BTN_vs_BB" shared a file, and the first came back as the
second. A ladder never writes over a step's tree in a folder it was given (`step-5-2.theta`). A spot opened from somebody's file keeps the `device` its reader opened it with. Not so yet: an answer of the solve cache is opened with the call's `device`, without its `threads`, `memory_mb`
and `gpu_share`; the copy `postflop_exploit` solves aside (no file) has the spot's settings without `threads` and `memory_mb`.

## One struct for what a file says

What a file of a pot says beside its numbers is one struct, written and read by itself: `Contents` in `theta-study/src/spots/contents.rs` (two players) and in `theta-api/src/postflop/multiway/saving.rs` (three and more). The open spot
of two players holds the part it has to remember, `Kept`, as it is: saving writes it, opening puts it back, so a new field in `Kept` is in the file and in the opened spot without a line in either. `resolve` (solve again from the start) has the same
two halves as opening, `opening::read` and the build; which of the kept fields a spot solved again takes over is said field by field (`resolve::put_back`, `resolve::the_rest`), and a new one does not compile until it is there. A field that is
missing is refused by its name, null where there is nothing. Before the flop: `InAFile` in `theta-save/src/inputs.rs`. The tests `every_kept_field_comes_back` and `kept_fields.rs` set every field away from a new spot's and compare by every way in.

## Everything that changes an answer, and where it is in the file

The list to go through when something new can be set on a spot. For two players it follows `Game::hash_problem` (`theta-postflop/src/problem.rs`), which takes every field of the game apart by name, so a new one does not compile until
it is placed; the round trip compares `problem_fingerprint` of the saved and the opened spot. What cannot go into the file is said by the save (`warnings`, `saving::left_out`), and by a ladder, whose private copy is such a file.

| Two players | In the `.theta` | In a `.cfr` |
|---|---|---|
| board, ranges, pot, stack, bet menus, runout rules, caps, chip unit, all-in rules, rake, payoffs and table, bunching with its folds, method and count | `inputs`, in words in `game` | `.cfr.theta.json`, as the call had them |
| algorithm, averaging weight, pruning, storage, last iterate | settings, `game`, `averaging`, `storage` | settings, `averaging`; always f32 on the CPU |
| target (the last solve's: what a solve that goes on and `resolve` go to), iterations, time limit, spike guard, settling, check spacing (`check_timing`, `check_every`: for the spot solved again from its file; a solve that goes on takes its caller's) | settings, `target` | settings |
| regrets, averages, iteration; the predictions of the predictive variants | records, `iteration` | averages only: a solve goes on from the strategies |
| the checks made on the way, by which the spike guard of a solve that goes on judges | `checks` | **no**: its checks start anew |
| averages that start again at the next iteration | `averages_restart` | they always do |
| nodelocks: whole decisions, some hands, a player model's; earlier play kept | records, `locked`, `held` | the hands by decision in `.cfr.theta.json` (`nodelocked_hands`, since 2026-12-25), Pio's own locks among them; they come back as Theta's nodelocks, their rows are the file's strategies |
| hands that do not learn (from a `.cfr` with some hands locked) | records | yes |
| incentives | `incentives` | **no, said** |
| a trusted read: who trusts, how much, the free villain's regrets and averages (of a small file his averages: its accuracy is measured against them) | `trusted_read`, records | **no, said** |
| the inner counters of Pio's v4 algorithms (`auto`, `v4_large`, `v4_small`) | **no, said** | **no, said** |
| what `upi` commands set besides | **no, said**; such a spot is not set aside for want of memory | **no, said** |
| who plays as a player model and how it was fitted (since 2026-12-28): said on opening; its nodelocks stay as saved, also when the spot is solved on | `played_as_model` | no |
| the name of a player model | `played_as_model.name`; before the flop `enumerated.player_models` | no |
| the undo list of nodelocks | no: they change no answer | no |

| Three or more | In the file |
|---|---|
| the whole call but for `OF_THE_CALL` (files, device, threads, memory, handles): table, ranges, bets, payoffs, bunching, algorithm, low memory, nodelocks with their `until_iteration` | settings |
| regrets, averages, iteration, predictions, nodelocks as set | records |
| where the random numbers of `mccfr` stand | `method.random_state` ("Random numbers" below) |

Before the flop the file holds what the hand is built from (`settings.inputs`), the tree, every decision's numbers and its nodelocks. How many boards a showdown is averaged over (`runouts`) and the sampling are in its `settings.method` (not in an `.hrcz`): a hand is sampled on
the same way unless the call says another. The values of a realization or a leaf net are not in it, and sampling on is refused for such a hand. The file names the leaf nets, with their fingerprints (`inputs.flop_values.nets`; before the flop only, no other file is made with a net): what it says is read from its own numbers, never asked of the net again.
**On opening** this Theta's starting values and values at the ends are compared with the file's (`theta-hrc/src/compare.rs`): a difference over a millionth is said with both numbers (`file_info.notes`), and the file's stay. With chip EV a lost rake shows at the ends only. A file opened decision by decision (`lazy`) is not compared.

Set for the whole program and in no file: the switches of the rounding of 16-bit rows (`THETA_STOCHASTIC_ROUNDING` and the like, for tests).

## Random numbers

Everything that draws them and can end in a file or go on from one (the owner, 2026-12-29: a seed is kept wherever it is needed). `theta-api/tests/seeds.rs` compares going on from a file with never closing it, and fails for a source file that
draws and is not in `theta-api/tests/seeds_sources.txt`.

| What draws | In the file | Going on from it |
|---|---|---|
| Monte Carlo before the flop | `settings.method`: `seed` (the call's) and `updates` (of all decisions; each one's own count is in single precision) | every call starts a generator from the seed mixed with the updates, in an open session too, and keeps it for all of its deals, in however many parts they are dealt: a file deals what the session's next call would have dealt, never the same hands again. A call's `seed` or `rng_state` wins for that call; the hand keeps its own. Several steps of one call on one thread draw from one generator: closing between them deals other hands. On several threads the hands depend on how the threads share them |
| Monte Carlo below one decision | the same (`solve_branch`, `add_branch`) | the same; on several threads mixed with that decision's own count |
| how good a dealt hand is | `settings.accuracy`: what was measured | measured again after every run, on deals from a seed of their own (the call's `seed` and `updates`): the same hand gives the same measure |
| Monte Carlo on the GPU | the same | the same generator of keys, from the same mix (by the code, not compared here) |
| rounds of a realization or a leaf net | nothing: such a hand is not dealt on | refused; from the start it is a new solve with the call's seed |
| `cfr_plus` of the enumerated engine | the generator's state in the numbers, and the call's `seed` for a step that goes over to it | to the bit |
| `mccfr`, three and more players | `method.random_state`: the generator's state (xorshift64, 16 hex digits) | to the bit: N iterations, saved and opened, M more are N + M |
| folded hands counted by deals | `bunching.counted.deals` | nothing needed: 64 fixed streams, the same tables for the same number of deals |
| folded hands at three-way showdowns (enumerated engine) | in the numbers: the ranges they were measured with, when, and how finely | to the bit: the deals are fixed, made from their number (no seed) |
| rounding to 16 bits | nothing | nothing needed: made from the row's own numbers and the place in it |
| player models | nothing | they draw nothing |
| Play | its session has `seed` | every number is made from the seed and its place |
| readings of a solved hand | nothing (`line_stats`, `bunching`, self-play, the trainer: their call has a seed) | they change no solve |
| made-up inputs | the stacks that were made are what the hand holds | nothing needed |
| training data | their own files name the seed (docs of datagen) | no saved spot |
| names and keys | `id` | random on purpose |
| Badugi deals and sampling | a training (`state.bin`) keeps its passes and the generator's state; the chance that two hands share no card is fitted from a fixed seed; a strategy, the cached blueprint (`<cache>/badugi/`) included, and Play sessions keep nothing; the EVs of one hand (`badugi_study` with `hand`, Play's review) are played out from a fixed seed, in Play the session's, so that the same question has the same answer | a training: to the bit, as if it had never stopped; a strategy is only read, and one of another game or grouping of hands is refused |
| the shared generator itself | nothing | SplitMix64 (`theta-runtime/src/split_mix.rs`): whoever draws from it is in a row of its own |
| checks and tests | nothing | nothing |

An `.hrcz` holds no seed: a hand from one is dealt on from seed 1. After `reset` `all` an opened hand starts from its seed as a new solve does (in an open session the deals before the reset are mixed in).

## What may be refused

Opening:
- a file that is damaged, of another kind, or from a newer theta (a storage it does not know, or a setting that changes the answer: a setting the file says may be passed over is, with a note);
- a file whose records share bytes or do not fit its tree, whose tree leads back into itself, or with a decision of a seat or street its hand does not have (made by hand: no writer ever left one);
- a tree larger than the memory limit in every storage that holds its numbers. After the flop its strategies alone are offered where they fit (`contents: "strategy"`); before the flop `load` with `lazy` and `nodes` shows
  the hand decision by decision;
- exact bunching weights over their own limit;
- a file from before the first release;
- a two-player file from which this Theta builds another game (its fingerprint), or with its hands in another order;
- a hand before the flop from which this Theta builds another (its fingerprint), whose card groups are not this Theta's (their checksum), or whose tree cannot be played with its stacks, blinds and ante; with a word in `inputs`, at any depth, that this Theta does not know; or with more bytes in a record than its numbers take.

Solving on:
- a small file (strategies alone), or a full one opened to study: there are no regrets to go on from. `postflop_resolve` with `from_start` solves it again, its nodelocks kept. What the solve cache opened goes on from the start by itself;
- a player model on such a spot (`postflop_play_as_model`, also `off`), before anything changes, unless `max_iterations` is 0;
- `gpu_only` where the GPU cannot run the spot.

Saving: a spot opened to study over its own file, which holds the full solve: save it under another name.

For the matrix below the list is `REFUSED` in `round_trip_tests.rs`: a refusal that is not on it fails the test, and so does an entry nothing meets.

## What of the writer is in a file

| File | Until 2026-12-25 | Now |
|---|---|---|
| `.theta` of two players, `.cfr.theta.json` | `device` and `gpu_share` where the solve named them; a file from a `gpu_only` solve did not open without a GPU | neither; dropped from an older file |
| `.theta` of three or more | `threads`, `memory_limit_mb`, `progress`, `handle`, cache switches, as the call had them; the reader's solve ran with them | none; dropped from an older file |
| `.theta` and `.hrcz` before the flop | hand, equity model, tree, engine, numbers. The time stamps inside a `.hrcz` are always 1980 | the same |
| `.theta` and `.cfr.theta.json` with bunching from a GTO Wizard file or a saved hand (also where both ranges name one such file) | the path of that file (`bunching.read_from.file`) beside the ranges it held | the kind of source and the line |
| `.theta` of two players with a ladder | the folder and files of its steps' trees, the time it was made | the day; a step's tree is opened from the spot that made it |
| reports | the request as it was sent: files its spot named, a models folder, `device`, `threads`; the time it was saved; the name of a player model, which may be a person's | what the files held; the day; of a player model the numbers the solve reads (`models::for_a_file`, a list of what goes in) under the name "player model". Saving says what could not be read |
| all | `writer`: the program's version | the same |

Names of players: "Names and free text" below.

## What every `.theta` file says of itself

The same words in every kind (`theta_runtime::file_notes`), beside the game and the numbers. Nothing opens or solves by them; the answers that open a file show them as `file_info`.

- **`contents`:** `full` (regrets and averages: can be solved on) or `strategy` (to study). What needs regrets is refused for the second kind with the way out: from the start. A small file saved again in full numbers stays `strategy`; a report always is.
- **`solved_with`:** a note of the machine and program for finding faults, one entry per machine and way of solving (at most 20). **Never an instruction:** no opener, key, estimate or tuning reads it. Reasons (why no GPU ran, what a GPU failed with) go in as their first line, as the
  program said them.
- **`changes`:** a change of storage or device on the way, with the iteration and the reason; and every decision that was solved on by itself (`postflop_solve_on`), with its accuracy
  before and after. The play itself is in the decisions' own numbers, so an older Theta opens such a file and shows it.
- **`tournament`** (null: no tournament payoffs): model, the FGS depth as used and where it came from, players left and at the table, stacks, total and average stack in chips and bb, blinds, ante, places paid, prizes, bounties; `entries` and `buy_in` null until something gives
  them. Blinds nobody gave are null, and so is the average in bb, unless the model plays the next hands with them (FGS): the solver takes a tenth of the pot then. Where these words and the settings differ the solve goes by the settings, with a note.
- **`layout`:** which fields a record holds, in which order, and the order of the hands.
- **`may_be_passed_over`:** settings that change no answer. An unknown setting that is not on it is refused: a newer version made the file.
- **The names of the user's notes** are not here: "The container".

### The summary

One JSON text in plain letters right behind the 64 bytes of the header, its length in the header's bytes 12 to 15. `theta_runtime::stored::read_summary` reads it with two small reads. Every name is
in every file; nothing is guessed, and what is not known is null:

| Field | Null when |
|---|---|
| `kind`, `payoffs.model`, `payoffs.bounties`, `contents`, `saved_on` (the day), `writer`, `board` ("none" before the flop, "95 flops" of a report) | never |
| `players` | never |
| `stacks` (chips behind of those in the pot; before the flop the whole table) | two players in chip EV (only `effective_stack` counts), reports of such spots |
| `effective_stack` (more than two players: the second largest stack) | never |
| `table_stacks` (everybody, those who folded too) | the call named no table; before the flop (`stacks` is the table) |
| `positions` | the call named no `seats`; a player of a 3+ way spot is not named by a seat |
| `big_blind` | the call gave none (chips only) |
| `pot` | before the flop |
| `line_before_the_flop` | the ranges did not come from a preflop file with a line |
| `pot_type` | neither a line nor `seats` says it |
| `payoffs.fgs_depth` | not FGS |
| `storage`, `iterations` | a report |
| `accuracy` | nothing solved, nodelocks changed since, before the flop (Monte Carlo: `settings.accuracy` has it), a report; `largest_gain_pct_of_the_pot` with tournament payoffs (gains are in prizes) |

### Names and free text

| Text | In the file |
|---|---|
| a payout structure's name and notes in a hand from HRC | as they were typed (`settings.hrc`), in a `.theta` and an `.hrcz` |
| a report's `title`, a ladder's `name` | as the user typed it: a label they chose, and the operation's description says that others read it. No title typed: null in the file, shown as the file's name of the day |
| a player model's name (the owner, 2026-12-29: files go between students and coaches) | as it is, before and after the flop: one line of 100 letters at most, without control characters; "player model" for one without a name. It is no part of the fingerprint. A report's file has "player model" |
| where a player model came from (its file, folder, VAULT query) | never |
| hand histories (My Hands) | never: they make a spot's ranges and stacks, not its text |

## A tree larger than the memory here

Said before the numbers are read, with what the tree takes and what the limit is (`fault` code `memory`), never a crash:

- **Two players:** opened in a smaller storage where one holds the numbers (said: `storage_note`, `changes`). Else refused with what each storage takes, and, where they fit, the offer of `contents: "strategy"`: the strategies alone, in as little as compact, to study. It is
  then a file of strategies like any other; the file on the disk stays the full solve, and saving does not write over it. The app asks.
- **Three or more:** f32 opens in 16 bits; else refused with both sizes. The numbers are read in pieces.
- **Before the flop:** refused where the unpacked numbers, twice, are more than the limit (`THETA_MEMORY_MB`, else at least half of the machine's memory: a file is not refused because other programs are busy); `load` with `lazy` shows such a hand decision by decision from the disk.

## Not done yet

- **The settings beside a `.cfr`** hold the call and not what was filled in: a default changed later opens them as another game.

- **A spot set aside for want of memory** and read back where only a smaller storage fits goes on in it; its exact file stays until the spot is closed and the answers say so (`storage_note`), but it is not
  read back in full when there is room again.
- **An older `.cfr`** (before 2026-12-25) of a spot with a player model opens without the model's nodelocks, and nothing in the file tells that it had any.
- **3-way files too large in 16 bits** cannot be studied: no smaller storage exists for them.
- **Files from strangers:** every reader gets damaged files in the tests (`files_from_strangers`) and answers in words. That is no proof: a file made with intent by somebody who knows the code has not been tried.

## The tests

They run in the ordinary tests on every system: jobs `test <system>` of `.github/workflows/ci.yml` (Linux x86-64 and ARM, macOS, Windows); with a GPU in the jobs `gpu cubecl linux-lavapipe (program)` and
`gpu cubecl windows-lavapipe (program)` of `gpu.yml`, step "Saves and memory counts with a GPU" (there a missing GPU is a failure, not a skip).

| Test | What |
|---|---|
| `theta-study/src/spots/round_trip_tests.rs` | every storage x tree x bunching method, solved on the CPU and a GPU, opened for every device: read to the bit, solved on to the bit on the CPU, within both gains on a GPU. 300 cells without a GPU (under a minute), 600 with one (software Vulkan in `gpu.yml`; a Mac: `--features gpu`) |
| the same file, `strategies_open_where_only_compact_fits`, `a_file_too_large_for_the_memory_opens_smaller_or_says_so` | the storage where the memory is short; `a_file_names_what_ran`: the names |
| the same file, `nodelocked_spots_open_as_they_were_saved_on_every_device` | nodelocks (a whole decision, part of a range, one suit, not solved yet) x storage x tree, solved on the CPU and a GPU, opened for every device: held, read, and solved on to the bits of the spot never closed on the same device. 16 bits take no new nodelock |
| the same file, `a_nodelocked_f32_file_opens_in_16_bits_where_only_they_fit` | nodelocks of an f32 file held in 16 bits where the memory is short: said in the answer (`storage_note`), solved on on the CPU, for `gpu` with the reason, for `gpu_only` refused |
| the same file, `a_reduced_16_bit_file_goes_on_to_the_bit_on_the_cpu_and_on_a_gpu` | 16 bits on each tree, without bunching and with marginal, solved on the CPU and a GPU, opened for each: read, and solved on to the bits of the spot never closed on the same device; a new nodelock is refused and changes nothing |
| the same file, `a_nodelocked_file_settles_where_the_cpu_does` | a nodelocked file solved on until it is settled, on a GPU and on the CPU: the same value, within both gains. A device is compared with the CPU there and not after a few iterations, where a last iterate still jumps |
| `theta-api/tests/changed_defaults.rs` | a program with every default another opens and solves on two-player files without a difference; every field of `inputs` is needed, and used; hands in another order, other payoffs, another game |
| `round_trip_tests.rs`, `a_line_names_the_same_decision_on_a_later_street` | bonuses and nodelocks come back to their decision where a bet's size on the street is another's over all streets |
| `theta-api/tests/saved_files.rs` | the files of earlier days (`tests/data/saves/<day>`) open; a hand from before 2026-12-29 is refused with the way out, and so is one of each kind that names the rules it was solved by; one of each kind from before the first release is refused in plain words; 3-way and 4-way in every storage, solved on; their nodelocks, also lifted before, at and after the save |
| `theta-postflop`, `check_lock_saves` | a nodelocked 3-way solve of a GPU kernel (CubeCL: `gpu3_cubecl_nodelocked_solves_open_as_saved`, on software Vulkan with `THETA_GPU3_DF=0`; Metal: `gpu3_nodelocked_solves_open_as_saved`), saved, opened, solved on by the CPU and the device: to the bit |
| `theta-api/tests/preflop_mc_gpu.rs`, `a_nodelocked_hand_of_the_device_opens_with_its_nodelocks` | a preflop hand nodelocked and dealt on the device (the kernel's safe twin), as `.theta` and `.hrcz`: read and sampled on, the nodelocks held |
| `spots/pio_lock_tests.rs` | nodelocks (part of a range, one suit, a whole decision) x every algorithm: held while it solves, through a `.theta` and a `.cfr`, solved on; the solve around them gets accurate |
| `spots/resolve.rs` | `resolve`: nodelocks, bonuses and a trusted read hold when a file is solved again, from both kinds of file and in every algorithm; what a `.cfr` left out is said; `pio_lock_tests.rs`: on the card named where a flop has twin suits, and a lock of a raw PioSolver command comes back as Theta's nodelock, said and listed |
| `spots/cfr_tests.rs` | every setting of the game through a `.cfr`, one by one: the opened game is the solved one, in words, EVs, accuracy and solved on. A new setting of the game adds its row |
| `round_trip_tests.rs`, `nodelocks_come_back_from_a_cfr` | nodelocks through a `.cfr`: its settings name the hands (`nodelocked_hands`), opening puts them back; an older file: the whole decision, said |
| `spots/cfr_tests.rs`, `a_cfr_without_its_settings_says_so` | a `.cfr` alone, PioSOLVER's own among them: refused before anything is built, with the name of the settings file that is missing |
| `spots/cfr_tests.rs`, `a_file_of_another_tree_*` | a file solved on another tree than its settings give today (a rule of the tree has changed since): refused with the first line that differs, a `.cfr` also where whole chips look the same (`tree` in its settings, a digest of the sizes, since 2026-12-26; an older one with a largest bet and an all-in rule in parts of a chip is refused too). `resolve` solves its settings and names the nodelocks, bonuses and trusted read it left behind |
| `theta-api/tests/native_saves.rs` | `.cfr` of every storage or a refusal that keeps the tree; preflop `.theta` and `.hrcz`, there and back |
| `theta-api/tests/saved_without_vulkan.rs` | a file on a machine without a usable GPU, for `gpu_only`: it opens and reads; solving on is refused with the reason the machine gives |
| `round_trip_tests.rs`, `a_full_file_opens_to_study_where_its_regrets_do_not_fit`; `theta-api/tests/files_too_large.rs` | a tree larger than the memory, in every storage; two players, three, before the flop |
| `round_trip_tests.rs`, `a_file_written_again_is_read_again` | a file read by its name (`file`) and written again: read again, and said |
| `theta-api/tests/saved_files.rs` | also: the summary of every kind and its nulls; `the_names_of_players_stay`; settings of a newer version; a change of storage said and written |
| `theta-api/tests/fgs_in_a_file.rs` | FGS's values of the next hands in a file: opening simulates none and gives the same bits, solving on too; without them, with another setup's, damaged or cut off they are worked out again, and that is said |
| `theta-api/tests/preflop_files.rs` | before the flop: a program with every default another and the other rules opens a file and deals on without a difference; solved again from its own list it gives the same bits, no default asked; amounts of an eighth, a seventh and a third of a blind come back whole, typed in blinds or in chips; lost settings are noticed; other card groups, files from before the list and later fields refused |
| `theta-api/tests/preflop_bits.rs` (by hand) | every kind of preflop solve at full precision, to compare two builds |
| `theta-api/tests/files_from_strangers.rs` | damaged files through every reader: two players, three, preflop, HRC's, Pio's, reports. `damaged_*` (Theta's three kinds of hands and spots): cut, bits flipped, pieces swapped, put in, zeroed, or from another file: refused, or the answer of the whole file. `sizes_made_up_are_refused`: sizes and places made up with checksums that fit; the most memory the program held is bounded. `THETA_TEST_SECONDS`: longer |
| CI, `saves elsewhere` | the files Windows, a Mac and Linux on ARM write in the same run (`make.mjs`), opened on Linux with their writers' answers; kept 30 days as artifacts `saves-*` |
| `theta-api/tests/multiway_save.rs`, `mc_load_seed.rs` | 3-way nodelocks and variants; a preflop hand sampled on from a file |

Not covered: a file set aside by one program version and read by another of the same day; Metal's cells until a Mac has run them; 4-way turns (minutes each).

## Changing something

- **Something new that a hand before the flop is built from** does not compile until `theta-save/src/inputs.rs` has it: the engine's types are taken apart by name there.
- **A default** that decides the game is a line of `theta-study/src/defaults.rs`, with another value for the tests. **Something new that a two-player spot is built from** does not compile until `resolved.rs` has it; `changed_defaults.rs` then asks whether it is needed and used.
- **A new storage, tree shape or bunching method:** its word in the file (`Game::storage_name`, `Built`), its row in `round_trip_tests.rs`.
- **A change of the format:** first `node tests/data/saves/make.mjs OLD_PROGRAM tests/data/saves/<day>` with the program from before it, with a line in `make.mjs` for each shape that is new
  since the last time. The files are not written again, but where a change refuses the older ones on purpose (2026-12-29: the hands before the flop; one old one stays in `before-2026-12-29`; 2027-01-01: every file that names its rules, one of each kind in `before-2027-01-01`; the same day every file of 3 and more players, whose bet sizes took the two-player form, one in `before-2027-01-01-menus`; and every file after the flop, when two players and more got one list, one of each kind in `before-2027-01-01-one-list`; 2027-01-02: every file after the flop, when two players and more got one kind of file, one of each in `before-2027-01-02-one-record`). New keys in the meta are read by name and older programs pass over them; a record an older program would read wrongly
  needs a new `VERSION`.
- **One solver for any number of players:** the two postflop writers and the two openers become one; what they write is one already.
