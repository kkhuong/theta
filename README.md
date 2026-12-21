# Theta Solver

A free, open-source poker solver for tournament and cash-game study. Preflop and postflop, ChipEV and ICM, on your own
computer: a desktop app, a web app, the command line, or AI agents.

> Status: in development, not yet released. 1,149 tests pass.

## What it does

| | |
|---|---|
| **Preflop** | Push/fold and full raise/call trees for any number of players. ChipEV, ICM, MTT ICM over the whole field, and FGS (Future Game Simulation). |
| **Tournaments** | Regular antes and BB antes (blind or ante posted first), knockout and progressive bounties, satellites (equal seats, bubble prizes). |
| **Cash games** | Rake with cap (no flop no drop, GG-style or always), straddles, bet caps and live presets. |
| **Postflop** | Exact heads-up and 3-way solves with Pio-style trees and node locking. EV, EQ and EQR per combo, per class and per range, the way GTO Wizard shows them. |
| **Fast mode** | Fast answers on a tournament break (about 1.5 % of the pot within a minute, the accuracy always shown, Exact for the full solve), and fast packs solved overnight that answer at once. |
| **Study** | Flop reports by texture or hand class with bet-size sweeps, equity graphs and buckets, range and nut advantage, blockers, a trainer that grades your answers in EV lost. |
| **Exploits** | Best response to a strategy, "trust the read" (how far to exploit against a read vs the worst case), and WHY a bet gains (value, bluff, denial, draw). |
| **Your hands** | Import hand histories (most sites): mistakes ranked by bb lost, leaks, your stats against the solve, replay. Player models from your own data. |
| **Play** | Play heads-up against Theta Solver for sparring. |
| **Files** | Reads and writes HRC (`.hrcz`) and PioSOLVER (`.cfr`) files and GTO Wizard ranges; its own `.theta` saves are about a quarter the size of `.hrcz`. |

## How accurate it is

- **Postflop is exact** (CFR to a set accuracy, typically 0.3 % of the pot). On GTO Wizard's own library spots (40bb
  BTN vs BB, six rivers with the same ranges) EVs agree to 0.01–0.03bb and EQ exactly.
- **Preflop** reproduces HRC's results exactly in HRC mode (`THETA_COMPAT=hrc`); otherwise a few HRC quirks are fixed.
- **Speed:** faster than postflop-solver on its K72r flop benchmark (113 s vs 164 s on the same Mac).

Good to know:

- **3-way postflop** is exact on the turn and river. Flops work with full ranges and one bet size and take about 6
  (monotone) to 20 minutes (rainbow).
- **4+ players postflop** and **multiway preflop** use Monte Carlo with grouped hands: close, not exact. Multiway and
  ICM games have no single "GTO" answer, so Theta Solver shows how much each player could still gain by deviating.
- **Monte Carlo results move slightly between runs** (about 1 point per action at 100M hands).
- **Postflop inside preflop** (valuing the flop with exact solves instead of the default model) is experimental.

## Install

Theta Solver is built from source for now; it runs on macOS, Linux and Windows. One command installs what is missing
(Rust; on Linux your GPU's Vulkan driver), builds with the right GPU support and checks that the GPU really solves:

    git clone https://github.com/kkhuong/theta && cd theta
    scripts/setup.sh                                               # macOS, Linux
    powershell -ExecutionPolicy Bypass -File scripts\setup.ps1     # Windows

It asks before every install (`--yes` for no questions, `--dry-run` to see the plan; `-Yes`, `-DryRun` on Windows) and
ends with a short summary: what it installed and whether the GPU path is active, or why not and the fix. The programs
are in `target-native/release/` (a build tuned for your processor, used only when it gives byte-identical answers;
`--portable` skips it) or `target/release/`; the summary names the folder. Without it, `cargo build --release` builds the
CPU-only programs ([docs/PLATFORMS.md](docs/PLATFORMS.md), "Setup").

## Quick start

    theta icm --stacks 5000,3000,2000 --payouts 50,30,20                 # ICM equity of three stacks
    theta nash --stacks 1500,1200,490 --blinds 100,50 --icm 50,30,20     # push/fold ranges under ICM
    theta nash ... --fgs 2                                               # the same with FGS
    theta nash ... --engine mc --iterations 100000000                    # any preflop tree, any number of players
    theta nash ... --cash wa-1-3                                         # a live cash game (rake, bet caps)
    theta range "22+, A2s+, KTo+"                                        # range size and notation
    theta postflop --help                                                # heads-up postflop solves
    theta play --stack 100 --ante live                                   # play heads-up against Theta Solver
    theta-website                                                         # the web app at http://127.0.0.1:8787/

The app (desktop or web) has preflop and postflop study with node locking, a range editor, Play, My Hands, player
models and tools (ICM, bubble factors, equity, structures). How to use it: [docs/USAGE.md](docs/USAGE.md).

Solves are saved: asking the same question again answers instantly. Theta Solver measures your machine on first use and
uses all cores; it refuses a solve that would not fit in memory before starting it.

## For PioSOLVER users and AI agents

- `theta-upi` runs PioSOLVER's command language (UPI) line by line, with Pio's output.
- `theta-website` is also an MCP server and an HTTP API: every operation the app uses is open to agents with the same
  arguments. Add `--json` to any `theta` command for machine-readable output. Guides: [docs/agents.md](docs/agents.md),
  [docs/operations.md](docs/operations.md).

## How it works

- **[Theta Solver: how it works and how it is built](pdf/theta_solver.pdf)** (PDF guide, 63 pages): what Theta does; how a solver works, from game trees and regret matching to CFR step by step, fictitious play, and why preflop is different; how Theta is built (layers, crates, contracts, guardrails); every technique with what it buys, its costs and whether it is on by default; the experiments and checks against postflop-solver, GTO Wizard and Octopi; a comparison with other solvers; exercises with answers. Sources: [docs/guide/](docs/guide/).

## For developers

    cargo test --release --workspace --exclude theta-check

- How the code is organised: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (and [the guide](pdf/theta_solver.pdf)).
- Every task and setting: [docs/USAGE.md](docs/USAGE.md). Platforms and the GPU: [docs/PLATFORMS.md](docs/PLATFORMS.md).
- What's planned: [docs/ROADMAP.md](docs/ROADMAP.md). Saved benchmarks and solver comparisons: `results/`.

## Credits and licence

Theta Solver grew out of pie-rs (a port of HoldemResources Calculator 4.1), hiros-rs (a heads-up postflop solver
modelled on PioSOLVER 3) and the solving techniques of postflop-solver (b-inary). Licence: AGPL-3.0-or-later.
