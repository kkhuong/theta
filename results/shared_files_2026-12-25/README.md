# Save files that are shared (2026-12-25)

On the eighth merge (`a9d358c70`). The rules are in docs/reference/saves.md; this is what was thought through before the code, and what became of it.

## What meets, and what could go wrong without an error

| What | What could go wrong silently | What notices |
|---|---|---|
| `solved_with` in the meta | a cache key, a golden or an estimate counts the machine; an opener takes the threads from it | nothing reads it (one type, `theta_runtime::file_notes::Notes`; used by writers and by answers that show a file); the goldens mask it and the file's size; `a_file_carries_nothing_of_its_writers_machine` |
| the notes travel with the game | a spot set aside, a ladder's copy, a live hand or a cached answer loses them | they are a field of the three games and of the preflop save, set by the installers, so every way through a file carries them |
| `contents: strategy` | a small file solved on from zero regrets, its old average weighing as much as all its iterations | refused in the one place each engine solves from; a small file saved again in full numbers stays `strategy` |
| fast packs in the solve cache | they are small files too: the refusal would stop a nodelock on a pack's spot | the cache opens them through `load_cached`: solved again from the start, said in the answer |
| a solve from the start (`from_start`, `reset: all`, a GPU that failed) | the notes of a solve that is forgotten | `Notes::from_the_start`, called where the numbers are cleared |
| the `tournament` words and the settings | a file whose words say one thing and whose settings another | the words are made from the payoff model as built, on saving and on opening; where the file's differ, a note, and the solve goes by the settings |
| the automatic FGS depth | the file names the number, so the second save would call it "given" | the file's own word is kept while the depth is the same |
| the named layout | it says something else than the writer does | written beside each writer; read once against the code. No test reads a file by its words alone |
| `.hrcz`, `.cfr` | a key HRC or Pio does not know | they get none of this |
| older programs | a new key breaks them | they read the meta by name and pass over the rest; no record changed, so no new `VERSION` |
| older files | no `contents` | then `precision` decides, as it did |

## The second round (from 2026-12-25 22:30 UTC, another session): thought through before the code

| Change | Who else uses it, is it written twice | What could go wrong silently | What notices |
|---|---|---|---|
| **Names of people.** A player's name typed into a 3-way spot that is no seat ("BTN", "hero", "A", "P1" stay) goes into the file as "P0", "P1", ...; so does the seat of a folded player ("folded 1") and the name of a payout structure in a hand from HRC | names are used by the 3-way settings, their nodelocks (`locks[].player`, by name or number), bunching (`folded[].seat`), reports' `request.spot` and `flop.spot`; one function in `theta_study::inputs` for all writers | a nodelock that names a player lands on another one, or the file does not open | the file is opened again with its nodelocks and must give the same numbers; a search of the unpacked file for the name |
| | the answer of the call and of the solve cache keep the caller's names: only the file changes | the caller wonders why the opened file says P0 | the save says so (`warnings`) |
| **A tree larger than the memory.** Two players: refused with what each storage needs and what fits; `postflop_load` with `contents: "strategy"` opens a full file's strategies alone, in the smallest storage | `save::install` is used by every opener; the flag is only set by that argument | a full file opened small is solved on from nothing, or saved as "full" | it takes the road of a small file: `strategy_only`, refused to solve on, saved as `strategy`; a row in the round trip |
| | three and more: the refusal names both storages; the numbers are read in pieces (all records were in memory beside the game) | the file is read in another order | the round trip in every storage, to the bit |
| | before the flop: the sizes in the directory are added up before anything is unpacked, against the memory limit; `lazy` shows such a hand from the disk | a hand that opened before is refused | the bound is what the numbers take twice (unpacked and as numbers), nothing more |
| **Reports in `files_from_strangers`** | `mangled::theta` knows chunks and a directory; a report has one body and the summary behind it | the damage is not where the reader looks | at least a quarter of the files must be refused |
| **`file:` handles** | `spot_for` is the one place; every operation with `file` | a spot changed by hand under `file:...` (a nodelock) is thrown away when the file is written again | the file as it is now wins, and the answer says that it was read again |
| **The summary** | written by four writers from one function | a field that is null where the file knows it | a table in `docs/reference/saves.md`, checked by the test of the summary |
| **Files from Windows and a Mac** | `make.mjs` writes the fixtures; the CI step runs it with the program just built | a system writes other bytes and nobody opens them elsewhere | a job that opens every system's files on every other |

