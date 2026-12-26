# `.cfr` files are parked

Theta does not open or save PioSOLVER's `.cfr` files for now (owner, 2026-12-26). Save as `.theta`: one file with everything in it. Everybody who tries one
reads the same two sentences, from one place: `said::cfr_parked` in `crates/theta-runtime/src/fault/said.rs`.

"Export to Pio…" on the Preflop page is another thing and stays: it writes the spot (pot, stacks, ranges), no `.cfr`.

## Why

Theta's `.cfr` files were read back by Theta only, with a settings file beside them. They were never opened in PioSOLVER, and what is known of the format says that
they would not open rightly there (below). For Theta itself a `.theta` is better in everything: regrets, nodelocks, bonuses, the settings, in one file.

## What is closed, what stays

| | |
|---|---|
| Closed | `postflop_save`, `save` of `postflop_solve` (said before it solves), `postflop_load` (`resolve` and `contents` too), `file` of `postflop_node` and the others, `file_kind` (kind null), `--save` of the command line, `dump_tree` and `load_tree` of `upi` and of the `theta-upi` program (typed or in a script); in the app the format, the Open filter, the File menu's export and the file association |
| Stays, unused | the reader and writer (`theta-pio/src/cfr.rs`), the settings file beside it, its nodelocks and the digest of its tree (`theta-study/src/spots`: `cfr_locks.rs`, `cfr_tree.rs`, the second half of `load_spot_as`, `saving.rs`, `weight.rs`) |
| Stays tested | the tests of that code call it from inside: `spots::cfr_parked::{load, save}`, `Session::execute_cfr`, `theta-api/tests/cfr_inside`. No operation, option or environment variable leads there |

To open them again: let `opens` and `saves` in `theta-study/src/spots/cfr_parked.rs` pass, take the question out of `Session::execute`, give `file_kind` its kind back, and
put the format back into `app/js/files.js` and the desktop's `store.rs`, `menu.rs` and `tauri.conf.json`. The test `no_operation_opens_or_saves_a_cfr` then says which way in was
forgotten.

The shared setup of a spot (one list of inputs for every way in) has not been carried over to `.cfr` files. It comes with them: the settings beside the file then hold the same
`inputs` as a `.theta`.

## What a right `.cfr` for PioSOLVER needs

Read from notes on the program's own reading and writing of the format (`hiros-rs/re/NOTES.md` in the development repository; not part of this one), not proved with a file:

- **The starting pot** in every 64-byte record: 16 bits at `+0x32`, the higher 16 at `+0x38`, beside the players' chips at `+0x2e` and `+0x30`. Theta writes 0.
- **PioSOLVER's card numbers**: As = 0, Ah = 1, Ad = 2, Ac = 3, Ks = 4 … 2c = 51. Theta writes its own, 2c = 0 … As = 51, so the board would be another.
- **The effective stack** in the root's payload (`+8`). With 0 the program takes the most chips any line puts in, which is too little where nobody is all-in.
- **Rake and tournament payoffs**: a terminal with either carries a flag and a payload of three amounts. Theta writes neither, so a raked spot goes out without rake.
- **The players' chips on chance records**, which Theta leaves at 0.
- **Reading**: strategies are packed with zstd there; Theta's reader takes only an unpacked block.
- Not known: whether the two range planes are in Theta's order of the 1,326 hands, and where a text of the tree's information lies.
- **The proof**: one small river saved by PioSOLVER, read here with the pot, stack, ranges, strategies and EVs the program shows; and one of Theta's opened there. Without both, do
  not say that the files are PioSOLVER's.
