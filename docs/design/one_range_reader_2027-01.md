# One reader for the text of a range

F9 of the foundation plan (scan S1, doubles A3), 2 January 2027. Design only, no code yet. "Shown" was run on main 3b8df087f, all readers on the same texts.

**In short:** one strict function in theta-cards turns a text into 1,326 weights or says which part it cannot read. HRC's own reading stays for HRC's files, Pio's for the
commands of theta-upi. The later part of a text counts. Everybody else calls the one function and takes combos or whole hands from it.

## What is there today (shown)

| Text | solver (`set_range_text`) | `range_from_text` | `parse_whole` | `parse_range` | `combo_weights` | `range_weights` | One reader |
|---|---|---|---|---|---|---|---|
| `AhKh` | 1 | 1 | 1, a quarter each | 1, a quarter each | 1 | **1.75** | 1 |
| `AKs, AhKh:0.5` | 3.5 | 3.5 | 4 | 4 | **4.5, AhKh 1.5** | 3.5 | 3.5 |
| `AhKh:0.5, AKs` | 4 | 4 | 4 | 4 | **4.5** | 3.5 | 4 |
| `AKs:0.5, AhKh` | 2.5 | 2.5 | 3 | 3 | **3** | **3.25** | 2.5 |
| `AKs, AhKh:0` | 3 | 3 | **4** | **4** | **4** | **4** | 3 |
| `AhKh, AhKh` | 1 | 1 | 2 | 2 | **2, AhKh 2.0** | **2.5** | 1 |
| `AKs:50`, `AKs:1.5`, `AsAs`, `150%` | refused | refused | refused | **an empty range** | refused | **an empty range** | refused |
| `AKs:.5` | 2 | 2 | refused | **an empty range** | refused | **an empty range** | 2 |
| `aks` | 4 | refused | refused | nothing read | refused | nothing read | 4 |
| `A♠K♠`, `AKs@50%` | refused | 1, 2 | refused | not read, empty | refused | not read, empty | 1, 2 |
| `JTs-65s` | **4: 65s alone** | **4** | **4** | **4** | **4** | **4** | refused |
| `AJs-KQs` | **4: KQs alone** | **4** | **4** | **4** | **4** | **4** | refused |

- The solver's reader and `range_from_text` agree: 60,000 random texts of hands, spans, `+`, weights and (every second text) single combos, no difference in a bit of the f32 weights.
  They only differ in what they refuse. So the one reader is those two, and it takes what either of them takes.
- The last two rows are new: a span between hands with different high cards. Every reader takes the lower hand and drops the rest without a word, the solver too.

## Types (theta-cards, `range_text.rs`)

```rust
/// A range somebody typed: a weight from 0 to 1 for each of the 1,326 combos.
pub struct ReadRange { combos: Vec<f64>, pub notes: Vec<String> }

pub fn read(text: &str) -> Result<ReadRange, RangeTextError>;

impl ReadRange {
    pub fn combos(&self) -> &[f64];
    /// For a solver: as it keeps them.
    pub fn as_f32(&self) -> ComboRange;
    /// For what has no place for suits: each hand's mean over its combos, and the hands that had only some of them.
    pub fn whole_hands(&self) -> (Range, Vec<HandClass>);
    pub fn has_hands(&self) -> bool;
}

/// The part as it was typed, and why: no hand, no number, a weight outside 0 to 1, one card twice,
/// a span between hands that share no high card, a group that does not close, no text at all.
pub struct RangeTextError { pub part: String, pub why: Why }
```

One error for all, with the code `range_part` that the app marks in the field already. It replaces `RangeError`, `ComboRangeError` and the sentences of gtow.rs, postflop.rs and args.rs.

**What it reads:** `AA`, `AK`, `AKs`, `77+`, `ATs+`, `99-66`, `A5s-A2s`, `AK-A8`, `Kx`, `Kx+`, `Kx-Tx`, `AhKh`; a weight as `:0.5`, `:.5`, `@50`, `@50%`; groups `[50]...[/50]`; `20%`,
`100%`, `ATC`, `Any Two` as a whole text; 1,326 numbers. Between the parts a comma, semicolon, blank or new line. Small and capital letters, suit signs, quotes around the whole text.

## A hand and its combo in one text: the later one counts

`AKs, AhKh:0.5` is AKs with AhKh at half. `AhKh:0.5, AKs` is all of AKs.

- **Why not "the exact one counts":** it would make the second text 3.5 combos. But postflop_solve, postflop_solve_multiway, bunching and the app read it as 4 today. Saved spots keep their text, so
  solving one again would give other numbers.
