# Save files that are shared (2026-12-25), work in progress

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

## Work in progress: where it stands (paused 2026-12-26, no builds)

Done, with tests: `contents`, `solved_with`, `changes`, `tournament`, the named layout (part 1 and 2); the sizes a file gives checked by one reader (`theta_runtime::stored`) and damaged files through five readers
(`files_from_strangers`: 9,000 files in 20 s, no panic, also under `ulimit -v 6000000`); settings of a newer Theta; the summary at a file's start; `storage_note` from every answer on the spot.

Run on `b2c43d956`: theta-study 144 passed; theta-api `saved_files`, `files_from_strangers`; theta-runtime, theta-save, theta-hrc 111 passed and 1 failed (a report cut off by a few bytes was read, as only its summary was
short). That is corrected in the commit after it, not built.

Not run since the merges of today: theta-postflop, theta-preflop, the goldens (to be recorded again: `postflop_solve`'s and the preflop answers' shapes did not change, file sizes are masked), the other programs of theta-api, clippy,
`check-arch.sh`, every GPU build. `docs/operations.md` is not generated again.

Open: the summary timed on a big file against reading the whole; which of its fields stay null, in `docs/reference/saves.md`; free text and imported hands (part 3); a tree larger than the reader's memory (part 5);
files written on Windows and a Mac as CI artifacts (part 6); a report file and its summary in `files_from_strangers`; `file:` handles, which keep showing a file as it was when it is written again.
