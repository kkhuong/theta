# CPU postflop speed, accuracy unchanged (2026-12-20, branch theta-cpu-speed)

Kevin approved the work on 2026-12-20 ("can we do 1,2,3,4"; more speed work later the same evening). This branch has
two of those items: 4 (faster compact storage) and 5 (the postflop CPU micro pass). Item 3, checking accuracy less
often on long solves, was dropped (Kevin: "we care about accuracy still"). Nothing of it is on the branch: no change
to when a solve checks or stops.

**Every change here gives the same bits.** No golden changes, no change to any solve's stopping point or iteration
count, no new `unsafe`.

**Ante structure.** The spots are theta-check's: postflop, pot 1000, **no ante**, the pot is dead money at the root
(`crates/theta-postflop/examples/pf_perf.rs`: turn_srp Kh7d2c5s and flop_srp20 Kh7d2c, 33/75 % bets + all-in).

## Item 4: compact storage (8-bit river regrets)

Starting point. results/speed_pass_2026-12-17 measured encoding at about 18 % of a compact solve's CPU and compact at
35 % more per iteration than low_memory. Most of that was the per-hand guard on odd hand counts, and main already
made that faster (c8e2a0c, results/cpu_x86_2026-12-20 §3: compact turn -13 % on this Mac). A profile on main
(`sample`, turn_srp compact, 3 threads) still showed `fp8::encode_words` at 14.6 % of the solve's samples and
`Packed::load_regrets` at 7 %.

What changed (`fp8.rs`, `tree.rs`; safe code):
- `fp8::encode_words`. The codes are written one action row at a time into a byte scratch, and the guard's OR of
  each hand's codes happens in the same loop. One vectorised test looks for any hand that is all zero, and the
  fix-up runs only when one is. The bytes are then packed into words. The row's maximum is read from the f32's bits:
  the same value as the float fold for every input, NaN, infinities and -0.0 included. The old encoder is kept as
  `encode_words_ref`.
- Trimmed rows (the `trim` lever, `Live`). `gather` used to make one `copy_from_slice` (a `memcpy` call) per run
  between left-out hands, and those runs are about 5 hands long. It now copies a run of at most 8 as a fixed block
  of 8; the block's overhang is overwritten by the next run, which starts where this one ends. `decode_spread`
  decodes the stored codes straight into the hands' places. Before, the row was decoded and then spread with one
  `copy_within` per run. `gather_ref` is kept as the reference.
- Tests:
  - `fp8::tests::the_fast_encoder_gives_the_reference_codes`: 3,000 random rows of every shape (n = 0, odd and even
    widths, rows that are not whole actions), with zeros, negatives, -0.0, NaN, infinities, values that fire the
    guard, and all-zero hands. Same codes and scale; `row_max` equals the fold.
  - `tree::raise_level_tests::live_gather_and_spread_are_inverse`: 600 random lists, n up to 700; `gather` equals
    `gather_ref`, and `decode_spread` equals decode followed by `spread`, bit for bit.
  - theta-postflop suite: 157/157.
- `pf_perf` has a new option, `PF_PERF_LEVERS=off|trim|share|on`.

Measurements tonight. The machine was loaded (leaf-net night run, load 20-40), so these are counts from
`/usr/bin/time -l` ("instructions retired" is close to exact; "cycles elapsed" is noisy). The timings of record
are in the Timings section below.

| what (663 hands x 3 actions, 121 left out) | before | after |
|---|---|---|
| encode a row, no left-out hands: instr / cycles per entry | 13.1 / 3.6-4.2 | 11.8 / 3.1-3.3 |
| store a trimmed row (gather + encode) | 18.7 / 5.4-5.7 | 15.0 / 3.8-3.9 |
| load a trimmed row (decode + spread) | 10.4 / 2.8-2.9 | 10.2 / 1.4-1.7 |
| `pf_perf` turn_srp compact, 60 it., 1 thread, levers off: instructions / cycles | 16.34 G / 4.11 G | 16.07 G / 4.10 G |
| same with both levers | 17.97 G / 4.77 G | 17.62 G / 4.47 G |

