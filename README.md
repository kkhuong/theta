# Theta Solver

An open-source poker solver for tournament and cash-game study: preflop and postflop, ChipEV, ICM, FGS, bounties,
satellites and rake, from the command line, a web GUI, or AI agents (MCP).

Theta Solver merges the code of three solvers into one program:

- **pie-rs**: a port of HoldemResources Calculator (HRC) 4.1. Preflop and multiway Monte Carlo, ICM, FGS, hand histories.
- **hiros-rs**: a heads-up postflop solver modelled on PioSOLVER 3, with Pio's command language (UPI).
- **postflop-solver** (b-inary): the techniques of its postflop solving core.

Licence: AGPL-3.0-or-later.

> Status (2026-12-15): under active development; not yet released. Working and tested (1,073 tests): preflop, ICM,
> FGS, bounties, satellites (including milestone), cash rake and bet caps; exact heads-up postflop, faster than
> postflop-solver on its K72r flop benchmark (113 s vs 164 s, same Mac), with ICM, bounties, rake, caps and node locks; exact
> 3-way postflop (river and turn; small flops); the new GUI; estimates before solves; one threads/memory setting.
> In progress: exact postflop inside the preflop solver (experimental), 3-way flops, a visual review of the GUI.

## Install

Needs a recent stable Rust ([rustup.rs](https://rustup.rs)). Builds on macOS, Linux, the BSDs and Windows.

    git clone https://github.com/kkhuong/theta && cd theta
    cargo build --release

The programs are in `target/release/`. For a build tuned to your CPU: `scripts/build-native.sh` (or `.ps1` on Windows).
On a Mac, `cargo build --release -p theta-cli -p theta-server --features gpu` adds the Apple GPU for postflop solves
(used where it measured faster: exact bunching, 4-8x; docs/PLATFORMS.md "GPU").

## Use

    theta icm --stacks 5000,3000,2000 --payouts 50,30,20           # ICM equity
    theta nash --stacks 1500,1200,490 --blinds 100,50 --icm 50,30,20     # push/fold Nash
    theta nash ... --fgs 2                                         # with Future Game Simulation
    theta nash ... --engine mc --iterations 100000000              # multiway Monte Carlo, any tree
    theta nash ... --cash wa-1-3                                   # a live cash game preset (rake, bet caps)
    theta range "22+, A2s+, KTo+"                                  # range size and notation
    theta postflop --help                                          # heads-up postflop (exact)
    theta-upi < script.upi                                         # the same through Pio's commands
    theta play --stack 100 --ante live                             # play heads-up against theta (study, sparring)
    theta-server                                                   # web GUI + HTTP API + MCP server

The GUI is one web app at http://127.0.0.1:8787/ (also the desktop app): preflop and postflop study with node
locking, the range editor, Play vs Theta Solver, My hands, player models, tools (ICM, bubble factors, equity, structures),
files and hand-history import. [docs/GUI.md](docs/GUI.md) is its design, docs/USAGE.md §14 how to use it.

Add `--json` to any `theta` command for machine-readable output. `theta ops` lists every operation and its JSON schema;
`theta call <operation> @args.json` runs one. Solves are cached on disk: asking the same question again answers
instantly (`cached: true`; `cache: false` to solve again, `theta cache stats|clear`; docs/USAGE.md, "Solve cache").

**For AI agents:** run `theta-server` as an MCP server (stdio), or call the HTTP API. Every operation the GUI uses is
available to agents with the same arguments. Guides: [docs/USAGE.md](docs/USAGE.md) (every task), [docs/agents.md](docs/agents.md), [docs/operations.md](docs/operations.md).

## What it models

| | |
|---|---|
| Payouts | ChipEV; ICM (Malmuth-Harville); MTT ICM over the whole field; FGS |
| Tournaments | antes (regular, BB ante), knockout and progressive knockout bounties, satellites (equal seats, bubble prizes, milestone targets) |
| Cash games | rake (share and cap; no flop no drop, GG-style or always), straddles, bet caps, raise limits, bet increments (Washington presets) |
| Preflop | push/fold, raise/call trees, tree scripts, any number of players (Monte Carlo) |
| Postflop | exact heads-up and 3-way solving with Pio-style trees and node locking; any number of players with card abstraction (Monte Carlo) |
| Ranges | HRC and Pio syntax, weights per class or combo; GTO Wizard text, combo arrays and saved trees |
| Study | equity graph, equity buckets and hand categories with strategy per group, range and nut advantage, trainer (quiz with EV loss), flop reports by texture or hand class with best-size sweeps, side-by-side and per-combo grids, blockers |
| Exploits | best response to the current strategies (no re-solve), "trust the read" (restricted Nash response) with a sweep of EV against the read vs worst case, WHY a bet gains (value, bluff, denial, draw: exact split), lock chips with undo / redo |
| Player models | opponent profiles with evidence (measured from VAULT, estimated, or equilibrium) on preflop seats or locked onto a postflop player, with trust the read |
| My hands | hand histories checked against Theta Solver's solves: mistakes worst first in bb, leaks, your stats vs the solve, trend, replay |
| Files | Theta Solver's `.theta` saves (preflop, heads-up and multiway postflop: about a quarter of a `.hrcz`, exact; the GUI's default), HRC `.hrcz` saves and Pio `.cfr` files read and written, hand histories (most sites), PokerStars history export, JSON and HTML exports |

## Trade-offs and assumptions

- **Exact postflop in preflop (experimental).** `nash` with `postflop: {"type": "realization"}` values the flop with
  exact heads-up solves (equity realization, theta-preflop's `realize`). Validation on 8-max 20bb (results/realize2_2026-12-14):
  closer to Octopi than the first attempt (mean gap 2.66-2.72 vs 3.62 points per action) but not as close as the bucket
  model (1.43): the BB defends 53-60 % vs Octopi's 66-69 %. The bucket model stays the default.
- **Multiway postflop.** Exact 3-way solving works on the river and turn; flops fit with full ranges and one bet size
  (0.5-2 GB) and take ~6 (monotone) to ~20 minutes (rainbow) to a max gain under 1 % of the pot. For more
  players, the Monte Carlo solver groups hands into buckets (1024/256/256 per street) with simple bet rules.
  Multiplayer CFR has no equilibrium guarantee, so Theta Solver reports how much each player could gain by deviating.
- **ICM postflop is not zero-sum.** Players outside the pot gain or lose value too, so "exploitability" is reported per
  player.
- **Monte Carlo results vary slightly run to run** (about 1 point per action at 100M hands) unless run on one thread.
- **HRC compatibility:** Theta Solver reproduces HRC's results, including some of its quirks, when `THETA_COMPAT=hrc` is set
  (the tests use it); otherwise the quirks are fixed. See `crates/theta-runtime/src/compat.rs`.
- **Data files** (preflop equity tables, card abstractions) come from HRC and Pio and are compiled into the programs
  in Theta Solver's own format (`.tdat`: exact counts and buckets, zstd), so each binary is one file (about 107 MB;
  `--no-default-features` on theta-core builds a slim one that reads them from `THETA_DATA_DIR`). By default the
  equity tables give exact `count / total` values; `THETA_COMPAT=hrc` gives HRC's doubles bit for bit (they differ
  in the last bit for 42 % of the three-way entries). The seven-card evaluator table is generated at build time.
