# The eighth merge (2026-12-25): saves

On the seventh (`949fe178b`): `theta-save-follow-up` (a cache or a pack that cannot store an answer; its notes are in the seventh merge's README) and the opening of saved spots.

## What was wrong

| Fault | Who met it | Now |
|---|---|---|
| a heads-up `.theta` solved on the CPU was refused ("the other isomorphism setting") where its settings lead to a GPU that needs the full tree: 16 bits, exact bunching, device both | a spot solved with `auto` before `theta tune`, or with `device: gpu` on a machine without one; also a spot set aside and read back after a tuning file changed the choice, whose solve was lost | opened as it was built; written out in full when a GPU solves on |
| `storage: auto` was chosen again for the memory of the day: a file of averages could meet compact and be refused, a compact one came back as f32 averages solved on with another algorithm | a smaller machine, or less memory free | the file names its storage; another only where it does not fit, and never one that cannot hold the numbers |
| a spot solved with `gpu_only` did not open without a GPU | sending a file to another machine | it opens and reads; solving on is refused, as `gpu_only` asks |
| an opened spot kept "full tree" or "reduced" as its own setting | saved again, or solved anew | the settings stay the caller's |
| the estimate, the figures beside it and the memory limit counted the reduced tree for a GPU solve that builds the full one (16 bits, exact bunching): about half the rows | `postflop_solve` with `gpu`, its `estimate_only`, the app | the tree that is built is counted; the memory check before the GPU also counts the bunching weights held beside it |
| a 3-way file with `compress` left out was opened in today's default | nobody yet (the default has not changed) | the file's |

## Files are shared

The owner, 2026-12-25: save files will be shared among users. In this merge: a file says nothing of the writer's device, threads, memory limit or handles, and one that does is opened without it
(`a_file_carries_nothing_of_its_writers_machine`); `postflop_load` takes the reader's `device`; "solve again" does not stop at the writer's time limit. What waits for `theta-shared-files` is in
docs/reference/saves.md, "Not done yet".

## What meets

| Pair | What could be wrong without an error | What notices |
|---|---|---|
| each storage, tree, bunching method, device it was solved on, device it is opened for | other answers, or a refusal | `round_trip_tests.rs`, 600 cells |
| a kernel that needs the full tree, a reduced file | both trees in memory at once | counted before the choice; the CPU goes on where they do not fit |
| dead-card rivers, compact and bunching | neither merges them: the file says "none" though they were asked for | the matrix compares the tree built with the file's |
| files from before today | no storage named | `a_file_that_names_no_storage_is_read_by_its_rows`, `saved_files.rs` with files written by main (`d7d358dc5`) |
| spots set aside, ladders' copies, cached answers and packs | an opener of their own | they all call `opening::load_native` |
| cache keys | none: the storage in the file's meta is not part of a question | read |
| reports with a GPU worker | they counted the full tree already | read (`batch_plan`) |
| 3-way and 4-way | storage only; their GPU kernels solve the tree as built, f32 on the device | `saved_files.rs` |
| .cfr | strategies only, f32, the CPU | `native_saves.rs` |
| the hard 16-bit version | GPU files with reduced 16-bit trees | the matrix, by itself; the list at `prepare_full` |

What the matrix found beyond the first case: nothing that gave a wrong number. All 600 cells read to the bit, and on the CPU solve on to the bit. The only refusals are `gpu_only`'s.

## Known, not changed

- The 3-way file leaves `low_memory` and the bunching to its settings (docs/reference/saves.md, "One solver for any number of players").
- Opening for a GPU that needs the full tree: the estimate of such a spot's next solve is not shown anywhere; only the memory check uses it.
- `make.mjs` ran with main's program in HRC's mode, as the tests run.

## What the reader found (fixed on this branch)

| Finding | Now | What notices |
|---|---|---|
| a file of strategies (`strategy16`, every fast pack's) was opened as averages, so where only compact fits "nothing fits": a pack said `solved` and missed | strategies, and a spot with nothing solved, go into any storage | `strategies_open_where_only_compact_fits` |
| the path of a GTO Wizard file or a saved hand went into the file with its folded ranges, also where nobody typed it (both ranges from one file); a ladder's folder and files; a report's request as sent | the kind of source and the line; taken out of older files on opening | `a_saved_spot_does_not_follow_a_file_edited_later` |
| names that did not say what ran: a 3-way rake from a cash preset or `equity.rake` ("none"), Pio's algorithms ("dcfr"), an averaging weight for Pio's algorithms and pcfr+, Fast mode's target, ICM stacks | from the game as built; `effective_stack` and `table` | `a_file_names_what_ran`, `a_three_way_file_names_its_rake` |
| a read-only `.theta` replaced, a link replaced by a file, no sync before the older file goes | `files::save_with` | `over_a_link_a_locked_file_and_a_device` |
| `max_memory_mb` kept in a 3-way file | not | `a_three_way_file_names_its_rake` |
| a cache reader between a store's two renames took the answer away | it leaves a store under way alone | `a_reader_leaves_a_store_under_way_alone` |
| an f32 spot set aside and read back in 16 bits without a word, its exact file gone | said in every answer (`storage_note`), the exact file kept until the spot is closed | `spill.rs` |

Second read: a report wrote the whole player model (its name, VAULT's path, who it was counted from): now the numbers the solve reads, under a neutral name (`a_report_says_nothing_of_whose_model_it_was`). Checked where else a model could
go into a file: nowhere. A 2-way spot keeps the nodelocked strategies, not the model; models before the flop need the enumerated engine, which writes no file; ladders, `.cfr` settings and 3-way spots take none. What a request names and cannot be read is said
when the report is saved. A small file saved again in f32 keeps the names of the solve it came from.

Fixtures added with the program from before this merge: nodelocks (a whole decision with earlier play kept, some hands of one), a ladder, ICM, FGS, a progressive bounty, rake, pcfr+, pio_cfr, a flop, `strategy16` of compact and
low memory; 3-way bunching, rake, ICM and `strategy16`.
