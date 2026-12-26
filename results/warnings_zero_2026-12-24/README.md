# Warnings and formatting, part 1: the quiet crates (2026-12-24)

Branch `theta-warnings-zero-1`. Only files that no active branch changes (every unmerged `theta-*` and `backup/*` branch
with a commit in the last three days, and the READY list), so it adds no merge conflict.

| | before | after |
|---|---|---|
| Warnings, whole workspace (`cargo clippy --workspace --all-targets`, Linux, default features) | 501 | 338 |
| Warnings in the files covered here | 163 | 0 |
| Warnings in theta-desktop (outside the workspace) | 2 | 0 |
| `.rs` files that are not rustfmt-clean (`cargo fmt --all --check`) | | 488 |

- **Formatting**: 165 files in theta-check, theta-data, theta-desktop, theta-history, theta-hrc, theta-ledger,
  theta-library, theta-pio, theta-play, theta-save, theta-script, theta-server, theta-tracker and theta-update, with
  rustfmt's defaults (edition 2021). The generated time zone tables (`theta-history/src/zones.rs`) are skipped by an
  attribute on their `mod` line; they would have grown from 773 to 4,224 lines.
- **Clippy**: 76 of the 165 warnings fixed in the code, 89 allowed on one function or item with the reason above it. The
  Pio solving walks stay as written.

## Proof that the formatting changes nothing

- Tokens and comments compared before and after. Apart from white space and trailing commas, rustfmt also reorders imports,
  adds or removes the block around a single expression, and adds a semicolon after a final `return`, `continue` or `break`
  (75 places). Nothing else differs.
- Machine code of all 447 units (libraries, programs, tests, examples; no optimisation, one codegen unit): no instruction
  differs. What differs is line numbers embedded as data, and the help text of the ledger example, which includes its own
  source file (it prints only the header, which is unchanged).

## Tests

- Changed crates and every crate that depends on them (`cargo nextest`, `fast-test` profile): 1,123 run, 1,123 passed, 24 skipped, at fb20ac76e.
- The same set on the final code, after the review fixes (a4143c070): 1,123 passed, 24 skipped; these crates have no doctests.
- theta-desktop and theta-tracker (outside the workspace): built, linted and tested; all pass. No golden or fixture changed.

## Independent review

By a separate agent that did not write the change, at fb20ac76e and again at 543ab8921. Verdict: ready. No blocking defect,
no bug behind the warnings. Its findings, all fixed:
- `FlopGame::solve_settled`: `is_multiple_of` would have accepted a check interval of 0, on which `%` stops. `%` is back.
- The reason on a few allows did not fit the function (`encode_pair`, `decode_wide`, `card_removal`, `os.rs`,
  `pio_cfr_hand`): corrected.

Noted, not changed: in `pio_cfr_hand` (theta-pio `walk/pio_cfr.rs`) the comment describes what Pio does with a NaN sum, but
the sum here can never be NaN, because every term goes through `.max(0.0)` first.

Not checked: macOS, Windows, aarch64 and the GPU features were not compiled (for those, only comments and allows changed in
platform code).

## Part 2, for a day with little work in progress

- Whole crates: theta-postflop, theta-preflop, theta-api, theta-study, theta-cards, theta-cli, and theta-payout and theta-runtime
  (active branches work in them).
- Files left out here because an active branch changes them: theta-check `main.rs`; theta-ledger `ledger.rs`; theta-pio
  `session.rs`; theta-server `files.rs`, `http.rs`, `tests/update.rs`; theta-update `bin/theta-release.rs`, `code.rs`,
  `legacy.rs`, `lib.rs`, `release.rs`, `updater.rs`, `tests/publish.rs`, `tests/update.rs`.
- Then `FMT_BLOCKING=1` in `scripts/pre-ci.sh`, and CI's `cargo fmt --all --check` made blocking.
- Warnings that only show with the GPU features or on macOS and Windows.