- **Speed and memory:** speed settings (threads per part, batch sizes, CPU or GPU) are measured per machine: `theta tune`
  (~1 min; a ~15 s quick run happens by itself before the first solve; `THETA_TUNE=off` to skip). Otherwise
  all cores by default (`THETA_THREADS` or `threads` per call to use fewer); postflop and Monte Carlo solves bigger than
  half the free memory are refused before they start (`THETA_MEMORY_MB` or `memory_mb` to change). See docs/USAGE.md §15.
  Heads-up postflop builds the suit-isomorphic tree (a monotone flop in about a third of the memory, same results).

## Repository

| Path | What |
|---|---|
| `crates/theta-cards`, `theta-payout`, `theta-runtime` | foundations: cards, evaluator, ranges, equity; ICM, bounties; tuning, threads, memory |
| `crates/theta-preflop` | preflop engine: trees, Nash and Monte Carlo solvers, FGS, MTT, equity realization |
| `crates/theta-postflop` | postflop engine (DCFR) for 2 and 3 players |
| `crates/theta-pio` | Pio compatibility: the command language (program `theta-upi`), `.cfr` files, PioSOLVER's own walks |
| `crates/theta-api` | every operation as JSON in, JSON out |
| `crates/theta-cli`, `theta-server` | the `theta` command; the web GUI, HTTP API and MCP server |
| `crates/theta-library`, `theta-save`, `theta-hrc`, `theta-script` | structures, saved ranges, GTO Wizard import; Theta Solver's `.theta` saves; HRC's `.hrcz` files; tree scripts |
| `crates/theta-data`, `theta-update`, `theta-desktop`, `theta-tracker` | table builder, updater, desktop app, tracker import |
| `crates/theta-check` | cross-check against postflop-solver |
| `docs/` | design notes, platform notes, agent guides, the merge plan |
| `results/` | saved benchmarks and solver comparisons |

