# Design notes and history

Moved from the README (2026-12-14).

## Why

Solving the same 8-max 20bb ChipEV spot (`poker-coach/reports/experiments/octopi_match_2026-12-13`):

- pie-rs, Octopi and GTO Wizard agree on opens and on calls of all-ins.
- They disagree in the blinds, which is decided postflop: SB first in (Octopi raises 20%, GTOW 5%), BB vs a single open
  (GTOW calls about 6 points more), and pie's BB defends least. Giving GTOW Octopi's exact preflop tree did not change
  GTOW's answer, so the gap is how each solver plays postflop.
- Nobody we can run tells us which one is right. theta's job is to be that referee, then to be the solver.


## Parts

| Part | Source | Strength | Limit |
|---|---|---|---|
| Preflop, multiway | theta-core (from pie-rs, HRC-style Monte Carlo) | 8-max preflop, 100M hands in ~4 min | postflop is an abstraction: 1024/256/256 buckets, one bet size |
| Postflop, heads-up, exact | theta-postflop (from hiros-rs, Pio-style DCFR) | full trees, Pio's commands | matches postflop-solver to 0.01–0.07% pot on 4 spots; 3x slower |
| Reference | postflop-solver (`vendor/`, b-inary, AGPL-3.0, stopped 2023-10) | exact heads-up postflop, well tested | no preflop |
| Ideas | robopoker (`vendor/`, MIT) | MCCFR + card abstraction research code | research grade |
| Ideas | GTOpen (`vendor/`, Apache-2.0, MatthewPDingle) | 2–9-handed preflop lab with Leafnet, exact HU postflop, study views | own engine design; ideas re-implemented (CLAUDE.md, `NOTICE`) |

TexasSolver's original repository is gone from GitHub (only forks remain, 2026-12-13), so it is not used.

`vendor/` is git-ignored: clones, never edited. theta is AGPL-3.0, so postflop-solver's code may be copied into its
crates (with credit in the file header).

## Plan

1. **Cross-check** (`crates/theta-check`): solve the same heads-up spots in hiros and postflop-solver; game value,
   exploitability, per-hand EVs and strategies must agree. Until this passes, hiros numbers are unverified.
2. **Referee**: the disputed spots (BB vs the CO open, SB first in, 20bb). Take each solver's preflop ranges, solve a set
   of representative flops exactly, and measure which hands make money. That says whose blind ranges are closer.
3. **Realisation table**: from many exact hiros solves, how much of its equity each hand class realises by position,
   pot type and stack-to-pot ratio.
4. **theta preflop**: pie's multiway Monte Carlo preflop with the realisation table (heads-up) in place of the bucket
   abstraction; multiway pots keep pie's model until there is something better.
5. **Benchmarks**: every theta result checked against Octopi and GTOW where they agree, and reported where they don't.

## Layout

- `crates/theta-*`: the program (table above, `docs/MERGE.md`).
- `crates/theta-check`: theta-postflop vs postflop-solver on fixed spots (`cargo run --release -p theta-check --bin theta-check`).
- `fixtures/`: reference outputs the tests compare against.
- `tools/upi-harness/`: UPI scripts and the side-by-side runner.
- `docs/`: MERGE.md (the merge plan), SOURCES (where the copy came from).
- `vendor/` (ignored): `postflop-solver`, `robopoker`, `GTOpen` (`git clone --depth 1`).
- `results/`: saved outputs of every check and experiment.


## Result: referee test, BB vs CO open, 8-max 20bb ChipEV (2026-12-13)

Setup: CO opens to 2bb, BB calls; 0.125bb ante from every player on top of the stack (Octopi's structure); pot 5.5bb,
18bb behind. Each solver's own CO opening range and BB calling range (Octopi library; GTOW on Octopi's exact preflop
tree, `gtow_octopitree_8max_20bb_2026-12-13.json`). 44 representative flops (weights for all 1,755), postflop-solver,
bets 33% / 75% of the pot or all-in on every street, raises all-in only, donk bets allowed, each flop to 0.5% of the pot.
Call EV = BB's postflop pot share - 1bb, against folding. Files: `results/referee_bb_vs_co_20bb/` (ranges.json,
flops44.json, octopi.jsonl, gtow.jsonl, report.txt, report.json).

- BB realises 72% (Octopi ranges) / 74% (GTOW ranges) of its equity; equity 37.9 / 37.7%.
- Both solvers call hands that lose here: Octopi 19 classes (14.8% of hands, -33 mbb per BB hand dealt), GTOW 24
  (19.3%, -46 mbb): weak offsuit hands (43o -0.62bb, J3o, Q3o, 64o, 74o, Q2o, J2o...), which both call ~100%.
- Disputed hands (call frequency 20+ points apart): GTOW's extra junk calls (42o, 32o, 52o, 84o, J2o) lose in both
  worlds, but only about 8 mbb per BB hand dealt in total. Its extra suited / broadway calls (ATs, K6s, JTs, KQo,
  T9s, A6o) win as calls, but Octopi mostly 3-bets or jams those, and this test does not price the raise.
- Verdict: on the folds-vs-calls margin the referee leans Octopi (fold the worst offsuit hands), and the difference
  is small. The bigger finding is that both solvers' bottom offsuit calls look like losers under exact postflop play.
- Caveats: coarse postflop tree (a 3x raise tested on AcTc6d moved the BB's pot share 15.1 -> 15.4%); 44-flop sample
  makes single low-card classes noisy (95o shows +1.3bb); folded players' card removal ignored; raise alternatives
  not compared. Next: the same test with a richer tree (small raises, 2 sizes per street) on a subset of flops, to
  see whether the junk calls stay negative.
- Hardware: the first pass ran one flop at a time uncompressed (9 GB per flop, ~290% CPU, 12 GB swap, one flop 543 s).
  The last 8 flops ran 2 at a time with 16-bit compression where needed (~975% CPU, no swap growth).
  `scripts/referee_par.sh` does this with a shared flop queue.
