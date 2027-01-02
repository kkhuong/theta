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
| **Postflop** | Exact 2-way and 3-way solves with Pio-style trees and node locking. EV, EQ and EQR per combo, per class and per range, the way GTO Wizard shows them. |
| **Fast mode** | Fast answers on a tournament break (about 1.5 % of the pot within a minute, the accuracy always shown, Exact for the full solve), and fast packs solved overnight that answer at once. |
| **Study** | Flop reports by texture or hand class with bet-size sweeps, equity graphs and buckets, range and nut advantage, blockers, a trainer that grades your answers in EV lost. |
| **Exploits** | Best response to a strategy, "trust the read" (how far to exploit against a read vs the worst case), and WHY a bet gains (value, bluff, denial, draw). |
| **Your hands** | Import hand histories (most sites): mistakes ranked by bb lost, leaks, your stats against the solve, replay. Player models from your own data. Both are paused and hidden in the app: they have known faults. |
| **Play** | Play heads-up against Theta Solver for sparring. |
| **Files** | Reads and writes HRC files (`.hrcz`), reads GTO Wizard ranges; its own `.theta` saves are about a quarter the size of `.hrcz`. |

## How accurate it is

- **Postflop is exact** (CFR to a set accuracy, typically 0.3 % of the pot). On GTO Wizard's own library spots (40bb
  BTN vs BB, six rivers with the same ranges) EVs agree to 0.01–0.03bb and EQ exactly.