- It is also the rule for two hands (`AA:0.5, AA`) in every reader, so there is one rule and not two.
- Who meant the other thing is told. If a hand takes back a combo before it, `notes` says: "AKs comes after AhKh:0.5 and counts for it too." (`range_from_text` has such a note.)

## Who calls it

| Caller | Today | Then |
|---|---|---|
| postflop_solve and a folded range (study spots.rs `check_range`, `set_range_text`; spots/bunching.rs) | Pio's, then HRC's; `range_from_text` | `read`; the engine gets 1,326 numbers, as it does for a GTO Wizard range |
| 3 players and more, locks too (api multiway filled_in.rs, typed.rs; datagen/draw_list.rs) | Pio's only | `read` |
| gtow_range, so every form of the app (library gtow.rs) | its own | `read`; its own text reading goes |
| hand_categories (study postflop.rs) | `range_weights` | `read` |
| a postflop calculation of the preflop solver, and its locks on a board (nash/montecarlo.rs) | `combo_weights` | `read` |
| locks before the flop (nash.rs, nash/session.rs, nash/montecarlo.rs) | `parse_whole` | `read`, `whole_hands` |
| range, equity, tracker, add_range (api lib.rs, tools.rs, tracker.rs, library.rs) | `parse_range`, which passes over what it cannot read | `read`, `whole_hands` |

**The doors.** HRC's reading (`parse_range`, `parse_combo_range_checked`, `range_warn`) moves to `hrc_range.rs` and is called for HRC's files and clipboard only: theta-hrc settings.rs,
preflop abstraction/config.rs, nash/branch.rs (it reads back what it wrote for HRC), gui/library.rs (HRC's library and its paste). Pio's (`ComboRange::parse` as it is) moves to theta-pio for `set_range`.
`Range::parse` keeps its name, as some hundred tests call it, and becomes `read` and `as_f32`. A line in check-arch.sh refuses the two doors' functions anywhere else.

The app's `hand.js: parseRange` reads only texts the server wrote. It goes when those answers carry weights; not in this piece.

## What moves

Only answers to a text that was misread:

1. hand_categories with a single combo: 1 combo, not 1.75. (The 1.8 in the scan.)
2. A postflop calculation and a lock on a board with a hand and its combo, or a combo named twice: weights are no longer added up. A weight above 1 is refused.
3. Locks before the flop, range, equity, tracker with a hand and its combo: the mean of the four, six or twelve combos, not the sum cut at 1 (`AKs:0.5, AhKh`: 0.625, not 0.75).
   Single combos alone stay as they are (`AhKh`: a quarter of AKs), with a note.
4. range, equity, tracker, add_range refuse a part they cannot read. Today they leave it out and say so in `range_warnings`, or answer for an empty range. `range_warnings` stays for the notes.
5. `JTs-65s` and the like are refused everywhere, in words: "JTs-65s: write each hand, as JTs,T9s,98s". Reading it as all five hands would be a new notation; not in this piece.
6. `[50]AKs[/40]` is refused. Today the 50 counts.
7. Texts one of the readers refused are read (`aks`, `:.5`, suit signs, `@50%`).

**To be measured before the code, not known yet:** weights in groups (`[33]`) and `@33` are worked out in f32 today and would be in f64: a last digit can differ. If it does, the reader
works them out as today.

## Files

A saved spot keeps the text and, apart from it, its solved numbers. Opening one checks the text (`check_words`). A file with `JTs-65s` in it would then no longer open. So for a file a text that
only the old reading takes is no error: it opens with its numbers and a warning, and solving it again from its settings asks for the range. Until the freeze (F7) that is the one place outside the doors
that still asks the old reader.

## Commits

1. `range_text.rs` with its tests; nobody calls it. Tests: the table above; every text of the goldens and tests that the old readers take gives the same bits; random texts against the solver's way.
2. The solver, three players and more, bunching, gtow_range. No golden number moves.
3. hand_categories, the postflop calculation and its locks (points 1 and 2). Each with a test that fails today.
4. Whole hands: locks before the flop, range, equity, tracker, add_range (3 and 4). `range_warnings.rs` and `range_typos.rs` say what is refused now.
5. The doors: HRC's and Pio's readings move, the check, ONE_PLACE.md (two lines become one), USAGE.md.

Speed: a text is read once a call, outside every solve.

## To decide

1. **The later one counts** (my proposal) or the exact one.
2. **range, equity and tracker become strict** (4). It follows from "one strict reader", but a script that relied on the warning gets an error.
3. **Single combos where only whole hands have a place:** the mean with a note (my proposal, no answer moves) or refused, as the app does already (`readHands`).