## Development

    cargo test --release --workspace --exclude theta-check

Tests compare against results recorded from HRC (`fixtures/`) and against postflop-solver (`theta-check`). Releases:
`scripts/ship.sh` (maintainer only). Design history: [docs/DESIGN.md](docs/DESIGN.md). Architecture and the
refactor in progress: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/REFACTOR_2026-12.md](docs/REFACTOR_2026-12.md).

## To do

Not scheduled yet:

- **Linux.**
  - aarch64 Linux (Graviton, Ampere, Raspberry Pi): fix theta-pio's `c_char` type so it compiles (docs/PLATFORMS.md, Issues 1).
  - Run `scripts/linux-test.sh` on both architectures.
- **x86_64 speed.** One binary that picks AVX2 + FMA at run time. The portable build sends fused multiply-adds to the C
  library, which slows the postflop solver; today the workaround is `scripts/build-native.sh`.
- **GPU off macOS.** The GPU solve path is Metal only, so Linux and Windows solve on the CPU. A CUDA / HIP runtime
  layer exists (feature `gpu-rt`, docs/PLATFORMS.md; untested on real hardware); porting the DCFR kernels onto it is
  worth it only on a GPU machine, and only where it measures faster.
- **Big Linux servers.** Measure transparent huge pages for the solver arenas, and NUMA-aware threads on multi-socket
  machines.
