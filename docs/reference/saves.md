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

**Everything in a `.theta` file is named**, also where it is today's default: a file leaves nothing to the defaults of the day it is opened. The meta's `game` says it in words (players, board,
pot, effective stack and the table's stacks, bet menus as resolved, rake, payoffs, bunching or "none", algorithm); `storage` is what the numbers were solved in, `written_as` what lies on the disk. A new setting gets its name there.

| File | It says | Written by | Opened by |
|---|---|---|---|
| `.theta`, two players | reduced or full (`isomorphic`), `dead_rivers`, `storage` (since 2026-12-25), `averaging`, iterations, precision; the settings with the bunching method | `theta-postflop/src/save.rs` (`Index::built` reads it back) | `theta-study/src/spots/opening.rs`, for `postflop_load`, spots set aside, ladders, the solve cache |
| `.theta`, three or more | `players`, `isomorphic`, `compressed`, `algorithm`, iterations, `suit_twins`; the settings | `theta-postflop/src/multiway/save.rs` | `theta-api/src/postflop/multiway.rs` (`load`) |
| `.theta`, `.hrcz`, preflop | settings, tree and every number: nothing is rebuilt from choices | `theta-save`, `theta-hrc` | `theta-save/src/native.rs`, `theta-hrc` |
| `.cfr` | Pio's format: strategies only, no regrets; the settings lie beside it (`.cfr.theta.json`) | `theta-pio` | `load_tree`, always f32 on the CPU |

## The opening order (two players)

1. Read what the file says (`Built`). A file from before 2026-12-25 names no storage: 16 bits show, a storage the settings name counts, else averages mean
   f32 and a last iterate means compact.
2. Build it: that tree, that storage, that bunching method, that averaging weight. The one exception: a storage that does not fit the memory limit here
   gives way to another that holds the same numbers (f32 averages into 16 bits, regrets alone into compact).
   A file of strategies only (`strategy16`, every fast pack's) goes into any storage, whatever its own spot was solved in: f32, or the first that fits. Saved again in f32 it stays such a file (`strategies_only`) and keeps the names of its solve.
3. Put the numbers in (`save::install`): every decision's path, player, actions and hands must match, or nothing is changed.
4. The settings stay the caller's: a spot that is saved again or solved anew does not inherit "full tree" from the machine that wrote it.
   A nodelock no solve has followed yet stays that: the file says `averages_restart` and why its strategies are `stale`, and the next iteration starts the averages again.
5. When a solve goes on: the device the reader asks for. A kernel that needs the full tree writes it out then; where both trees do not fit, the CPU goes on,
   with the reason.

## Going on with a saved solve (decided by the owner 2026-12-25)

- **The game never changes:** ranges, bets, stacks, payouts, FGS depth, bunching, rake. Another game is a new solve.
- **The method is kept:** algorithm, averaging weight, storage. It changes only where it cannot run here: too little memory (a smaller storage that holds the same numbers), a GPU that cannot
  run the storage (converted, or the CPU goes on), a method theta no longer has (the closest).
- **The machine is the reader's:** device, threads, memory.
- **Never silently:** a switch is said in the answer and written into the file with the iteration it happened at, and the old accuracy does not count until it is measured again.
- **The averaging weight never changes by itself.** Who asks for another on a loaded solve starts the average anew and keeps the regrets.
- A `.cfr` without a note of its averaging is solved on with today's default.

## A spot's own file, read back in the same session

Set aside for want of memory, or copied for a ladder, a spot is still its user's running spot. The file says nothing of the machine, so `opening::read_back` takes that from the open spot:
`device` (`gpu_only` and `both` too), `gpu_share`, `threads`, `memory_mb`. The device is chosen by that limit; the tree, in memory until then, comes back also where a nodelock has made it larger since and this
machine has the room. The set-aside spot's own settings, with the files it was named from, never leave memory.
Such a file has a number for a name, never one made of the spot's, and what it says of its spot is compared with what was written (`aside.rs`): until 2026-12-25 "BTN vs BB" and "BTN_vs_BB" shared a file, and the first came back as the
second. A ladder never writes over a step's tree in a folder it was given (`step-5-2.theta`). A spot opened from somebody's file keeps the `device` its reader opened it with. Not so yet: an answer of the solve cache is opened with the call's `device`, without its `threads`, `memory_mb`
and `gpu_share`; the copy `postflop_exploit` solves aside (no file) has the spot's settings without `threads` and `memory_mb`.

## Everything that changes an answer, and where it is in the file

The list to go through when something new can be set on a spot. For two players it follows `Game::hash_problem` (`theta-postflop/src/problem.rs`), which takes every field of the game apart by name, so a new one does not compile until
it is placed; the round trip compares `problem_fingerprint` of the saved and the opened spot. What cannot go into the file is said by the save (`warnings`, `saving::left_out`), and by a ladder, whose private copy is such a file.

| Two players | In the `.theta` | In a `.cfr` |
|---|---|---|
| board, ranges, pot, stack, bet menus, runout rules, caps, chip unit, all-in rules, rake, payoffs and table, bunching with its folds, method and count | settings (`spot`), in words in `game` | `.cfr.theta.json` |
| algorithm, averaging weight, pruning, storage, last iterate | settings, `game`, `averaging`, `storage` | settings, `averaging`; always f32 on the CPU |
| target, iterations, time limit, spike guard, settling, check spacing (`check_timing`, `check_every`) | settings, `target` | settings |
| regrets, averages, iteration; the predictions of the predictive variants | records, `iteration` | averages only: a solve goes on from the strategies |
| averages that start again at the next iteration | `averages_restart` | they always do |
| nodelocks: whole decisions, some hands, a player model's; earlier play kept | records, `locked`, `held` | the hands by decision in `.cfr.theta.json` (`nodelocked_hands`, since 2026-12-25), Pio's own locks among them; they come back as Theta's nodelocks, their rows are the file's strategies |
| hands that do not learn (from a `.cfr` with some hands locked) | records; the file is version 2 | yes |
| incentives | `incentives` | **no, said** |
| a trusted read: who trusts, how much, the free villain's regrets and averages (of a small file his averages: its accuracy is measured against them) | `trusted_read`, records; the file is version 2 | **no, said** |
| the inner counters of Pio's v4 algorithms (`auto`, `v4_large`, `v4_small`) | **no, said** | **no, said** |
| what `upi` commands set besides | **no, said**; such a spot is not set aside for want of memory | **no, said** |
| the undo list of nodelocks, the name of a player model | no: they change no answer | no |

| Three or more | In the file |
|---|---|
| the whole call but for `OF_THE_CALL` (files, device, threads, memory, handles): table, ranges, bets, payoffs, bunching, algorithm, low memory, nodelocks with their `until_iteration` | settings |
| regrets, averages, iteration, predictions, nodelocks as set | records |
| the random numbers of `mccfr` | no: a solve goes on with others (read in the code, not compared) |

Before the flop the file holds the hand, the payoffs, the tree, every decision's numbers and its nodelocks. How many boards a showdown is averaged over (`runouts`) and the sampling are not in it: a hand is sampled on with the call's or the
defaults. The values of a realization or a leaf net are not either, and sampling on is refused for such a hand.

Set for the whole program and in no file: HRC's mode, and the switches of the rounding of 16-bit rows (`THETA_STOCHASTIC_ROUNDING` and the like, for tests).

## What may be refused

Opening: a file that is damaged, of another kind, or from a newer theta (a storage it does not know); a tree larger than the memory limit in every storage that
holds its numbers; exact bunching weights over their own limit; a 3-way file from before 2026-12-24 (its solve could be wrong). Solving on: `gpu_only` where the GPU
cannot run the spot. For the matrix below the list is `REFUSED` in `round_trip_tests.rs`: a refusal that is not on it fails the test, and so does an entry nothing meets.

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

Names of players typed into a 3-way spot are in its file: they are the spot's.

## Not done yet (`theta-shared-files`)

- **`tournament`:** with tournament payoffs, by name: the FGS depth as used (now in `game.payoffs`, not that the automatic rule chose it), players left, average and total chips, blinds and
  ante, places paid, prizes, bounties; entries and buy-in where they were given, else null.
- **`contents`:** `full` (can be solved further) or `strategy` (to study only), in every kind, said on opening; what a strategy-only file cannot do refused with that reason. Today only `precision`
  and `written_as` tell, and a solve that goes on from such a file starts without regrets.
- **`solved_with`:** a note of the machine a file was solved on (device, threads, cores, processor, GPU, memory, system, program version, iterations and seconds, one entry per stretch), for finding
  faults. The machine is a note, never an instruction: nothing reads it for a decision.
- **A switch of method said and written down:** a heads-up file whose storage does not fit opens in another and is measured again on opening. The answer says so (`storage_note`), the file does not yet; nothing says it for 3-way
  and 4-way files (16 bits for f32). A GPU's refusal is said (`run.device_note`) and not written into the file. Preflop hands: not read through for these rules.
- **A spot set aside for want of memory** and read back where only a smaller storage fits goes on in it; its exact file stays until the spot is closed and the answers say so (`storage_note`), but it is not
  read back in full when there is room again.
- **Named layout:** the meta does not say yet which fields a record holds, in which order, nor the order of the hands; preflop hands and reports do not name every default.
- **What free text a file can still carry:** notes (`read_from` and the like), the settings of every kind of preflop hand (realization, leaf nets, imported hands), reports: read through and tested one by one.
- **A nodelock on part of a range in a spot of Pio's algorithm `pio_cfr`** is not held while it solves (QQ nodelocked to check 25 % checked 76 to 100 % after 200 iterations): seen 2026-12-25, not looked into; the
  other Pio algorithms not tried. A `.cfr` of such a spot holds what was played, and opening nodelocks that.
- **An older `.cfr`** (before 2026-12-25) of a spot with a player model opens without the model's nodelocks, and nothing in the file tells that it had any.
- **Pio's `lock_node` in Theta's own measure:** `exploitability` of Theta's kernel does not honour it (24.0 where Pio's text says 0.81), so `postflop_resolve` on such a spot aims at a number it cannot reach. After a
  `upi` command a chip spot shows Pio's number. The fix belongs in the measuring walks (`fast.rs` best response and river, `measure.rs` `values`).
- **3-way files** open on the CPU only (`postflop_load_multiway` takes no `device`).
- **A tree larger than the reader's memory:** two and more players are refused with the size it needs; opening it to read only is not there. A preflop hand is read whole, without a check.
- **Other systems:** the tests' files are all from Linux x86-64. They are opened on Linux (both processors), Windows and macOS in CI; files written there are still to be added.
- **A newer version's file:** another format number, or a storage this program does not know, says "a newer version made it". An unknown setting inside a file is refused as an unknown field, without that sentence;
  a setting that changes nothing should be passed over with a note.
- **Files from strangers:** the readers check lengths against the file in most places, but sizes written in a file still decide how much is set aside for unpacking, and there is no fuzz test of any reader. Until
  then open only files from people you trust.

## The tests

They run in the ordinary tests on every system: job `test <system> n/3` of `.github/workflows/ci.yml` (Linux x86-64 and ARM, macOS, Windows); with a GPU in the jobs `gpu cubecl linux-lavapipe` and
`gpu cubecl windows-lavapipe (program)` of `gpu.yml`, step "Saves and memory counts with a GPU" (there a missing GPU is a failure, not a skip).

| Test | What |
|---|---|
| `theta-study/src/spots/round_trip_tests.rs` | every storage x tree x bunching method, solved on the CPU and a GPU, opened for every device: read to the bit, solved on to the bit on the CPU, within both gains on a GPU. 300 cells without a GPU (under a minute), 600 with one (software Vulkan in `gpu.yml`; a Mac: `--features gpu`) |
| the same file, `strategies_open_where_only_compact_fits`, `a_file_too_large_for_the_memory_opens_smaller_or_says_so` | the storage where the memory is short; `a_file_names_what_ran`: the names |
| the same file, `nodelocked_spots_open_as_they_were_saved_on_every_device` | nodelocks (a whole decision, part of a range, one suit, not solved yet) x storage x tree, solved on the CPU and a GPU, opened for every device: held, read, and solved on to the bits of the spot never closed on the same device. 16 bits take no new nodelock |
| the same file, `a_nodelocked_f32_file_opens_in_16_bits_where_only_they_fit` | nodelocks of an f32 file held in 16 bits where the memory is short: said in the answer (`storage_note`), solved on on the CPU, for `gpu` with the reason, for `gpu_only` refused |
| the same file, `a_reduced_16_bit_file_goes_on_to_the_bit_on_the_cpu_and_on_a_gpu` | 16 bits on each tree, without bunching and with marginal, solved on the CPU and a GPU, opened for each: read, and solved on to the bits of the spot never closed on the same device; a new nodelock is refused and changes nothing |
| the same file, `a_nodelocked_file_settles_where_the_cpu_does` | a nodelocked file solved on until it is settled, on a GPU and on the CPU: the same value, within both gains. A device is compared with the CPU there and not after a few iterations, where a last iterate still jumps |
| `theta-api/tests/saved_files.rs` | the files of earlier days (`tests/data/saves/<day>`), for ever; 3-way and 4-way in every storage, solved on; their nodelocks, also lifted before, at and after the save |
| `theta-postflop`, `check_lock_saves` | a nodelocked 3-way solve of a GPU kernel (CubeCL: `gpu3_cubecl_nodelocked_solves_open_as_saved`, on software Vulkan with `THETA_GPU3_DF=0`; Metal: `gpu3_nodelocked_solves_open_as_saved`), saved, opened, solved on by the CPU and the device: to the bit |
| `theta-api/tests/preflop_mc_gpu.rs`, `a_nodelocked_hand_of_the_device_opens_with_its_nodelocks` | a preflop hand nodelocked and dealt on the device (the kernel's safe twin), as `.theta` and `.hrcz`: read and sampled on, the nodelocks held |
| `round_trip_tests.rs`, `nodelocks_come_back_from_a_cfr` | nodelocks through a `.cfr`: its settings name the hands (`nodelocked_hands`), opening puts them back; an older file: the whole decision, said |
| `theta-api/tests/native_saves.rs` | `.cfr` of every storage or a refusal that keeps the tree; preflop `.theta` and `.hrcz`, there and back |
| `theta-api/tests/saved_without_vulkan.rs` | a file on a machine without a usable GPU, for `gpu_only`: it opens and reads; solving on is refused with the reason the machine gives |
| `theta-api/tests/multiway_save.rs`, `mc_load_seed.rs` | 3-way nodelocks and variants; a preflop hand sampled on from a file |

Not covered: a file set aside by one program version and read by another of the same day; Metal's cells until a Mac has run them; 4-way turns (minutes each).

## Changing something

- **A new storage, tree shape, bunching method or default:** its word in the file (`Game::storage_name`, `Built`), its row in `round_trip_tests.rs`.
- **A change of the format:** first `node tests/data/saves/make.mjs OLD_PROGRAM tests/data/saves/<day>` with the program from before it, with a line in `make.mjs` for each shape that is new
  since the last time. The files are never written again. New keys in the meta are read by name and older programs pass over them; a record an older program would read wrongly
  needs a new `VERSION`.
- **One solver for any number of players:** the two postflop writers and the two openers become one. What each file says is the table above; the 3-way file still leaves
  `low_memory` and the bunching to its settings, which should be said in the file then.
