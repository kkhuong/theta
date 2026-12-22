# theta as a superset: the merge plan

The request (2026-12-14): build theta from the code of pie-rs, hiros-rs, postflop-solver and anything else
available (other projects here, code online, papers). Copy, refactor and optimise; don't glue. theta must do
everything each of them does.

## Sources

| Source | Taken at | Licence | What theta takes |
|---|---|---|---|
| pie-rs (`../pie-rs`, HRC 4.1 port) | monorepo commit in `docs/SOURCES` | own code (HRC-derived) | all crates: preflop/ICM/Nash/MC engine, ranges, history import, library, .hrcz saves, scripts, API, CLI, MCP/HTTP server, web GUI, desktop, tracker, updater |
| hiros-rs (`../hiros-rs`, Pio-style postflop) | same commit (HEAD; uncommitted work of other agents is not taken) | own code (Pio-derived) | DCFR postflop engine, tree builder, iso, UPI command interpreter (`theta-upi`), harness |
| postflop-solver (`vendor/`, b-inary) | rev 9d1509f | **AGPL-3.0** | techniques and code for the postflop kernel: compressed storage, isomorphic chance nodes, bunching, sorted-strength showdown |
| robopoker (`vendor/`) | clone | MIT | MCCFR / card-abstraction ideas |
| GTOpen (`vendor/`, MatthewPDingle) | 59cee542f (v1.44.3) | Apache-2.0 | ideas, re-implemented in theta's design (`results/gtopen_2026-12-14`, `results/gtopen2_2026-12-16`); copied code only as listed in `NOTICE` |
| papers | | | DCFR (Brown & Sandholm 2019), PCFR+/DCFR+ variants, Johanson 2013 abstractions (already in pie) |

**Licence.** theta is open source under AGPL-3.0-or-later (`LICENSE`), which also lets it take postflop-solver's
code. Releases go through `scripts/ship.sh` to the public mirror named in `release.json`.