- **After the refactor.**
  - **Code quality (Kevin, 2026-12-16):** `cargo clippy` as a merge gate (`-D warnings` in `scripts/integrate.sh`);
    named settings structs for the 36 functions with too many arguments; one coverage measurement (`cargo llvm-cov`)
    and tests where engine code is uncovered; `// @ts-check` type checks in the app's JavaScript.
  - **Split theta-pio's big files later:** `session.rs` (21k lines) and `street0.rs` into modules by command group.
    Not in the refactor (Kevin, 2026-12-16): compatibility code that rarely changes, with a documented size exception
    in `scripts/check-arch.sh` until then.
  - **EQ / EQR later (Kevin, 2026-12-17):** preflop EQ against three or more opponents, and EQ / EQR for multiway
    postflop solves (`postflop_solve_multiway`) and hands opened in the preflop viewer.
  - **UI review pass:** every page against what GTO Wizard users expect, after EV / EQ / EQR and the light-only,
    no-scroll range changes.
  - **Order after the refactor (Kevin, 2026-12-17):**
    1. **Safety layer and tooling, first:** debug assertions on in tests; an AddressSanitizer run of the suite;
       differential tests of every fast kernel against a safe reference (random boards, ranges, trees); index types
       that can only hold valid card / combo / class indices; compile-time-checked layouts where possible; Kani
       (model checking of `unsafe` blocks) and clippy's unsafe lints (`undocumented_unsafe_blocks`,
       `multiple_unsafe_ops_per_block`) evaluated; a `checked-kernels` build switch. Applied to every existing
       `unsafe` module.
       **Unsafe gate (Kevin, 2026-12-17):** every `unsafe` site is listed in `safety/unsafe_sites.toml` with its
       `SAFETY:` notes, safe variant (`checked-kernels`), random-input differential test, Kani proof or Miri test,
       and AddressSanitizer coverage (memory-mapped files: validation at load); an impossible check needs a written
       reason. A static check on every commit / push, the heavy checks in `integrate.sh` when a merge touches an
       unsafe module, AI review of changed `SAFETY:` claims. New or changed unsafe code must pass at once.
       **Burn-down list — must reach 0, do not forget:** the ~85 older unsafe blocks (arena, simd, gpu, gpu_rt,
       mapped) that predate the gate sit in `safety/burndown.txt`; the gate allows them but the list may only
       shrink. Bringing it to 0 (and deleting the file) is part of this step, before the micro-optimisation pass.
    2. **Micro-optimisation of the engines, profile-driven,** each change A/B-measured and behind the safety layer:
       the range-table layout below; the 3-way showdown kernels (256-entry tables / index masks, then explicit SIMD as
       an experiment); unchecked reads only where the A/B shows ~2 %+; then the rest of the hot paths by profile.
       **Down to the micro level, over the whole merged codebase (Kevin, 2026-12-17):** profile every benchmark
       (preflop Nash, FGS / ICM, MC, postflop river / turn / flop, 3-way, Pio import); read each hot function down to
       its assembly (bounds checks left in, loops that do not vectorise, divisions, branches, f64 where f32 is
       enough); sweep the rest for cheap wins (allocations and clones in loops, hashing, `Vec<Vec<_>>` → flat arrays,
       struct layout, inlining across crates); and try build-level gains that change no code: PGO
       (profile-guided optimisation) and `target-cpu` builds for this Mac.
    3. Multiway leaf net, then warm-start nets (below).
  - **First in the speed queue (Kevin, 2026-12-16): range-table layout for FGS and enumerated preflop.** Their time
    goes into scattered reads of the range tables; lay the tables out in the order the solvers read them, keeping the
    same additions in the same order (bit-identical answers), measured with `scripts/bench.sh ab`. Free summation
    order (the same goal by reordering sums) gave only 3-8 % and moved fictitious-play results past the
    iterative-solver bar, so it stays dropped unless SIMD on top of the new layout makes it worth 20 %+
    ([results/speed_fgs_icm_2026-12-16/README.md](results/speed_fgs_icm_2026-12-16/README.md)).
  - **Next (Kevin approved, 2026-12-16), after the range-table layout:**
    1. **Multiway leaf net:** EQR for pots that see a flop three-way (open + flat + BB, called squeezes). Today those
       ends use averages ("kind means"); train on exact 3-way flop solves from theta-postflop's 3-player mode (now
       2-4.5x faster), check against held-out exact solves and the 3-way benchmark spots.
    2. **Warm-start nets:** predict a flop's starting strategy from texture and ranges, then let CFR finish (Brown &
       Sandholm's strategy-based warm start), so answers stay exact and only iterations are saved; measured on the
       flop report and K72r.
  - A batch runner for many solves.
  - LBR (local best response) strength tests of Play vs Theta Solver and the preflop solvers.
  - Multiway abstraction.
  - A value net for ICM spots: a first ICM leaf net exists (`postflop: leafnet` with `icm: true`, experimental, 100
    training spots; error vs exact ICM flop solves 5.9 % of the pot's prize swing against 16.6 % for the chip net).
    Next: a full data run (about 80 spots an hour on the whole Mac: 1,000 spots ~12 h, 5,000 ~2.6 days; training
    ~15 min) and a preflop check against reference charts. Skipped for now (Kevin, 2026-12-16); details in
    [results/gtopen2_2026-12-16/README.md](results/gtopen2_2026-12-16/README.md).
  - Safe re-solving on the turn in Play vs Theta Solver.
  - Raise `min_n` for VAULT player models if small cells prove noisy.
  - More hand data: bought tournament hand histories (leaning Poker Pro Hands) and the free PHH dataset, for player
    models, Play's opponents and real folding ranges in bunching
    ([docs/research/hand_history_sources_2026-12-16.md](docs/research/hand_history_sources_2026-12-16.md)).
- **Research ideas.** Details, sources and experiment designs:
  [docs/research/methods_2026-12-15.md](docs/research/methods_2026-12-15.md). Top 5 by value for effort:
  1. HS-DCFR schedules: α, β, γ that change during the run (E10, about half a day).
  2. Warm starts across related solves: size sweeps, stack variants, report flops (E11).
  3. LBR plus AIVAT and anytime-valid stopping for Play vs Theta Solver (E6, extended).
  4. 3-way flops in 18 GB: stochastic rounding plus 16-bit last-iterate storage (E13).
  5. River-card (public chance) sampling in the postflop kernel (E12).

  New ideas (no published version found):
  - **N1** Warm starts across boards through rank-preserving card maps.
  - **N2** River-card clustering, with the cost of the abstraction reported as exact exploitability.
  - **N3** Bet-size gradient from one converged solve (envelope theorem) instead of sweeps. It would also help Play vs
    Theta Solver size its bets.
  - **N4** An ICM correction learned at 3–4 players and used at 5–9.
  - **N5** Instant local re-solves for study edits, then a warm full re-solve.
  - **N6** Player models as confidence intervals from hand counts, solved with constrained CFR.
  - **N7** Report flop subsets chosen by weighted quadrature, with the subset's error measured.
  - **N8** Judge preflop's postflop models by exploitability in an exact-flop game.
  - **N9** Monte Carlo preflop control variates with a closed-form realization baseline.
- **Ideas, round 2:** practitioners, products and a brainstorm of 34 ideas.
  [docs/research/ideas_round2_2026-12-15.md](docs/research/ideas_round2_2026-12-15.md). Top 10:
  1. I1: simplify with a price tag. One size, pure or thresholded strategies, each with its exact EV loss.
  2. I20: break-time ICM table packs, solved locally.
  3. I8: range-painting trainer, graded by best response.
  4. I9: spaced repetition of your own mistakes.
  5. I13: empirical-Bayes shrinkage for VAULT models, replacing the hard `min_n`.
  6. I15: ICM-vs-ChipEV twin view, with risk premiums.
  7. I16: hand history to tournament spot, with payouts and field rebuilt.
  8. I17: stack-off threshold cards.
  9. I19: deal calculator (ICM, FGS, continuation).
  10. I27: an explain-node operation for agents.

  Others:
  - Study tools:
    - I2 rule extraction with its EV cost;
    - I3 personal strategy book;
    - I4 tree doctor;
    - I5 turn and river aggregate reports;
    - I6 multiway heuristics;
    - I7 diff of two solves.
  - Training:
    - I10 study priority by EV at stake;
    - I11 novelty spots;
    - I12 puzzles.
  - Player models: I14 confidence-gated exploits.
  - ICM and MTT:
    - I18 ICM model sensitivity band;
    - I21 personal risk preference;
    - I22 pool bots in Play;
    - I23 3-handed ICM Play;
    - I24 mystery-bounty tracker.
  - Solver:
    - I25 rare-line refinement;
    - I26 PHH import and export.
  - Agents and GUI:
    - I28 trust panel;
    - I29 mistake model;
    - I30 overnight study agent.
  - Bold, from other fields:
    - I31 final-table endgame tablebases;
    - I32 ensemble opponent forecast;
    - I33 win-probability-added for tournaments;
    - I34 exploit Sharpe ratio.

  Also:
  - An MTT opening book: pre-solved common spots, checked before solving.
  - Push/fold tablebases under about 15bb.
  - A blunder check ranked by EV lost.
  - Satellite and bubble strategies that maximise EV with a floor on reaching the next pay jump.
  - A combined stake across simultaneous tournaments.
  - Opponent scouting reports from VAULT models.
- **Neural methods (later).**
  - Warm-start nets that predict starting strategies, so CFR stays exact.
  - Fast FGS / ICM nets with exact fallback.
  - Value nets for depth-limited and multiway solving, checked with LBR.
  - Learned hand clustering for abstraction.
  - Opponent nets built on the VAULT player models.