### Found on the way

| | Since | Who meets it |
|---|---|---|
| A nodelocked spot saved as `.cfr` and opened again was listed as nodelocked and played free. Seen here on the way; `theta-locked-exploitability` puts the nodelocks back and is merged in (this branch's own answer, a warning, was taken out again) | on main | `.cfr` files |
| A 3-way save left out an argument that is no setting without a word: said now (`saved.warnings`); a test reads the source for every argument the solve takes and fails where no schema lists it | on main | scripts |
| The summary's `pot_type` passed over what the app's form sends (`seats.pot_type`) | this branch | the library index |
| A `.hrcz` that opened yesterday could be refused while other programs took the memory: the limit for a file that is there is at least half of the machine's memory now (`resources::file_memory_limit`) | this branch | |
| Tournament payoffs without blinds: the file's words gave a tenth of the pot as the big blind, and an average stack in bb by it. Null now, but for models that play the next hands with those blinds (FGS) | this branch | the summary and the `tournament` block |
| A report's summary had no positions, writer or big blind, and called its number of flops iterations; 3+ way and preflop files had no effective stack | this branch | the library index |
| A 3-way file was read whole into memory beside its game | on main | large 3-way files |
| Study-only opening made it possible to save the strategies over the full solve: refused, another name is asked for | this round | |

### Measured (4 cores, Linux x86-64, `fast-test` build)

- **The summary against the whole file:** a flop solve in f32 of 1.98 GB (K84 rainbow, SPR 17.7, 10 GB in memory): summary 0.03 ms (0.34 ms from a cold disk), the whole file opened in 56 s. `theta-runtime/examples/file_summary.rs`.
- **A library of 10,032 files** (33 shapes, copied): 66 to 79 ms, 0.8 s from a cold disk.
- **That file with a limit of 2,000 MB:** refused with 10,080 MB in f32 and 5,302 MB in 16 bits, and the offer of its strategies in 1,693 MB, which then open.
- **New files in an older Theta** (main 318fbcf86, from before the quick fixes; `older_program.mjs`): 35 files of every shape open with the same answers; a trusted read and hands that do not learn (version 2) are refused as "another version".

### Goldens

Recorded again from the program. Compared place by place: fields added (`file_info` in every answer that opens a file, `game` and `solved_with` in a report) and sizes of files; the hashes in `formats.json` are of answers with `file_info` and of a `.cfr`'s settings, which name the mode now. No strategy, EV or gain changed.
The command line's list of operations: `contents` of `postflop_load`, and descriptions.

### Not run, open

- **Files of a Mac** are in `tests/data/saves/2026-12-26-mac` (written on an M-series Mac by 12737bbd9, opened there and here, 35 of 35). **The CI step for files of Windows** (`ci.yml`, `saves elsewhere`) is written and its script was run here on Linux only: it needs a public run.
- Metal: nothing here touches a kernel; the round trip's Metal cells are the Mac's (`--features gpu`). CUDA: not run.
- The study-only opening in the app (a question where a file is too large) was not looked at in a browser.
- A ladder's name and a report's title stay as the user typed them: if they may not go into a file either, `saving::ladder_of_a_file` and `report_file::save` are the places.
- 3+ way files too large in 16 bits have no smaller form.
- The summary's `line_before_the_flop` is filled where the ranges came from a preflop solve or a GTO Wizard file. From the app's form alone there are positions, pot type and big blind, and no line.
- `entries` and `buy_in` are named and null: nothing asks for them yet.
