# A preflop hand stands in its file once

Design for F16 of the foundation plan, 2 January 2027; the deciding test is built and passes (section 3). Needed before the file format is frozen (F7).

**In short.** A `.theta` file of a hand before the flop says the hand twice: in Theta's words (`settings.inputs`) and in HRC's (`settings.hrc`), and a checksum over both keeps them together. Theta solves from the first,
and reads the second only for what an HRC file needs, the app's form and an answer's `settings`. It should say the hand once. HRC's words are made from it where an HRC file is written; a hand that came
from HRC keeps HRC's own text, as an enclosure nobody reads but that writer.

## 1. What there is

| | Who reads it | |
|---|---|---|
| `settings.inputs` (`theta-save/inputs.rs`) | the solver, groups, line, flop values, the grain | whole and typed; an unknown word is refused |
| `settings.hrc` | `theta-hrc/format.rs` (writes `settings.json`), `handconfig.rs` and `handconfig/hrc.rs` (the form, where the tree is HRC's), `edit.rs` (card groups, in both), `leafnet.rs` (`by_hrcs_words`), every answer with `settings` | untyped JSON |
| `settings.sha256` | `inputs.rs: from_file` | over both, the state and the accuracy |

In memory they are one JSON object, HRC's with Theta's words among them (`OURS`), and `without_ours` takes them out again in 15 places. Every question is asked as "`Inputs` if there, else HRC's
words": `hand_of`, `card_groups`, `starts_later`, `has_card_groups`, `players_in_a_pot`, `line_of`, `grain_of`.

**Two hands hide in this.** One Theta solved: everything HRC needs can be made from `inputs`, but for names somebody typed (a payout structure's). One read from HRC's file: its JSON has parts Theta does not know and an
order of its own, and `.hrcz -> .theta -> .hrcz` must give the same bytes, as it does today. So its text has to be kept.

## 2. What it becomes

    pub struct Settings {                         // in memory and in the file, typed
        pub hand: Inputs,
        pub names: Names,                         // what was typed and is no rule: the payout structure's name
        pub method: Option<Method>, pub fingerprint: String, pub stale: Option<String>, ...   // as today
        pub from_hrc: Option<OfHrc>,              // HRC's settings.json as it came, or none
    }

- `Save.settings` is this type, no JSON. The seven questions become methods of `Inputs`, with one answer.
- **HRC's door** (`theta-hrc`) does both directions: `inputs_of` when a file comes in (there today), and new `hrc_settings(&Settings) -> Value` when one is written: the enclosure as it is if the hand has one, else made
  from `hand` and `names`. `handconfig.rs: settings_of` builds these words from a call's arguments today; it then builds `Inputs` like a solve does and asks the door.
- **A hand changed since it came from HRC**: the only change that touches its settings is the card groups (`edit.rs`). It changes `hand`, and the same entry of the enclosure, in one function of the door, which
  then checks that reading the enclosure gives `hand` again. That check is also what replaces the checksum's promise when a file is opened: `inputs_of(from_hrc) == hand`, else the file is damaged.
- An answer's `settings` stays in HRC's words, made by the door, so the app and scripts see no change.

## 3. Commits

1. Tests first. For every hand of the goldens, the fixtures and the random files of `preflop_files`: HRC's words made from `inputs` are the ones kept today, key for key in the same order. What differs is the list of what
   `names` must hold, or of what `inputs` lacks. **This decides whether the design holds; it is done before anything else and its result is put on this page.**
   **Result (2 January 2027): it holds.** `theta-api/src/nash/hrc_words_tests.rs` makes HRC's words from `inputs` alone for 79 hands that Theta solved (every kind of tree, rake, antes, straddles, bet
   caps, parts of a chip, bounties, all payout models but `continuation`, a script, the leaf net, two calculations from the flop and the turn, and the whole hands of the goldens): all are the words
   kept today, key for key. Two rules are not in `inputs` but follow from it: raises that the enumerated engine counted are "scripted" in HRC's words, and a street before a calculation's first is
   "off". One thing is written otherwise: the ranges of a calculation that starts later are listed hand by hand, not as they were typed ("22+"); they are the same hands. Nothing was found that `names`
   must hold for these hands; a name typed in the form is still to be looked for. Six hands of the goldens are not solved by the test's short call and are left out.
2. The door writes from `inputs` where there is no enclosure; the file still has both.
3. `Settings` as a type in memory; the seven questions, `OURS` and `without_ours` go.
4. The file says it once; the checksum is over what is there.

## 4. What may move

- `.hrcz` files: not a byte. `.theta` files: smaller, another layout. Files from before are not read (the owner: old files do not matter before the freeze), unless the coordinator wants a reader for them.
- No number of a solve, no fingerprint: that is over `inputs` and the tree already.

**What could go wrong without an error:** a hand Theta solved whose HRC words come out a little different, so that HRC opens another game (test 1, and HRC's own files read back through `inputs_of`); a rule that is in HRC's words
and not in `inputs`, lost in silence (test 1 finds it for the hands we have; the random hands widen that); a file of HRC's whose enclosure and hand disagree after an edit (the check at the door, on writing and on opening).

## 5. Beside the others

F3 (one setting, one definition) and F4 (the bet menu) change `Before` and `After` inside `Inputs`; this changes what stands beside `Inputs`. F8 renames the payout types in it. So: step 1 can begin now, 2 to 4 after F4 and F8
have landed, or the same lines are changed twice.
