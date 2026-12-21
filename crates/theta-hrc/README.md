# theta-hrc

HRC compatibility (layer 2, [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)): HRC's files and what only exists to
read and write them or to compare with HRC (refactor phase 3, [docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md)).
Builds on [theta-save](../theta-save/README.md) (the save model and theta's own `.theta` format) and theta-preflop
(the Monte Carlo engine whose state a save holds). No engine depends on it, and theta-save does not.

| Module | What |
|---|---|
| `format` | `.hrcz` / `.hrcv`: HRC's zip of `settings.json`, `state.json`, `gametree.dat`, `nodedata.dat`, `idx.dat` |
| `files` | save files of either format: read (told apart by their first bytes), write by extension, `convert` between `.hrcz` and `.theta`, a file's settings without its nodes (`settings_of_file`, `settings_text_of_file`) |
| `settings` | a hand's `settings.json` in HRC's form: hand, equity model, abstractions, postflop subtree, and back |
| `viewer` | viewer saves (`.hrcv`) and `Viewer`, reading one node at a time (HRC's `idx.dat` / older `index.dat`; a `.theta` through its index) |
| `edit` | HRC's commands on a saved hand: Add Postflop Strategy Data, Change Postflop Abstraction |
| `data` | HRC's small data files: `structures.json` (the built-in structure library), `htmlexport.template` (theta-library reads them through it) |
| `fgsdepth` | The depth rules of HRC's "Future Game Sim." preferences: the rule text, parsing and the depth for a number of players ("Auto Depth"; theta-api's `fgs_depth` and `nash` `depth_rules`) |
| `HrcSave` | the above as methods of a `theta_save::Save` (`use theta_hrc::HrcSave`): `Save::read_file`, `write_file`, `viewer`, `solver` (continue a saved hand), the edits |

**The port's side of the HRC comparisons** (`re/harness` lives in pie-rs and needs HRC's jar): the examples
`parse_cases` (card and range parsing), `rangetools_cases` (range tools), `time_left_cases` (the time-left estimate)
print what the harness compares; the tests `parse_fixtures`, `rangetools_fixtures`, `time_left_fixtures` replay
HRC's recorded answers (`tests/data/`). Left with their crates, because they share test code there:
theta-preflop's `abstraction_dump` example and `abstraction_fixtures` test (their helper also serves the engine's
`mc_fixtures`), theta-library's `lib_cases` (theta-library sits above this crate) and theta-script's `script_tree`.

**Not here, on purpose:** HRC mode inside the engines and foundations (`THETA_COMPAT=hrc`, HRC's own bugs reproduced):
because engines may not depend on a compatibility crate, they take it as an explicit option
(`theta_runtime::compat::Compat`, the hand's `HandSetup::compat` or an argument; refactor phase 6), which the
programs and the API set from the process-wide mode. The 34 checks, file by file, and where each takes the mode from:
[results/refactor_phase6_hrc_option_2026-12-17](../../results/refactor_phase6_hrc_option_2026-12-17/README.md).

Tests: `cargo test --profile fast-test -p theta-hrc` (files written by HRC's own save code read into a solver that
matches what HRC held and written back with the same nodes; `.hrcz -> .theta -> .hrcz` byte-identical; the viewer;
the harness replays). The file-format goldens are theta-api's `golden_formats` (`.hrcz` / `.hrcv` among them).