Fingerprints (root strategy, both players' per-hand EVs) are identical before and after, levers off and on.
(`crates/theta-postflop/src/tree.rs` `fp8_row_bench` is an ignored test for the row numbers.)

Compact still runs about 18 % more instructions than low_memory on this turn (16.05 G against 13.60 G; cycles
+14 %). Most of what is left is the vectorised encode loop itself: about 8 instructions per entry, a third of them
the random bits.

**Random source: not changed.** Measured with a one-multiply hash in place of the three-multiply hash, the encode
loop was about 6-8 % cheaper. That is roughly 1-3 % of a compact solve. It would change every compact answer, and
the GPU's 8-bit encoder (`gpu.rs`, `gpu_subtree.rs`) would have to change with it so the two stay bit for bit
(`gpu::tests::gpu_encoder_matches_the_cpu_bit_for_bit`). Not worth it.

**Fused decode + regret matching: rejected.** Regret matching straight from the codes, with no decoded buffer, cost
more: 7.8 instructions and 2.3 cycles per entry, against 6.0 and 1.6-2.2 for decode then match. The buffer sits in
L1, and decoding twice (once for the sums, once for the division) costs more than the buffer.

## Item 5: postflop CPU micro pass

Profile on main + item 4 (`sample`, pf_perf flop_srp20 = k72r, 3 threads, self samples):

| function | share |
|---|---|
| `fast::walk` (inlined: regret update, strategy-sum update, node values) | 43 % |
| `fast::regret_match_into` | 29 % |
| `sweep::showdown_into` | 23 % |
| `fold_into` | 3 % |

Reading the hot instructions in the disassembly: the top one in `walk` (31 % of its samples at one address) is the
first load in the strategy-sum update (`s = s * gamma + reach`). The top ones in `regret_match_into` are the first
loads of the regrets. Both loops are already NEON-vectorised. The time is in bringing a decision's rows in from
memory after its children's walks have evicted them, not in arithmetic.

Tried:
- **Reciprocal + Markstein correction for regret matching** (`q = x * (1/d)`, `e = fma(-q, d, x)`,
  `q' = fma(e, 1/d, q)`). The coordinator's question was whether one reciprocal per hand could replace the
  division per entry. It gives the same bits: 0 of 397.8 million random quotients differed over a 2^-90 to 2^30
  range of regrets. On the M3 it is slower: 1.99 G against 1.37 G instructions, 0.43-0.47 G against 0.35 G cycles
  for 200,000 rows. The vector division pipelines well here, so this is not taken.
- **Regret update and strategy-sum update in one pass** (`fast.rs` `action_up`, the common case: f32 rows with sums
  and every hand learning). The two rows stream in together instead of one after the other, so more memory requests
  are in flight. It gives the same bits (every fingerprint identical), but `bench.sh ab` found no gain (below), so it
  was reverted. The branch leaves `fast.rs` as main has it.

## Timings (2026-12-20, 23:00-23:45, under the bench lock, data workers paused)

Main (origin/main efb0ec5) against the branch with both changes, built in the same target dir, alternating, 3 reps,
median. The machine was quiet for the compact runs (load 2.8 at the start); for the k72r runs the load rose between
reps (rep 3 of both binaries ran about 11 % slower), so CPU seconds are the steadier figure there.

Compact, `pf_perf` turn_srp, 300 iterations, 11 threads (`compact_ab.txt`; fingerprints identical at both settings):

| Levers | main solve s | branch solve s | change |
|---|---|---|---|
| off | 0.859 | 0.829 | -3.5 % |
| on (trim + share) | 0.966 | 0.935 | -3.2 % |

`bench.sh ab` on the f32 cases (`ab_postflop/`; every fingerprint identical):

| Case | main wall | branch wall | main CPU s | branch CPU s |
|---|---|---|---|---|
| k72r | 110.39 | 119.73 | 1138.0 | 1134.5 |
| turn | 0.35 | 0.37 | 2.87 | 2.83 |
| river2k | 0.12 | 0.12 | 0.12 | 0.12 |
| play_turn | 1.28 | 1.22 | 11.01 | 10.96 |
| save | 0.33 | 0.33 | 2.37 | 2.41 |

The script flags k72r (+8.5 % wall) and turn (+5.7 %). Those are load, not the code. In the first k72r pair, both run
while the machine was quiet, the branch took 109.58 s against 110.07 s. CPU seconds moved by 0.3 % or less on every
case. The f32 cases differ only by the one-pass update, so that change gains nothing measurable and was reverted.
The compact codec (item 4) is the kept result: about 3 % faster compact solves, same bits.
