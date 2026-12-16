# theta-cards

The card foundation of theta (layer 0, [docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)): one implementation of
each card concept, used by every engine and tool. Depends only on theta-runtime. Made in refactor phase 1 from
theta-core (now theta-preflop), theta-postflop, theta-multiway (now theta-postflop's `multiway`), theta-upi and theta-data ([docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md)).

| Module | What |
|---|---|
| `cards` | Card (`rank * 4 + suit`), CardSet (52-bit mask), HRC's `Board` (cards per street), `BoardCards` (up to five inline), the 1326 combos and their order (2d2c .. AsAh), card text |
| `hands` | Combo tables and the 169 hand classes (HRC's class index: 22 first) |
| `range`, `range_warn`, `ranked` | HRC's 169-class range syntax and its 1326-combo syntax, the parser's warnings, filling a range by a ranking (`sklansky.range`) |
| `combo_range` | `ComboRange`: 1326 weights in the Pio / hiros-rs syntax (`AA`, `TT+`, `AhKh:0.5`, 1326 numbers), the 13x13 grid order (AA first) |
| `eval` | The 5-7-card evaluator by table lookup: `evaluate` (seven cards, the hot path), `evaluate_n` (five to seven); strength 1..7462; views `strength_category`, `packed` / `eval` (`category << 20 \| ranks`) |
| `iso` | Suit isomorphism: HRC's canonical forms and canonical boards; a postflop board's suit classes and combo maps (`suit_iso`, the setwise test) |
| `categories` | Made hands and draws on a board |
| `equity` | Exact equity of every combo against a range on a board (`calc_eq` order) |
| `bunching` | Card removal by the players who folded: exact counting and sampling (`Bunching`), the default 8-max folds; `bunching::panel`: HRC's bunching panel |

Card text: three readers that disagree on edge cases are kept as they were (`parse_card_hrc`, `parse_card`,
`parse_board_pio`; see `src/cards.rs` and theta-api's `golden_ranges` test).

Tests: `cargo test --profile fast-test -p theta-cards`. The evaluator is checked against every evaluator theta had
before on all 157 million 5-, 6- and 7-card hands by `scripts/eval-exhaustive.sh` (about 8 s on 11 threads); the
normal suite checks a sample.
