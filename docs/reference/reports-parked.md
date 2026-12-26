# Reports are not saved to files

Theta does not save reports to a file for now, and opens none (owner, 2026-12-26). Export the numbers as CSV. Reports run, show and export as before. Everybody who
tries reads the same two sentences, from one place: `said::reports_parked` in `crates/theta-runtime/src/fault/said.rs`, code `file_parked`.

| | |
|---|---|
| Closed | `postflop_report_save`, `postflop_report_load`; every operation given a report file to read (`file`, `path`, `input`); `file_kind` (kind null); the command line with them; in the app Save Report, the automatic save, the recent files and the lists of a folder |
| Stays, unused | the reader and writer (`theta-save/src/report.rs`, `theta-study/src/report_file.rs`), `r.file(doc)` of `app/js/simsreport.js` |
| Stays tested | by `theta_study::report_file::inside::{save, load}`; no operation, option or environment variable leads there |

**To open them again:** let `save`, `load`, `given` and `kind_of` in `theta-study/src/report_file.rs` pass (`save_load_kind` there says which way in was forgotten), give the
two operations their descriptions back, and take back the app's part from the commit that made this page. What is left before that is on the branch `theta-format-reports` (every
field listed and explained, told when unknown; the version of the numbers; the memory limit), with the five points of its reader:

1. The units with tournament payoffs: the parts of WHY are shares of what the pot is worth in prizes; no EV share of the pot is given.
2. An EV with tournament payoffs is the player's whole prize equity, in chips it is counted from the flop: said in the list of fields.
3. The memory of a made file is counted three times higher per value.
4. The tests see a changed or dropped number, and a file that says its unpacked size. `every_field_of_a_report_is_listed` still fails there on its comparison of the saved report with the opened one.
5. The list says that unknown names inside `game`, `tournament` and the blocks of `spot` are not told, and what `why.lines[].from[].amount` is.
