# theta-history

Hand histories, the compatibility layer between theta and the files other programs write (layer 2,
[docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md)). Moved out of theta-preflop (`history`) and theta-api in refactor
phase 4 ([docs/REFACTOR_2026-12.md](../../docs/REFACTOR_2026-12.md)). Depends on theta-preflop (betting model, hand
classes, cards, bounties) and theta-runtime only.

| Module | What |
|---|---|
| `lib.rs` (`import`, `decode`, `SUPPORTED_SITES`) | HRC's import: about twenty sites' tournament hand histories into one model, the parser registry and the import worker (`C_pV_`, `C_kk`) |
| `sites/` | One parser per site (PokerStars, Full Tilt, PartyPoker, iPoker, Ongame, Cake, Merge, 888, Winamax, Bovada, Winning, PKR, GG, CoinPoker) |
| `model` | The hand model: seats, events (actions, boards), tournament, the hand's setup for a solve, the push/fold filters |
| `jregex`, `jtext`, `jdate`, `zones`, `xml` | Java library behaviour the parsers depend on (patterns, number and date text, time zones, XML) |
| `tracker` | Hold'em Manager 2 and PokerTracker 4: the SQL HRC sends and the conversion of their rows into hands (`tracker_import`; `crates/theta-tracker` runs the SQL) |
| `writer` | Hand histories written by theta (self-play `hand_histories`, Play's hand log) in PokerStars' format |
| `view` | The JSON view of a hand (`import_hands`, `tracker_import`, My Hands), its one-line summary, the reading of a request's text or file |
| `vault` | The VAULT reader: the owner's hand database (SQLite, `hands` table, one JSON hand per row), opened read-only through `sqlite3` |

Users: theta-study (the review of imported hands, My Hands, the VAULT model builder), theta-library (HRC's number
text), theta-api (the `import_hands`, `tracker_import` and `review_hands` operations). theta-study's `review` turns a parsed hand into its `ReviewHand`; theta-preflop solves it and does not read hands.

Tests: `cargo test --profile fast-test -p theta-history` (the fixtures in `tests/data/history/`: HRC's own parse of
every sample file it reads right and theta's of the others, compared field by field; the writer and tracker conversions).

## Design note: a PHH reader (not built yet)

The PHH format (Poker Hand History, University of Toronto, Kim 2024; arXiv 2312.11753) is the format of the free
research datasets (Pluribus's 10,000 hands, HandHQ's 21.6 million 2009 cash hands, WSOP hands). What theta learned
reading all of them is in [results/phh_2026-12-16/README.md](../../results/phh_2026-12-16/README.md), section 4a. A
reader belongs here, beside the site parsers, as `phh`:

- **Input.** `.phh` is one hand, `.phhs` many hands each under a `[n]` header (about 1,000 per file). Each hand is
  valid TOML, but the hand-written files use multi-line arrays, `#` comments and double quotes: parse with a real
  TOML parser (the `toml` crate), not a line reader. A fast path for the HandHQ files (one key per line) may come
  later, checked field for field against the TOML parse as the Python study did.
- **Into the hand model.** PHH is cash and research data, the model is HRC's tournament hand: the reader fills
  `Hand` (seats in action order, stacks, blinds and antes, events) with `tournament: None`, and keeps what the model
  has no field for (site, table, time stamps, winnings, `ante_trimming_status`) in a side struct.
- **Quirks it must handle** (all seen in the data):
  - heads-up hands list the small blind on p1, but p2 acts first preflop: swap the blinds heads-up (as pokerkit
    does);
  - `starting_stacks = [inf, ...]` on every iPoker hand: no stack depth, so no all-in detection, no SPR; mark the
    hand and let callers skip what needs stacks;
  - a missing small blind (one non-zero blind on p1), extra blinds and straddles;
  - results differ by site (PartyPoker's `winnings` include the returned uncalled bet, Ongame gives
    `finishing_stacks`, PokerStars / Absolute / Full Tilt leave `winnings` out at showdowns, iPoker's are always 0):
    derive results from the actions and shown cards and refund the uncalled part of the last bet;
  - iPoker's shown cards are in the deal line (`d dh p5 TcJd`), unknown ones are `????`; some folded players' cards
    are known (the miner's own seat); some showdowns show no cards;
  - hand ids are integers except Ongame's (`'R5-3659838-643'`); `time_zone_abbreviation` is ET / EDT / BST /
    `GMT-0910`; time stamps are coarse; `table` and `seat_count` are often missing (6-max vs full ring is guessed
    from the highest seat number);
  - Absolute's ante tables (`antes = [1, 1, ...]`, 0.25bb each); Pluribus's `ante_trimming_status = true`.
- **Uses.** A `model_from_phh` operation in theta-study (the PHH reader plus the replay of `model_from_vault`; the
  study's pool models are in `results/phh_2026-12-16/models/`), Pluribus's hands as a reference for Play vs theta,
  and fixtures for the multiway work. Tests: the famous single hands as golden files, and a HandHQ file read twice
  (TOML and fast path) with the same result.