**Data files and provenance (decided 2026-12-14).** theta ships the data files it took from pie-rs
(`crates/theta-preflop/data/`, `crates/theta-core/data/` before refactor phase 2: preflop tables, card abstractions, range orders, export template) and the code derived from
reading HRC and Pio; the owner accepts the risk of claims. Where theta can generate a file itself it does (the seven-card
evaluator table comes from `build.rs`, byte-identical to HRC's), but replacing the rest is not a release blocker.
Pio's preflop count tables (`re/bin/pf_tables*.dat`, from hiros-rs) ship too (same decision); Pio's executables never do.
hiros-rs's notes on Pio internals (`../hiros-rs/re/NOTES.md`) are a read-only reference; decompiled code is never pasted.

## Phases

1. **Move in (done 2026-12-14).** Every pie and hiros crate copied into `crates/theta-*`, renamed, one workspace, no
   path dependencies on `../pie-rs` or `../hiros-rs`. All their tests run here.
   - pie-core → theta-core · pie-api/cli/server/library/save/script/data/update/desktop/tracker → theta-*
   - hiros-core → theta-postflop · hiros-cli → theta-upi (binary `theta-upi`, Pio's UPI commands; the crate is
     `theta-pio` since refactor phase 3, with the Pio code of the engine)
   - binary `pie` → `theta`
   - pie-save → theta-save, split in refactor phase 3: the save model and `.theta` stay in theta-save, HRC's `.hrcz` /
     `.hrcv`, `settings.json`, viewer and edits are `theta-hrc`; port pie-save's changes to the side they touch
2. **One set of primitives.** Both cores already number cards `rank * 4 + suit`. Merge into theta-core: one card /
   card-set type, one 7-card evaluator (pie's table lookup; hiros's category view on top; exhaustive equivalence test
   of hand order), one range type with both syntaxes (HRC and Pio), one suit-isomorphism module, one equity module.
   theta-postflop then depends on theta-core only for these.
   **Done (2026-12-16, refactor phase 1):** in the foundation crates theta-cards (cards, ranges in both syntaxes,
   the 5-7-card table evaluator with its category and packed views, suit isomorphism, equity, categories, card
   removal), theta-payout (ICM, MTT ICM / DE-ICM, bounties, satellites) and theta-runtime (tuning, threads, memory,
   interrupts, HRC mode) instead of theta-core; theta-postflop depends on them and not on theta-core. The exhaustive
   equivalence test is `scripts/eval-exhaustive.sh` ([REFACTOR_2026-12.md](REFACTOR_2026-12.md), phase 1).
3. **One postflop engine, faster than both.** hiros's tree and Pio semantics, with postflop-solver's kernel techniques
   (sorted-strength O(n) showdown with card removal, isomorphic chance nodes, 16-bit compressed storage, bunching).
   Target: the K72r SRP benchmark below postflop-solver's 183 s (hiros today: 562 s), `theta-check` still passing.
   Then a Metal path for the regret/strategy loops.
   - **theta's own storage layout (2026-12-15, stream W31, `results/layout_2026-12-15`).** The engine no longer
     stores the solver state as hiros (and Pio's emulation) did, one heap vector per decision: regrets and strategy
     sums (and the 16-bit pair) are rows of one arena per tree (`theta_postflop::arena`), depth-first, allocated once
     from the exact node count; the GPU wraps the same arenas without a copy. The Pio compatibility layer (theta-upi,
     `.cfr`, the Pio walks) reads each decision's row through the same action-major slice, which is Pio's per-node
     shape, so its output is byte-identical (golden test now `crates/theta-pio/tests/golden.rs`). Since 2026-12-18
     the row and list handles are 16 bytes and a decision's action list is shared by every decision with its menu
     (`results/arena_storage_2026-12-18`; UPI output still byte-identical).
   - **Pio out of the engine (2026-12-16, refactor phase 3).** theta-upi is the crate `theta-pio` (program still
     `theta-upi`) and holds the Pio walks, Pio's river order, node sizes, preflop tables and AVX emulation that were in
     theta-postflop; the engine's node types have no Pio fields (Pio's per-decision state is kept beside the tree,
     keyed by `ActionNode::id`). UPI output byte-identical (`results/refactor_phase3_pio_2026-12-16`).
   - **One engine for 2 and 3 players (2026-12-16, refactor phase 2).** The 3-way solver (crate theta-multiway, its
     own tree, solver, showdown and saves) is theta-postflop's 3-player mode `multiway`, on the engine's arenas
     (node bodies and lists in the node arena, regrets and strategy sums as arena rows);
     same results bit for bit, smaller (flop: -25 % peak memory), as fast
     (`results/refactor_phase2_2026-12-16`). theta-core is `theta-preflop`.
4. **One API.** Postflop operations (solve, node lock, export, UPI) in theta-api, so the CLI, MCP, HTTP and GUI expose
   them like pie's preflop ones. `theta` and `theta-upi` binaries both stay.
   **Services out of the API (2026-12-16, refactor phase 4).** pie-api's feature code is split by layer: hand
   histories (pie-core's `history`, pie-api's import and tracker views, the VAULT reader) are theta-history; flop
   reports, My Hands, line stats, quizzes and player models theta-study; Play vs theta theta-play (no theta-api).
   theta-api is the operation registry. A port of a pie-api change to one of those features goes into the service
   crate, its schema into theta-api's operation list (`results/refactor_phase4_2026-12-16`).
5. **Exact postflop in preflop.** Realisation table from many exact solves; pie's Monte Carlo preflop uses it instead
   of the 1024/256/256 bucket abstraction (README plan, steps 3–4).
   - First version (2026-12-14, stream W7): crate `theta-realize` (since refactor phase 2 theta-preflop's `realize`) and `nash` `postflop: {"type": "realization"}`: per
     heads-up flop-seeing end, exact theta-postflop solves on weighted flops with the preflop ranges give each hand
     class its postflop minus check-down EV; the Monte Carlo solver (`mc::realization` hook) adds it per deal; 2
     rounds. 3-way pots: heads-up kind means. Validation: `results/realize_2026-12-14`.
6. **Benchmarks** against Octopi and GTOW, and the referee re-run with a richer tree.

## Keeping in step with pie-rs and hiros-rs

They keep living (other agents work there). theta is a fork from the commit in `docs/SOURCES`. When either moves on,
port the diff (`git diff <rev>..HEAD -- pie-rs/crates`), don't re-copy.