- **Preflop**, asked for HRC's model (`bunching: "none"`, `runouts: 1`), gives HRC's results where HRC is right: the same equilibrium, often
  the same numbers but for the last digits (HRC's equity tables are off there, [measured](results/drop_hrc_mode_2027-01-01)). Its bugs are fixed ([the list](docs/reference/hrc-differences.md)).
- **Speed:** faster than postflop-solver on its K72r flop benchmark (113 s vs 164 s on the same Mac).

Good to know:

- **3-way postflop** is exact on the turn and river. Flops work with full ranges and one bet size and take about 6
  (monotone) to 20 minutes (rainbow).
- **4+ players postflop** and **multiway preflop** use Monte Carlo with grouped hands: close, not exact. Multiway and
  ICM games have no single "GTO" answer, so Theta Solver shows how much each player could still gain by deviating.
- **FGS** (ICM after playing out the next hands) picks how many hands it looks ahead by the players at the table, with HRC's
  default rules: 3 with 2-4 players, 2 with 5-7, 1 with 8 or more. Change it per solve (`--fgs 2`, `"depth": 2`, or the Depth
  field in the app) or set your own rules in the app's Settings. Each hand further ahead multiplies the work.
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

**For AI agents** (Claude Code and others that read skills): say yes when `setup.sh` asks, or run `scripts/install-skill.sh`; by hand, copy [skills/theta](skills/theta/SKILL.md) into the agent's folder of skills.
The agent then runs Theta's programs on your computer with your rights, as you would in a terminal, and writes solves and small files where it works. Theta sends nothing out (its server only asks whether there is a newer version, and the skill turns that off); what you tell the agent goes to the agent's maker as always.

## Your first solve

1. Start the app: `theta-website` from the folder the install named (`target-native/release/theta-website`), and open
   http://127.0.0.1:8787/ in your browser. Keep the terminal open: closing it ends the app.
2. **Tournament spot**: type the blinds as the room writes them (`1000/2000/2000` is a big blind ante), the players left and the stacks
   in big blinds. Press **Solve**: a push/fold spot takes seconds.
3. The grid shows who does what with each hand. Click an action on a card at the top to follow the hand; click a hand for its numbers.
4. **Save** on the first card keeps the solve; **Files** has it again. A solve that runs is in the top bar on every page.

## On the command line

The programs are in the folder the install named; put it on your `PATH` to type `theta` alone.

    theta icm --stacks 5000,3000,2000 --payouts 50,30,20                 # ICM equity of three stacks
    theta nash --stacks 1500,1200,490 --blinds 100,50,0 --icm 50,30,20     # push/fold ranges under ICM
    theta nash ... --fgs                                                 # the same with FGS (automatic depth; --fgs 2 sets it)
    theta nash ... --engine mc                                           # any preflop tree, any number of players; stops once it has settled
    theta nash ... --cash wa-1-3                                         # a live cash game (rake, bet caps)
    theta range "22+, A2s+, KTo+"                                        # range size and notation
    theta postflop --help                                                # 2-way postflop solves
    theta play --stack 100 --ante live                                   # play heads-up against Theta Solver
    theta-website                                                         # the web app at http://127.0.0.1:8787/

The app (desktop or web) has preflop and postflop study with node locking, a range editor, Play, My Hands, player
models and tools (ICM, bubble factors, equity, structures). How to use it: [docs/USAGE.md](docs/USAGE.md).

Solves are saved: asking the same question again answers instantly. Theta Solver measures your machine on first use and
uses all cores; it refuses a solve that would not fit in memory before starting it.

## CPU or GPU: what runs where, and which is faster

Every solve works on the CPU. The GPU is Metal on a Mac, CUDA on NVIDIA cards, Vulkan on others. `device: auto` takes the
one `theta tune` timed faster **on your machine** and says so; what was not timed goes by a stated default, mostly the CPU, and
the answer says that too. `device: gpu` runs on the GPU what it can, the rest on the CPU with the reason.

**In short:** on an M3 Pro the CPU wins nearly everything but exact bunching, deep FGS and solved flops inside a preflop solve; a big NVIDIA card
wins turns and flops, 2-way and 3-way. "3-way" is exactly three players. Nothing here was measured on AMD or Intel GPUs, or on an M-series Max or Ultra.

<!-- device tables: written by crates/theta-runtime/tests/device_table.rs from docs/devices.json -->
**What you solve** (the CPU runs every row)

|  | Street | Mac GPU (Metal) | NVIDIA (CUDA) | Other GPUs (Vulkan) | Faster | `auto` takes |
|---|---|---|---|---|---|---|
| 2-way postflop | river | yes | yes | yes | CPU on an M3 Pro (1.9x, 12 against 23 ms). NVIDIA: from CPU 2.2x (RTX 4090 beside a fast desktop CPU) to GPU 1.3x (RTX 2000 Ada beside a server CPU) | the one `theta tune --quick` timed faster |
| 2-way postflop | turn | yes | yes | yes | CPU on an M3 Pro (1.5x, a bigger tree too). GPU on NVIDIA (RTX 4090 2.2x, RTX 2000 Ada 1.8x); Vulkan took 1.8x CUDA's time per iteration on a 4090 | the one `theta tune` timed faster |
| 2-way postflop | flop | yes | yes | yes, not measured | CPU on an M3 Pro (1.3x; 2.1 to 2.2x on 100bb trees of 2.5 and 4 GB). GPU on NVIDIA (RTX 4090 2.8x, RTX 2000 Ada 1.7x) | the one `theta tune` timed faster |
| Flop reports (many flops) | flop | yes | yes, not measured | yes, not measured | CPU and GPU sharing the flops on an M3 Pro (1.1x faster than the CPU alone, with a player model too); the GPU alone is 1.2x slower than the CPU | the one `theta tune` timed faster |
| 3-way postflop | river | yes | yes | yes, not measured | CPU on an M3 Pro (2.1x). NVIDIA: GPU on most rivers (up to 5.6x), CPU on narrow ranges (1.6x, RTX 4090) | the one `theta tune` timed faster |
| 3-way postflop | turn | yes | yes | yes, not measured | CPU on an M3 Pro (1.3x). GPU on NVIDIA (RTX 4090 3.5 to 5.1x, RTX 2000 Ada 2.7 to 4.4x) | the one `theta tune` timed faster |
| 3-way postflop | flop | yes | yes | yes, not measured | CPU on an M3 Pro (1.4x). GPU on NVIDIA (RTX 3090 2.9 to 4.6x, an older CPU code) | the one `theta tune --thorough` timed faster |
| 4-way postflop | flop, turn, river | **not built yet** | **not built yet** | **not built yet** | CPU only | the CPU |
| Preflop, enumerated engine | preflop | yes | **not built yet** | **not built yet** | M3 Pro, push/fold: level (the CPU 1.03x to 1.06x at 3, 6 and 9 players) | the one `theta tune` timed faster |
| Preflop, Monte Carlo | preflop | yes | yes | yes | CPU: M3 Pro 2.6 to 2.7x, and 1.4 to 2.6x against an NVIDIA L4 (15 threads), 3 to 3.8x against it through Vulkan | the one `theta tune` timed faster |
| Preflop under FGS: its simulated hands | preflop | yes | yes | yes | By depth: the CPU at depth 1, level at depth 2 with 6 players, the GPU deeper (RTX 4090 3.0 to 3.7x, M3 Pro 1.3 to 1.4x; the whole solve there 1.1x) | the one `theta tune` timed faster |
| Preflop with solved flops (realization) | flop | yes | yes, not measured | yes, not measured | GPU on an M3 Pro (19 to 28 % less time than the CPU, 2-way flops; an older CPU code) | the one `theta tune` timed faster |
| Play: Theta's own decisions in a hand | every street | **not built yet** | **not built yet** | **not built yet** | CPU only | the CPU |
| Pio's algorithms, `theta-upi` commands | flop, turn, river | **on purpose not**: they reproduce Pio's own numbers | **on purpose not**: they reproduce Pio's own numbers | **on purpose not**: they reproduce Pio's own numbers | CPU only | the CPU |

**Features** (does a GPU run it; the CPU runs all of them; –: does not apply)

|  | Street | 2-way | 3-way | 4-way | Preflop | Cost or gain against the same solve without it | Changes which device is faster |
|---|---|---|---|---|---|---|---|
| Chip EV with rake | river | yes | yes | **not built yet** | – | CPU time the same (M3 Pro) | 2-way: the CPU's lead 1.9x to 2.6x; 3-way: no (M3 Pro) |
| Chip EV with rake | turn | yes | yes | **not built yet** | – | CPU time the same (M3 Pro) | no (M3 Pro) |
| Chip EV with rake | flop, preflop | yes, not measured | yes, not measured | **not built yet** | yes, not measured | not measured | not measured |
| ICM | river | yes | yes | **not built yet** | – | CPU time: 2-way 1.1x, 3-way 1.2x (M3 Pro) | yes, 3-way: the CPU's lead 2.1x to 5.4x; 2-way 1.9x to 2.2x (M3 Pro) |
| ICM | turn | yes | yes | **not built yet** | – | CPU time: 2-way 1.4x (more iterations to the same accuracy), 3-way 1.4x (M3 Pro) | little: 2-way 1.45x to 1.33x, 3-way 1.31x to 1.59x for the CPU (M3 Pro). An RTX A5000 under ICM, 3-way: GPU 7.6 to 7.8x an iteration |
| ICM | flop | yes | yes | **not built yet** | – | CPU time: 2-way 1.3x, 3-way 1.4x (M3 Pro) | little: 2-way 1.34x to 1.29x, 3-way 1.41x to 1.52x for the CPU (M3 Pro). An RTX A5000 under ICM, 3-way: GPU 6.0x an iteration |
| ICM | preflop | – | – | – | yes | the same time (M3 Pro) | no |
| Satellite, bounties (plain and progressive) | river | yes | yes | **not built yet** | – | CPU time 1.0 to 1.2x (M3 Pro) | as ICM: 3-way the CPU 5.4 to 5.5x (M3 Pro) |
| Satellite, bounties (plain and progressive) | turn | yes | yes | **not built yet** | – | CPU time 1.2 to 1.5x (M3 Pro) | as ICM: the CPU 1.3 to 1.4x 2-way, 1.6x 3-way (M3 Pro); bounties 3-way on an RTX A5000: GPU 7.3 to 7.8x an iteration |
| Satellite, bounties (plain and progressive) | flop | yes, not measured | yes | **not built yet** | – | not measured | bounties 3-way on an RTX A5000: GPU 5.3x an iteration; a Mac: not measured |
| Satellite, bounties (plain and progressive) | preflop | – | – | – | yes | satellite 0.8x (enumerated), else the same time (M3 Pro) | no |
| MTT ICM (DE-ICM, other tables) | river | yes | yes | **not built yet** | – | CPU time 1.2x, 200 other players (M3 Pro) | as ICM: 2-way 1.9x, 3-way 5.1x for the CPU (M3 Pro) |
| MTT ICM (DE-ICM, other tables) | turn | yes | yes | **not built yet** | – | CPU time: 2-way 1.2x, 3-way 1.4x, 200 other players (M3 Pro) | as ICM: 1.3x and 1.6x for the CPU (M3 Pro); 3-way on an RTX A5000: GPU 7.4x an iteration |
| MTT ICM (DE-ICM, other tables) | flop | yes, not measured | yes | **not built yet** | – | not measured | 3-way on an RTX A5000: GPU 5.5x an iteration; a Mac: not measured |
| MTT ICM (DE-ICM, other tables) | preflop | – | – | – | yes | the same time, 200 other players (M3 Pro) | no |
| FGS depth 1 | preflop | – | – | – | **on purpose not**: its batches are too small for a GPU | the same time as chip EV (M3 Pro) | no |
| FGS depth 2 | preflop | – | – | – | yes | 6 players 1.1x, 9 players 2.8x the chip EV solve (M3 Pro CPU) | whole solves on an M3 Pro: 9 players GPU 1.1x, 6 players CPU 1.1x. The simulated hands alone on an RTX 4090: GPU 3.0x and 1.5x |
| FGS depth 3 | preflop | – | – | – | yes | 6 players 3.5x the chip EV solve, 3 players the same (M3 Pro CPU) | 6 players, whole solves on an M3 Pro: GPU 1.1x. The simulated hands alone on an RTX 4090: 3.7x |
| FGS depth 6 | preflop | – | – | – | yes | 3 players 1.2x the chip EV solve (M3 Pro CPU) | 3 players: level (M3 Pro) |
| FGS, automatic depth (3 with 2 to 4 players, 2 with 5 to 7, 1 with more) | preflop | – | – | – | yes | as those depths | little: the CPU is nearly always enough |
| FGS with bounties | preflop | – | – | – | yes | 6 players, depth 2: 1.1x FGS without them (M3 Pro) | no: CPU 1.1x (M3 Pro) |
| FGS depth 1 and 2 | river | yes | yes | **not built yet** | – | 25 to 160 ms more, nearly all of it set-up (M3 Pro) | the set-up is the CPU's on both, so the lead shrinks: 2-way 1.1 to 1.7x, 3-way 3.1 to 4.5x for the CPU (M3 Pro) |
| FGS depth 1 and 2 | turn | yes | yes | **not built yet** | – | CPU time 1.9 to 2.1x (M3 Pro) | 2-way: level; 3-way: the CPU 1.2x (M3 Pro) |
| FGS depth 3 | river | yes | yes | **not built yet** | – | about 0.8 s (2-way) and 1.1 s (3-way) more set-up (M3 Pro) | the set-up is most of the time: 2-way level, 3-way the CPU 1.4x (M3 Pro) |
| FGS depth 3 | turn | yes | yes | **not built yet** | – | CPU time: 2-way 7.4x (1.8 s), 3-way 3.0x (M3 Pro) | 2-way level, 3-way the CPU 1.1x (M3 Pro) |
| FGS, any depth | flop | yes, not measured | yes, not measured | **not built yet** | – | not measured | not measured |
| Bunching `marginal` (the default) | river | yes | yes | **not built yet** | – | CPU time: 2-way 1.5x (6 ms more), 3-way 0.9x (M3 Pro) | little: 2-way 1.9x to 1.6x for the CPU (M3 Pro) |
| Bunching `marginal` (the default) | turn | yes | yes | **not built yet** | – | CPU time: 2-way 2.4x (1.6x an iteration, and more of them), 3-way 1.6x (M3 Pro) | towards the GPU: 2-way 0.86x the CPU's time in fewer iterations (150 against 187), 1.06x an iteration; 3-way 0.93x (M3 Pro) |
| Bunching `marginal` (the default) | flop | yes | yes, not measured | **not built yet** | – | CPU time 1.3x (M3 Pro) | a little: 1.34x to 1.15x for the CPU (M3 Pro) |
| Bunching `separable` | flop, turn, river | **on purpose not**: `marginal` is close and 4 times faster | – | – | – | CPU time: river 4x, turn 9.7x (M3 Pro) | CPU only |
| Bunching `exact` | river | yes | – | – | – | CPU time 27x, GPU 6.6x (M3 Pro) | yes: GPU 2.2x, with ICM 2.0x (M3 Pro); 6.2x per iteration (RTX 4090) |
| Bunching `exact` | turn | yes | – | – | – | CPU time 56x (14 s), GPU 16x (6 s) (M3 Pro) | yes: GPU 2.4x, with ICM 2.2x (M3 Pro); 9.1x per iteration (RTX 4090) |
| Bunching `exact` | flop | yes, not measured | – | – | – | not measured (needs gigabytes) | not measured |
| Bunching, enumerated engine (`folded`) | preflop | – | – | – | yes | 6 players push/fold 3.2x the solve without bunching (M3 Pro CPU) | little: without it the GPU is 1.1x faster, with it level (M3 Pro). A raise tree with bunched three-way pots stays on the CPU |
| Nodelocks, frequency targets | river | yes | yes, not measured | **not built yet** | – | the solve after one nodelock: 1.1x the open one, a frequency target 1.6x (2 to 7 ms more, M3 Pro) | a little, towards the GPU: 1.9x to 1.5x for the CPU (M3 Pro) |
| Nodelocks, frequency targets | turn | yes | yes, not measured | **not built yet** | – | the solve after one nodelock: 0.5x the open one, a frequency target 0.7x (M3 Pro) | no: 1.45x to 1.41x for the CPU; a frequency target 1.2x, 1.6x an iteration (62 against 50) (M3 Pro) |
| Nodelocks, frequency targets | flop | yes | yes, not measured | **not built yet** | – | the solve after one nodelock: 0.6x the open one, after a frequency target 0.9x (M3 Pro) | no: 1.34x to 1.28x with a nodelock, 1.23x with a target (M3 Pro) |
| Nodelocks, frequency targets | preflop | – | – | – | yes, not measured | not measured | not measured |
| Player models | river | yes | – | – | – | the solve against the model: 0.4x the open one (M3 Pro) | a little: 1.9x to 2.2x for the CPU (M3 Pro) |
| Player models | turn | yes | – | – | – | the solve against the model: 0.4x the open one (M3 Pro) | no: 1.45x to 1.54x for the CPU (M3 Pro) |
| Player models | flop | yes | – | – | – | the solve against the model: 0.6x the open one; a report of 4 flops 1.5x (M3 Pro) | no: 1.34x to 1.39x for the CPU; sharing a report still wins 1.1x (M3 Pro) |
| Read trusted below 100 %, incentives, `least exploitable` fit | flop, turn, river | **not built yet** | – | – | – | not measured | CPU only |
| Suit symmetry, rainbow board | flop | yes | yes, not measured | **not built yet** | – | nothing to save on a flop of three ranks | no |
| Suit symmetry, two-tone board | flop | yes | yes, not measured | **not built yet** | – | CPU time 0.66x, GPU 0.69x (M3 Pro); memory 0.63x | no (M3 Pro) |
| Suit symmetry, monotone board | flop | yes | yes, not measured | **not built yet** | – | CPU time 0.38x, GPU 0.37x (M3 Pro); memory 0.31x | 32-bit: no. 16-bit: the GPU's iteration is 3.07x faster than on the full tree it solved until 2026-12-25 (M3 Pro); against the CPU, a whole solve, GPU 1.4x (RTX 4090 beside a Ryzen 9 7950X) |
| Suit symmetry, paired board | flop | yes | yes, not measured | **not built yet** | – | CPU time 0.68x, GPU 0.72x (M3 Pro); memory 0.63x; trips 0.32x | no (M3 Pro) |
| Suit symmetry | turn | yes | yes | **not built yet** | – | nothing on the two-tone turns timed (Kh7h2c5s, Qh9h5d2s) | no (M3 Pro) |
| Suit symmetry | river | – | – | – | – | – | – |
| Dead-card rivers (cards no range holds) | flop, turn | yes, not measured | – | – | – | a narrow 4-bet pot: memory 0.62x, time 0.55x; wide ranges: nothing | not measured |
| Dead-card rivers | river | – | – | – | – | – | – |
| Storage 32-bit (2-way default) | flop, turn, river | yes | yes | **not built yet** | – | the yardstick (3-way: twice the memory of 16-bit, the same time) | no |
| Storage 16-bit (3-way default) | river | yes | yes | **not built yet** | – | half the memory, the same time (M3 Pro) | no on an M3 Pro (1.8x for the CPU); towards the GPU on an RTX 4090 pod: 0.8x to 1.5x per iteration |
| Storage 16-bit (3-way default) | turn | yes | yes | **not built yet** | – | half the memory; 2-way: CPU time 1.1x, GPU 1.4x (M3 Pro) | 2-way: towards the CPU on an M3 Pro (1.45x to 1.9x), towards the GPU on an RTX 4090 pod (1.8x to 3.0x per iteration) |
| Storage 16-bit (3-way default) | flop | yes | yes | **not built yet** | – | half the memory; 2-way: CPU time 1.1x, GPU 1.4x (M3 Pro) | towards the CPU: 1.34x to 1.7x (M3 Pro) |
| Low memory | river | yes | yes | **not built yet** | – | half the memory; CPU time 1.1x, 3-way the same (M3 Pro) | 2-way: the CPU's lead 1.9x to 2.6x; 3-way: no (M3 Pro) |
| Low memory | turn | yes | yes | **not built yet** | – | half the memory; CPU time 1.4x (more iterations), 3-way the same (M3 Pro) | no (M3 Pro) |
| Low memory | flop | yes | yes, not measured | **not built yet** | – | half the memory; CPU time 1.1x (M3 Pro) | no (M3 Pro) |
| Storage `compact` | river | yes | – | – | – | about an eighth of the memory; CPU time 1.2x (M3 Pro) | a little: 1.9x to 2.4x for the CPU (M3 Pro) |
| Storage `compact` | turn | yes | – | – | – | CPU time 1.7x (more iterations), GPU 1.3x (M3 Pro) | the CPU 1.1x (187 iterations against 150), 1.4x an iteration: as in 32-bit (M3 Pro) |
| Storage `compact` | flop | yes | – | – | – | CPU time 1.3x, GPU 1.4x (M3 Pro) | the CPU 1.4x (62 iterations against 77), 1.2x an iteration; 1.8 to 2.3x on 100bb trees of 2.5 to 21.6 GB (M3 Pro) |
| Storage `compact_avg` | flop, turn, river | **not built yet** | – | – | – | 2.4x the memory of `compact`; CPU time against 32-bit: river 1.0x, turn 1.5x, flop 1.2x (M3 Pro) | CPU only |
| Averaging t^4 (instead of t^2) | turn | yes | yes | **not built yet** | – | 8.9 % less time to 0.3 % of the pot on many turns | no: the same loop. On the turn timed, t^2 took the GPU 150 iterations and the CPU 120 |
| Averaging t^4 (instead of t^2) | flop | yes | yes, not measured | **not built yet** | – | 8.1 % less time to 0.3 % of the pot on many flops, 16 % on the one timed here; slower on very shallow flops | no (M3 Pro) |
| Averaging t^4 (instead of t^2) | river | yes | yes | **not built yet** | – | faster at the median, up to 1.8x slower on polar rivers: t^2 stays | no: the same loop |
| Other CFR variants, pruning | every street | **not built yet** | **not built yet** | **not built yet** | yes, not measured | not measured | CPU only |
| Push/fold and raise trees | preflop | – | – | – | yes | not measured against each other | Monte Carlo: raise trees favour the CPU more (NVIDIA L4 0.69x to 0.40x of the CPU) |
| Equity realization | preflop with flops | yes | **not built yet** | – | yes | minutes instead of seconds: whole flops are solved | its 2-way flops: the GPU 19 to 28 % less time (M3 Pro) |
| A hand that blocks nearly all of the other range (under 0.1 % left) | flop, turn, river | **on purpose not**: the GPU's 32-bit sums lose what is left | – | – | – | not measured | CPU only |
<!-- end of device tables -->

Together rather than apart: exact bunching with 16-bit storage runs on the CPU only; 16-bit storage takes no new nodelocks on any device, and `compact`
none on the river (8-bit rows); on a GPU a suited board is written out in full with exact bunching only;
nodelocks do not run on CPU and GPU together (`device: both`, a Mac's 2-way turns and flops). Every combination, the reasons and how to decide for a new
feature: [docs/DEVICES.md](docs/DEVICES.md). The measurements: [results/device_choice_2026-12-25](results/device_choice_2026-12-25/README.md).

## For PioSOLVER users and AI agents

- `theta-upi` runs PioSOLVER's command language (UPI) line by line, with Pio's output.
- `theta-website` is also an MCP server and an HTTP API: every operation the app uses is open to agents with the same
  arguments. Add `--json` to any `theta` command for machine-readable output. Guides: [docs/agents.md](docs/agents.md),
  [docs/operations.md](docs/operations.md).

## How it works

- **[Theta Solver: how it works and how it is built](pdf/theta_solver.pdf)** (PDF guide, 63 pages): what Theta does; how a solver works, from game trees and regret matching to CFR step by step, fictitious play, and why preflop is different; how Theta is built (layers, crates, contracts, guardrails); every technique with what it buys, its costs and whether it is on by default; the experiments and checks against postflop-solver, GTO Wizard and Octopi; a comparison with other solvers; exercises with answers. Sources: [docs/guide/](docs/guide/).
- **[A cheap correction for the bunching effect](results/bunching_more_spots_2026-12-23/paper/cheap_bunching.pdf)** (PDF paper): how folded cards change a postflop solve, a method that accounts for them at about 1.1 times the time per iteration, the maths, and what it loses on 35 flops. Source: [LaTeX](results/bunching_more_spots_2026-12-23/paper/cheap_bunching.tex).
- **[A heavier average for postflop poker solving](results/averaging_weight_2026-12-23/paper/heavier_average.pdf)** (PDF paper): weighting late iterations by t^4 instead of t^2, the maths, earlier work, and what it saved and cost in 108 solves, and how the default was chosen on 764 more. Source: [LaTeX](results/averaging_weight_2026-12-23/paper/heavier_average.tex).

## Research

What we have looked into so far, one entry per topic; click to open. **[Theta]** is our own measurement, **[Published]**
a paper's, **[Vendor]** a solver maker's claim; "% of the pot" is how much a perfect opponent could still win.

### Solving algorithms

<details>
<summary><b>Newer CFR update rules against DCFR</b> · 2026-12-14 · Shipped (opt-in)</summary>

**Question:** Do the newer update rules (PCFR+, SAPCFR+, PDCFR+ and others) solve real spots faster than DCFR?

**What we found**
- [Theta] No. To 0.3 % of the pot DCFR needs 60 / 120 / 130 iterations (river / turn / small flop), PCFR+ 145 / 280 / 280 and SAPCFR+ 95 / 195 / 180.
- [Theta] The papers' own fix works: asymmetric steps cut PCFR+'s iterations by 30–35 %.
- [Theta] Some of the new rules win only on tiny polarised toy rivers.

**Verdict:** Rejected as a default. DCFR stays; the others are [research methods](docs/reference/research-methods.md): no menu offers them, `cfr_variant` takes them by name. `linear` always runs without `prune` ([why](docs/reference/solver.md#linear-averaging-runs-without-pruning-2026-12-28)).

**Our take (opinion):** Results on small research games don't carry over to real ranges and boards. We now test any new rule on poker spots first.

**Sources:** [results](results/experiments_2026-12-14.md), [plan](docs/EXPERIMENTS.md); papers [2503.12770](https://arxiv.org/abs/2503.12770), [2611.36410](https://arxiv.org/abs/2611.36410).

</details>

<details>
<summary><b>A heavier average for late iterations</b> · 2026-12-24 · Shipped (default on turns, and on flops with an SPR of 1 or more)</summary>

**Question:** DCFR weights iteration t by t^2 when it averages the strategy. Do larger exponents reach the same accuracy sooner?

**What we found** (2-way postflop on the CPU, no ante after the flop; 108 solves first, then wider sets)
- [Paper] Larger exponents are not new: published work already used 4 and 5.
- [Theta] First 108 solves: t^4 needed 11 % fewer iterations than t^2 at the median, and never more. That does not hold in general.
- [Theta] Time follows iterations: an iteration costs the same under every exponent.
- [Theta] We fixed a rule first: total time lower, and at most about 5 % of spots over 10 % slower at 0.3 % and 0.1 % of the pot.
- [Theta] **Turns pass** (551 random spots with rake, ICM, bounties, nodelocks and bunching among them): 9 % less time, 1.6 % of spots over 10 % slower.
- [Theta] **Flops narrowly miss** (213 spots): 8-9 % less time, but 6.1 % of spots over 10 % slower at 0.3 %. All of those have an SPR of 0.5.
- [Theta] **Flops with an SPR of 1 or more pass**, on a fresh set drawn for that question (156 spots, large trees included): 9 % less time, none over 10 % slower at 0.3 % and two at 0.1 %. At an SPR of 0.5, 4 of 36 were too slow again.
- [Theta] **Rivers** can go the other way: of 2,000 with polarised ranges, 102 needed more iterations (to 0.1 %), up to 1.8 times as many.
- [Theta] A solve checks its accuracy only every 10 to 50 iterations, so about half of the turns stop at the same check as before; the rest are faster.
- [Theta] At the same number of iterations t^4 is usually the more accurate too: on 126 of 128 turns after 200 iterations, 75 of 86 after 600. Its cost: the average can get worse again for a while late in a solve, and with t^4 that happened on more turns (13 of 96, against 6 with t^2) and went further.

**Verdict:** 2-way solves average with t^4 on turns and on flops with an SPR of 1 or more; t^2 on flops with an SPR under 1 and on rivers. 3-way solves keep t^2. `cfr_variant` (`dcfr`, `dcfr-g3`, `dcfr-g4`) sets it, on the CPU and the GPU.

**Our take (opinion):** A small, free gain where it was tested widely. The flop times are CPU times.

**Sources:** [paper](results/averaging_weight_2026-12-23/paper/heavier_average.pdf), [first results](results/averaging_weight_2026-12-23/README.md), [wider test](results/averaging_weight_fast_2026-12-24/README.md), [fresh flops](results/averaging_flop_check_2026-12-24/README.md); papers [1809.04040](https://arxiv.org/abs/1809.04040), [2404.09097](https://arxiv.org/abs/2404.09097), [2404.13891](https://arxiv.org/abs/2404.13891).

</details>

<details>
<summary><b>Keeping only the latest strategy, for half the memory</b> · 2026-12-14 to 12-18 · Shipped (opt-in)</summary>

**Question:** Can we drop the running average and use the last strategy, so bigger trees fit in memory?

**What we found**
- [Theta] Flops peak at 0.53–0.55x the memory. Four of five test spots reach 0.3 % of the pot within 1.5x DCFR's time.
- [Theta] It is not steady: on polarised toy spots the last strategy swings instead of settling.
- [Theta] One toy solve stopped mid-swing at 6.33 % of the pot after having been at 0.09 %. The spike guard we added lets it run on to 0.32 % and flags the answer.

**Verdict:** Adopted as the opt-in `low_memory` storage, with the spike guard always on.

**Our take (opinion):** Use it when a tree doesn't fit otherwise. When it does fit, the average is faster and calmer.

**Sources:** [experiments, E3](results/experiments_2026-12-14.md), [spike guard](results/spike_guard_2026-12-18/README.md).

</details>

<details>
<summary><b>VAD-CFR</b> · 2026-12-21 · Dropped</summary>

**Question:** Does this 2026 update rule beat DCFR on real poker spots?

**What we found**
- [Theta] With the paper's settings, no. It averages only from iteration 500, so it reaches no target before 501; DCFR reaches 0.3 % of the pot in 60–165 iterations on six river and turn spots.
- [Theta] Tuned on those same spots it only matches DCFR: 0.93x the iterations to 0.3 % of the pot, 0.99x to 0.05 %.
- [Theta] On two leaf-net training spots the tuned version needs 55 and 55 iterations to 2 % of the pot, DCFR 50 and 40.
- [Theta] Its main idea, adapting to how much the regrets swing, changed little when we switched it off.
- Time per iteration was not measured.

**Verdict:** Tested, no gain on rivers, turns and leaf-net spots; flops pending. The code is archived on a branch, not merged.

**Our take (opinion):** Another rule that doesn't carry over from small research games. An option with no gain isn't worth testing in every combination.

**Sources:** [results](results/vad_cfr_2026-12-21/README.md); paper [2602.16928](https://arxiv.org/abs/2602.16928).

</details>

<details>
<summary><b>Two papers on parallel CFR</b> · 2026-12-21 · Planned</summary>

**Question:** Can "CFR as matrix operations" (Kim and Sandholm) or "real-time parallel CFR" (Li and Huang) make Theta faster at the same accuracy?

**What we found**
- [Published] Li and Huang's pipeline is 3.3x faster on a flop with 5 threads.
- Reading both against our code, neither general method beats kernels written for poker.
- Four ideas carry over: batching many small trees into one pass, dense matrix products for exact bunching, walking the top of big flop trees level by level, and overlapping CPU and GPU work.

**Verdict:** The general methods are rejected; the four ideas are queued as experiments. No code has changed.

**Our take (opinion):** Batching small trees looks most useful for making leaf-net training data.

**Sources:** [design note](docs/design/cfr_papers_2026-12-21.md); papers [2605.14277](https://arxiv.org/abs/2605.14277), [2605.19928](https://arxiv.org/abs/2605.19928).

</details>

<details>
<summary><b>Warm starts</b> · 2026-12-18 · Dropped</summary>

**Question:** Does solving a simpler tree first (fewer bet sizes) and carrying it over save time on the full tree?

**What we found**
- [Theta] No. On six GTO Wizard spots it took 0.72–1.26x the normal time (median 1.03x), with up to 42 % more memory.
- [Theta] Adding one bet size to a solved turn still needs 200 of the 240 iterations of a fresh solve.
- [Published] A strategy predicted by a trained model saved little: 50 iterations against CFR+'s 54.

**Verdict:** Rejected as a solve option; the code is kept but nothing calls it. Warm starts for leaf-net training solves are being measured separately (in progress).

**Our take (opinion):** DCFR forgets its early iterations by design, so a good start is mostly thrown away.

**Sources:** [results](results/warm_start_2026-12-18/README.md), [notes](docs/research/deep_research_2026-12-21/notes/warm_start.md); papers [2504.18917](https://arxiv.org/abs/2504.18917), [2209.14110](https://arxiv.org/abs/2209.14110).

</details>

<details>
<summary><b>When is a solve finished?</b> · 2026-12-18 to 12-21 · Shipped</summary>

**Question:** When can we trust the frequencies, and can we stop or check less often to save time?

**What we found** (ante 0.125bb each, from the stack)
- [Theta] A low exploitability can hide unsettled frequencies. On K♠7♦2♣ the BB checks 43 % of the time at 0.48 % of the pot, 52 % at 0.20 % and 94 % at 0.03 %.
- [Theta] That root needs about 0.05 % to settle, at roughly 9x the time of 0.5 %.
- [Theta] Stopping once the strategy settles saves 20–47 % of iterations, and only on strict targets (0.05–0.1 %).

**Verdict:** Flop solves in the app now aim for 0.05 % of the pot, and answers that are still moving are labelled. Spacing the accuracy checks further apart to stop sooner was dropped: accuracy matters more than the time saved.

**Our take (opinion):** Judge a solve by whether its strategy stopped moving, not by exploitability alone.

**Sources:** [settled check](results/settled_root_2026-12-18/README.md), [early stop](results/sims_settled_2026-12-20/README.md), [flop target](results/flop_target_2026-12-20/README.md), [accuracy rule](docs/research/deep_research_2026-12-21/report.md).

</details>

### Speed, memory and precision

<details>
<summary><b>16-bit storage with random rounding</b> · 2026-12-14 to 12-20 · Shipped</summary>

**Question:** Can solves use half the memory without losing accuracy?

**What we found**
- [Theta] Ordinary rounding gets stuck, at 0.058 % of the pot (turn) and 0.073 % (flop), because small updates round away to nothing.
- [Theta] Rounding up or down at random, in proportion, fixes it: 0.0092 % and 0.0146 %, against 0.0190 % and 0.0140 % in full 32-bit.
- [Theta] It costs 10–15 % more time per iteration.
- [Vendor] GTOpen found the same bug on its own.

**Verdict:** Adopted; it is how 16-bit storage works by default.

**Our take (opinion):** The best value of any precision change we tried.

**Sources:** [default change](results/sr16_default_2026-12-20/README.md), [storage comparison](results/storage_compare_2026-12-20/README.md), [notes](docs/research/deep_research_2026-12-21/notes/precision.md).

</details>

<details>
<summary><b>Fitting GTO Wizard-sized flops in 18 GB</b> · 2026-12-17 to 12-19 · Shipped (opt-in)</summary>

**Question:** How small can a full multi-size flop tree get?

**What we found**
- [Theta] Memory estimates for one such tree: 80.1 GB in 32-bit, 42.6 GB in 16-bit, 14.0 GB with 8-bit rivers ("compact"), and 9.17 GB after later savings.
- [Theta] On six spots compact EVs are within 0.055 % of the pot of the 32-bit answer.
- [Theta] It is slower: about 2.3–4.2x the time on a monotone flop (measured on a busy machine).

**Verdict:** Adopted; Theta picks it only when 32-bit and 16-bit don't fit. The full tree itself has not been solved to the end yet.

**Our take (opinion):** This turns "impossible on a laptop" into "slow on a laptop". Use 16-bit whenever it fits.

**Sources:** [first version](results/speed_pass_2026-12-17/README.md), [river savings](results/compact_river_2026-12-19/README.md), [accuracy](results/compact_accuracy_2026-12-18/README.md).

</details>

<details>
<summary><b>Starting coarse and raising precision</b> · 2026-12-21 · Dropped</summary>

**Question:** Would starting in 8-bit and finishing in 16-bit or 32-bit be faster?

**What we found**
- Our estimate from the literature and our own timings: at most about 10 % less time, and no memory saved, since the finish needs the full size anyway.
- A 32-bit last phase adds nothing, because 16-bit with random rounding already ends about as accurate.

**Verdict:** Rejected without building it.

**Our take (opinion):** Too much complexity for a gain that small.

**Sources:** [report, section 6](docs/research/deep_research_2026-12-21/report.md), [notes](docs/research/deep_research_2026-12-21/notes/precision.md).

</details>

<details>
<summary><b>Solving equivalent cards once</b> · 2026-12-20 to 12-21 · Shipped</summary>

**Question:** How many turns and rivers are really the same spot?

**What we found**
- [Theta] Merging suits that play the same makes paired flops 1.57x and trips flops 3.10x faster on the CPU, with the same exploitability.
- [Theta] On the GPU's breadth-first kernel the gains are 1.36x and 2.67x.
- Beyond suits, exact matches almost never happen. Merging nearly equal rivers could cut river work 2–3.7x (a counting estimate, not a measurement), but it is an approximation.

**Verdict:** Suit merging adopted. Near-equal rivers undecided until we measure the error.

**Our take (opinion):** If near-equal rivers ever ship, it should be as a clearly labelled fast mode.

**Sources:** [suit merging](results/gtopen_port_2026-12-20/README.md), [notes](docs/research/deep_research_2026-12-21/notes/game_reduction.md).

</details>

<details>
<summary><b>CPU speed experiments that did not pay</b> · 2026-12-14 to 12-20 · Dropped</summary>

**Question:** Which other tricks make the CPU engines faster without changing answers?

**What we found**
- [Theta] Fewer sampled runouts early in a preflop solve: 2 runouts still take 0.89–0.92 of the time of 8.
- [Theta] Adding up FGS sums in any order: 3–8 % faster. A smarter threshold search picks a different threshold 5–30 % of the time.
- [Theta] A compiled solving loop: tree overhead is under 4 % of the work, so there is little to win. Profile-guided builds speed up some engines and slow others.
- [Theta] Two things did pay: a better window for large-field ICM (0.18 s to 0.12 s, same answers) and AVX2 builds on Intel and AMD (5–15 %).

**Verdict:** The last two were adopted; the rest were dropped.

**Our take (opinion):** Most of the time goes into showdowns, so that is where speed work belongs.

**Sources:** [FGS and ICM](results/speed_fgs_icm_2026-12-16/README.md), [speed pass](results/speed_pass_2026-12-17/README.md), [compiled loop, E5](results/experiments_2026-12-14.md), [sampling idea](docs/research/gtopen_sampling_2026-12-17.md), [Intel and AMD](results/cpu_x86_2026-12-20/README.md).

</details>

### GPU

<details>
<summary><b>Apple GPU, alone and together with the CPU</b> · 2026-12-18 to 12-19 · Shipped</summary>

**Question:** When does a Mac's GPU beat its CPU? (measured on an M3 Pro)

**What we found**
- [Theta] With compact storage the GPU wins on rivers and turns: 1.4–2.5x the CPU's speed.
- [Theta] On a small flop the CPU still wins clearly (42.9 against 90.6 ms per iteration).
- [Theta] Using both at once is 1.10–1.26x faster than the CPU alone in low-memory storage, 1.13–1.34x in compact, and a tie in 32-bit.

**Verdict:** Adopted. `theta tune` measures your machine, and `auto` uses the GPU only where it won.

**Our take (opinion):** There is no blanket "GPU is faster" here; measuring per machine is the right design.

**Sources:** [GPU kernel](results/gpu_subtree_2026-12-18/README.md), [compact on the GPU](results/gpu_subtree_compact_2026-12-19/README.md), [CPU and GPU together](results/gpu_both_2026-12-19/README.md), [tuning](results/tune_any_machine_2026-12-19/README.md).

</details>

<details>
<summary><b>One GPU kernel for every machine?</b> · 2026-12-20 · Shipped</summary>

**Question:** Can one portable kernel (wgpu or CubeCL) replace our Metal code?

**What we found**
- [Theta] On the Mac, wgpu was 1.3–2.7x slower than the best Metal kernel when first compared.
- [Theta] CubeCL gave the same bits as Metal, but was 1.21–1.45x slower on the bigger rivers and the turn.
- [Theta] An RTX 4090 running wgpu was only 1.13x 20 server CPU threads on a turn, and slower on a small river.

**Verdict:** Both: Metal stays on the Mac, CubeCL runs everywhere else, and the hand-written wgpu shader was retired on 2026-12-22, once CubeCL did everything it did. Since 2026-12-24 a Mac has native Metal and CubeCL's own Metal runtime only: CubeCL's wgpu route missed three accuracy bars there.

**Our take (opinion):** Two kernels cost upkeep, but Mac users would feel the slowdown.

**Sources:** [wgpu against Metal](results/gpu_wgpu_vs_metal_2026-12-20/README.md), [CubeCL](results/gpu_cubecl_2026-12-20/README.md), [no WGSL on a Mac](results/mac_no_wgsl_2026-12-24/README.md), [platforms](docs/PLATFORMS.md).

</details>

<details>
<summary><b>GPU parity, accurate sums and 3-way pots</b> · 2026-12-21 · In progress</summary>

**Question:** Can the GPU do everything the CPU does, as accurately, including 3-way pots?

**What we found**
- No results yet. The work covers node locks, 16-bit storage and bunching on more GPUs, showdown sums kept in two 32-bit parts, and 3-player solves.
- Apple GPUs have no 64-bit floating point, which is why the sums need two parts.

**Verdict:** Undecided. Preflop on the GPU is on the back burner: it needs 64-bit precision and already takes seconds.

**Our take (opinion):** 3-way matters most, since those are the most expensive solves.

**Sources:** [roadmap](docs/ROADMAP.md), [precision notes](docs/research/deep_research_2026-12-21/notes/precision.md).

</details>

### Leaf nets and preflop

<details>
<summary><b>Real flop values in preflop solves</b> · 2026-12-14 to 12-15 · Shipped (opt-in)</summary>

**Question:** Preflop solvers need to know how much equity each hand realizes (EQR). Do exact flop solves, or a neural net trained on them, beat simple hand groups?

**What we found** (8-max 20bb, ante 0.125bb each on top of the stack)
- [Theta] Not yet, judged by the gap to Octopi's ranges: hand groups 1.43 points per action, first leaf net 2.33, exact flop values 2.66–2.72.
- [Theta] The net got the BB's calls right against early opens, but had the BB call only 30 % of the time against a BTN open (Octopi 66 %).
- [Theta] An audit found no test spots leaking into the training data.

**Verdict:** Hand groups stay the default; `realization` and `leafnet` are opt-in.

**Our take (opinion):** Octopi is a comparison, not the truth: part of the gap is that our exact postflop play gives a different equilibrium.

**Sources:** [exact values](results/realize2_2026-12-14/README.md), [leaf net](results/leafnet_2026-12-14/README.md), [audit](results/leafnet_heldout_2026-12-15/README.md), [reference](docs/reference/leafnet.md).

</details>

<details>
<summary><b>A leaf net for tournaments</b> · 2026-12-20 · Shipped (opt-in)</summary>

**Question:** How wrong are chip EV flop values under ICM and FGS, and can one net fix it?

**What we found** (errors as a share of the prize money the pot swings; BB ante 1bb, posted first from the stack)
- [Theta] Under FGS, chip-based values are off by 12.7 % (exact chip solves) and 19.4 % (the chip net).
- [Theta] The tournament net is off by 3.7 % on fresh FGS spots and 3.6 % on fresh ICM spots. Satellites are its weak point, at 6.4 %.
- [Theta] It changes play: at an equal-stack final table the BB defends 15–25 points less.

**Verdict:** Adopted for ICM, FGS and bounty solves: the leaf net (itself opt-in) takes it by itself under payouts since 2026-12-26.

**Our take (opinion):** Pricing the tournament at all is what matters; FGS adds little on top of ICM for flop values.

**Sources:** [results](results/leafnet_fgs_2026-12-20/README.md), [reference](docs/reference/leafnet.md).

</details>

<details>
<summary><b>Better training data for leaf nets</b> · 2026-12-20 to 12-21 · In progress</summary>

**Question:** What limits the nets now, and what is the cheapest fix?

**What we found**
- [Theta] The training answers are noisy: one flop's value for a hand swings by about 0.24 of the pot around its average over all flops.
- [Published] DeepStack solved this by averaging a flop net over all 22,100 flops.
- [Theta] Exact savings in the data generator cut CPU time per spot by 7 %.

**Verdict:** Undecided. Solving several flops per spot, using more accurate solves as teachers, and warm starts are being measured; there are no final results.

**Our take (opinion):** We expect several flops per spot to help more than solving each flop harder.

**Sources:** [report, section 1](docs/research/deep_research_2026-12-21/report.md), [notes](docs/research/deep_research_2026-12-21/notes/value_nets.md), [data generator](results/datagen_fast_2026-12-20/README.md); papers [1701.01724](https://arxiv.org/abs/1701.01724), [2007.13544](https://arxiv.org/abs/2007.13544).

</details>

<details>
<summary><b>Beyond ICM: valuing the hands still to come</b> · 2026-12-14 · Shipped (opt-in)</summary>

**Question:** The "ICM Out!" paper values stacks by solving the rest of the tournament. Does that beat ICM and FGS?

**What we found**
- [Theta] We reproduced the paper: ICM misprices a stack by $8,924 on average in a $1M prize pool (paper: $9,036).
- [Theta] In a 3-handed push/fold final table (ante from every stack) it loses 20–40x less than ICM; FGS wins back at most half of ICM's loss.
- [Theta] The amounts are small: ICM loses $0.001–0.007 per hand per player of a $100 prize pool.

**Verdict:** Adopted as an opt-in payoff model. It assumes push/fold play and blinds that never rise.

**Our take (opinion):** Good for studying where ICM bends. Plain ICM or FGS is fine for everyday work.

**Sources:** [experiments, E1](results/experiments_2026-12-14.md); paper [2608.09586](https://arxiv.org/abs/2608.09586).

</details>

### Multiway

<details>
<summary><b>Exact 3-way postflop</b> · 2026-12-14 to 12-21 · Shipped</summary>

**Question:** Can we solve 3-way pots card by card, and how do we know the answer is good?

**What we found**
- [Theta] No player can gain more than 0.29 % of the pot on a test river after 250 iterations, or 0.195 % on a monotone flop after 100.
- [Theta] New showdown code made full 3-way solves 2.2–4.5x faster.
- [Published] With three or more players no method guarantees a Nash equilibrium.
- [Vendor] GTO Wizard reports 0.20 % of the pot on average for its 3-way turns.

**Verdict:** Adopted. We report how much each player could still gain. A stated error limit for re-solves and a 3-way leaf net are planned.

**Our take (opinion):** Trust 3-way answers as "nobody can gain much", not as the only right strategy.

**Sources:** [first version](results/multiway_2026-12-14.md), [faster showdowns](results/multiway_kernel_2026-12-16/README.md), [reference](docs/reference/multiway.md), [notes](docs/research/deep_research_2026-12-21/notes/multiway.md); paper [2611.25981](https://arxiv.org/abs/2611.25981).

</details>

<details>
<summary><b>Bunching</b> · 2026-12-24 · Shipped (on by default)</summary>

**Question:** Folded players tend to hold weak cards, so the live hands are a bit stronger. Does that change postflop play?

**What we found** (BTN vs BB, 8-max, BB ante 1bb)
- [Theta] A little: EVs move by less than 0.1bb, under 1.5 % of the pot.
- [Theta] Ace-high boards move most. On A♥8♦4♣ at 20bb the BTN c-bets 94 % of the time instead of 87 %.
- [Theta] Playing the no-bunching strategy still gives a perfect opponent something: 0.4-4.4 % of the pot per player on 35 flops (average 1.4 %; six folded players, chip EV, no ante after the flop).
- [Theta] The cheap `marginal` method cuts that to 0.02 % on average and 0.07 % at worst, measured against the finer `separable` method, for about 1.1 times the time per iteration (`separable`: 4.8 times). Since the faster CPU walk of 2026-12-23, which solves with bunching do not have yet, it is 1.35 times on flops, 1.8 on turns and 2.2 on rivers on x86 CPUs.

**Verdict:** On by default (`marginal`) for 2-player postflop solves that know who folded: flops opened from a preflop line, My Hands, ranges read from one saved preflop line, spots whose positions are given (the app's form, `seats` in the API). Two typed ranges alone solve without it, and the answer says so. `none`, `separable` and `exact` stay as options.

**Our take (opinion):** The adjustments are too small to memorise, apart from c-betting ace-high boards slightly more after folds around; in a solver, the cheap method makes it nearly free to include.

**Sources:** [paper](results/bunching_more_spots_2026-12-23/paper/cheap_bunching.pdf), [results](results/bunching_2026-12-14.md).

</details>

### Play and re-solving

<details>
<summary><b>Safe re-solving against odd bet sizes</b> · 2026-12-14 to 12-21 · Shipped</summary>

**Question:** When you bet a size the solver never studied, how does Theta answer without becoming exploitable?

**What we found**
- [Theta] Rounding to the nearest size, or re-solving with an assumed range, gives up 2.4–7.3 % of the pot. Safe re-solving cuts that to 0.04–0.11 % (rivers, and turns with no river betting).
- [Theta] The flop is the weak street: Theta's quick flop strategy gives up 4–11 % of the pot in two test spots.
- [Published] A 2026 refinement halves exploitability again, shown only on small games.

**Verdict:** Adopted in Play vs Theta. Safe re-solving on real turns, and proper strength tests, are planned.

**Our take (opinion):** Turns come next, then better flop values.

**Sources:** [results](results/play_2026-12-14.md), [reference](docs/reference/play.md), [notes](docs/research/deep_research_2026-12-21/notes/resolving.md); papers [1705.02955](https://arxiv.org/abs/1705.02955), [2601.17131](https://arxiv.org/abs/2601.17131).

</details>

### Other solvers and benchmarks

<details>
<summary><b>Do our answers match GTO Wizard?</b> · 2026-12-17 to 12-20 · Shipped</summary>

**Question:** On the same spot, does Theta give the same strategy? (40bb BTN vs BB, ante 0.125bb each from the stack)

**What we found**
- [Theta] On K♠7♦2♣4♥ our BB first checked 75 % of the time against GTO Wizard's 82.7 %. The cause was river bet sizes: GTO Wizard picks one size per river card.
- [Theta] With both river sizes offered, we get 82.1 %, and EVs within 0.013bb.
- [Theta] On one identical tree, Theta, its Pio-style algorithm and postflop-solver agree to 0.3 points.

**Verdict:** No solver bug found. These spots are now a test suite, and the `gtow_library` tree preset copies the sizes.

**Our take (opinion):** When two solvers disagree, compare the trees before the algorithms.

**Sources:** [K72 gap](results/k72_gtow_gap_2026-12-19/README.md), [match suite](results/gtow_suite_2026-12-20/README.md), [first comparison](results/gtow_reference_2026-12-17/README.md).

</details>

<details>
<summary><b>How other solvers do it, and how fast they are</b> · 2026-12-14 to 12-21 · Reference</summary>

**Question:** What do PioSOLVER, GTO Wizard, GTOpen and others do that we don't, and who is fastest?

**What we found**
- [Theta] Against postflop-solver on K♥7♦2♣ (no ante): 112.6 s against 163.9 s to 0.3 % of the pot on the same Mac.
- [Vendor] ART/GTO claims 20–50 s for single-raised-pot flops on an RTX 4070 SUPER.
- There is no independent benchmark of all these solvers on the same hardware.
- GTOpen gave us good ideas, which we rebuilt in our own code: trust-the-read exploits, explanations of why a hand plays as it does, and faster GPU showdowns.

**Verdict:** The GTOpen ideas were adopted. A public 8-spot benchmark against ART/GTO is planned.

**Our take (opinion):** Compare solvers at the same accuracy on the same tree. Most published speed claims don't.

**Sources:** [postflop-solver](results/pf_vs_psolver_2026-12-15/README.md), [solver survey](docs/research/deep_research_2026-12-21/notes/commercial_solvers.md), [GTOpen ideas](results/gtopen_port_2026-12-20/README.md).

</details>

### Data sources and reading lists

<details>
<summary><b>Free hand histories</b> · 2026-12-16 · Reference</summary>

**Question:** What do public hand histories teach about how people really play?

**What we found**
- [Theta] We read the whole PHH dataset: 21.6 million online cash hands from 2009, and the 10,000 hands Pluribus played against pros.
- [Theta] The biggest preflop leak is folding the BB to steals: 72 % of the time at 25NL 6-max. Pluribus folds 42 % (it faces smaller opens and pays no rake).
- [Theta] Players over-fold to overbets on the river: 72–78 % of the time.

**Verdict:** Used as background for player models, never as theory.

**Our take (opinion):** Old cash games are a weak guide to today's tournaments; the direction of the leaks is more useful than the numbers.

**Sources:** [findings](results/phh_2026-12-16/README.md), [data sources](docs/research/hand_history_sources_2026-12-16.md), [player models](docs/reference/models.md); paper [2312.11753](https://arxiv.org/abs/2312.11753).

</details>

<details>
<summary><b>Literature surveys</b> · 2026-12-15 and 12-21 · Reference</summary>

**Question:** What is worth building next?

**What we found**
- Three surveys: solving methods, product and study ideas (34 of them), and a deep-research report with seven notes on leaf nets, multiway, re-solving, warm starts, precision, equivalent cards and other solvers.
- The latest report puts better leaf-net training data first and found no published CFR trick that Theta lacks.

**Verdict:** They feed the [roadmap](docs/ROADMAP.md); each idea is measured before it ships.

**Our take (opinion):** The big gains left are in leaf nets, not in the core solver.

**Sources:** [methods](docs/research/methods_2026-12-15.md), [ideas](docs/research/ideas_round2_2026-12-15.md), [deep-research report](docs/research/deep_research_2026-12-21/report.md).

</details>

## For developers

    cargo test --release --workspace --exclude theta-check

- How the code is organised: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) (and [the guide](pdf/theta_solver.pdf)).
- Every task and setting: [docs/USAGE.md](docs/USAGE.md). Platforms and the GPU: [docs/PLATFORMS.md](docs/PLATFORMS.md).
- What's planned: [docs/ROADMAP.md](docs/ROADMAP.md). Saved benchmarks and solver comparisons: `results/`.

## Credits and licence

Theta Solver grew out of pie-rs (a port of HoldemResources Calculator 4.1), hiros-rs (a 2-way postflop solver
modelled on PioSOLVER 3) and the solving techniques of postflop-solver (b-inary). Licence: AGPL-3.0-or-later.
