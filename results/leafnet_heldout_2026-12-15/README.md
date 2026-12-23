# Leaf-net held-out audit (stream W32, 2026-12-15)

Question (after GTOpen PR #222, which found evaluation positions leaking into training in GTOpen's own leaf-net
pipeline): does theta's leaf net (`crates/theta-realize/src/leafnet.rs`, `examples/leafnet_data.rs`,
`leafnet_train.rs`, `leafnet_eval.rs`) ever train on positions kept back for evaluation?

**Answer: no leak.** No held-out position was in training, and no evaluation position (the referee spot, the Octopi
comparison) is in the training data. The numbers in `results/leafnet_2026-12-14/README.md` (held-out 0.315, referee
CO 0.048 / BB 0.097 with bias +0.054, Octopi gap 2.33) stand unchanged. One counting error was found: the shipped
net's "204 spots" are 172 distinct positions.

## How it was checked

A spot is fixed by its number `n` (the generator's random stream is seeded by `n` alone). The net sees per row the
two ranges (169 weights each), the SPR and the player; the flop decides the target. Overlap was measured on
`data.jsonl` (164 spots, n 0-163), `data_bench.jsonl` (40 lines, n 500000-500007) and `data_v2.jsonl` (2,652 spots,
n 1000000-1002651) under six keys: `n`; ranges + SPR + flop; ranges + SPR (the net's inputs); ranges + flop; ranges
only; the exact line.

| check | result |
|---|---|
| Trainer split (old rule: spot `n % 10 == 9` held out; `LEAFNET_FRACTION` keeps those) | Normalisation and the linear baseline use training rows only; the held-out error is only printed (no early stopping, no model choice on it) |
| Same position on both sides (any key, all 2,856 spots: 281 held out, 2,575 training) | **0** |
| Nearest training spot of a held-out spot (L1 over the 338 range weights) | median 16.4, minimum 4.2 (2 under 5, 43 under 10): neighbours of one generator, not copies |
| `data_bench.jsonl` vs `data.jsonl` / `data_v2.jsonl` | 0 shared positions; disjoint numbers |
| Repeats inside `data_bench.jsonl` | 40 lines = 8 positions solved 5 times (settings A-E of the cost benchmark): B-E byte-identical solves (24 exact repeats), A differs only in SPR (`SPR_MAX` 15 vs 8). None has `n % 10 == 9`, so all 40 were trained on: those 8 positions weighed 5x |
| Referee spot (8-max 20bb, CO opens, BB calls, Octopi ranges, SPR 3.25) | no match among the 2,856 spots; nearest at L1 83 (5x the typical held-out distance) |
| Octopi 20bb comparison (`octopi20`) | a full preflop solve calling the shipped net: no stored spots, nothing written back to training |

The overlap scripts (scratch, not kept): position keys as above, exact `json.dumps` of each line.

## What changed in the code

`leafnet::split` (used by `leafnet_train`) makes the rule explicit and impossible to turn off:

- a **position** is the pair of ranges (weights to 1e-6); the same ranges at another SPR, flop or solver setting are
  the same position;
- exact repeats (ranges, SPR, flop) are kept once;
- a position is held out when any of its spots has `n % 10 == 9` (so a position is never on both sides; on today's
  data this is exactly the old rule's held-out set: 0 spots moved);
- `LEAFNET_FRACTION` drops training spots only;
- the trainer prints and stores in the net's meta (`split`): spots read, repeats dropped, positions, held-out
  positions and spots, spots moved to the held-out side, spots left out by the fraction.

Tests: `leafnet::tests::split_keeps_held_out_positions_out_of_training` (a duplicated position never lands on both
sides, repeats dropped, subsampling never touches the held-out side) and `shipped_data_split_is_clean` (on
`data.jsonl` + `data_bench.jsonl`: 204 lines read, 24 repeats dropped, 0 moved, 16 held-out spots, every position
on one side only).

## Numbers that changed

None of the evaluation numbers: there was no leak. Counts corrected:

| where | before | now |
|---|---|---|
| shipped net (`data.jsonl` + `data_bench.jsonl`) | 204 spots | 204 spot lines, **172 distinct positions** (8 benchmark positions x 5); the new trainer keeps 180 spots (24 repeats dropped): 164 training, 16 held out |
| held-out set of the shipped net | 16 spots | 16 spots, 16 positions (unchanged) |

For the record, the shipped settings retrained with the new split (not shipped; `retrain_dedup.log`,
`referee_eval_dedup.txt`; `leafnet_train data.jsonl,data_bench.jsonl 40 5 48`, 6 rayon threads, 18.5 s):

| net | spots trained + held out | held-out RMS | referee CO rms / bias | referee BB rms / bias |
|---|---|---|---|---|
| shipped (`leafnet.tdat`, old trainer) | 188 + 16 (8 positions 5x) | 0.3150 | 0.048 / +0.005 | 0.097 / +0.054 |
| new split, repeats dropped | 164 + 16 | 0.3143 | 0.045 / -0.014 | 0.069 / +0.039 |

The held-out set is the same 16 spots, so the held-out RMS is comparable: unchanged within noise. The referee
numbers moved inside the run-to-run range the 2026-12-14 README gives (BB 0.055-0.097 across seeds and data
fractions), so they say nothing about the repeats either way.

The shipped `leafnet.tdat` was not retrained (its held-out and evaluation numbers are clean; retraining without the
repeats changes the shipped net and needs the 18-minute Octopi run to re-validate). The next retrain uses the new
split automatically; `docs/reference/leafnet.md` now gives the shipped file's exact training command
(`data.jsonl,data_bench.jsonl`, 40 epochs, 5 nets, 48 hidden).
