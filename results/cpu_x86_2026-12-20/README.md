# Theta's CPU solver on x86_64 (Intel / AMD), 2026-12-20

Brainstorm idea 4 (Kevin): tonight's RTX 4090 runs showed a good desktop CPU about as fast as the GPU for Theta's kernel,
so CPU speed on x86 matters for Linux and Windows users. Phase 2 of the cross-platform plan (docs/ROADMAP.md,
docs/PLATFORMS.md "x86_64: AVX2 and FMA") had never run on real x86 hardware; this session ran it on five x86 machines,
profiled the postflop hot loops, and changed what the profile and the timings pointed at.

**Results in one paragraph.** The x86-64-v3 build (AVX2, FMA) is 5-15 % faster than the portable SSE2 build on every
machine, with the same answers bit for bit (`same-bits.sh` on each machine), so `THETA_X86_LEVEL` now defaults to
`auto`. The tuned build `scripts/setup.sh` makes by default (`build-native.sh`, `-C target-cpu=native`) was the
surprise: on processors with AVX-512 LLVM fills the showdown and fold sweeps with gather / scatter instructions, and
the native build was **twice as slow as x86-64-v3 on an Intel Xeon (Ice Lake)** and 4-22 % slower on AMD Zen 4;
`build-native.sh` now adds `+prefer-no-gather,+prefer-no-scatter` on x86_64, which brings it back to v3's speed or a
little better. In the code, the compact storage's 8-bit codec spent most of its time in the per-hand guard for rows with
an odd number of hands (a byte-at-a-time scalar loop); a word-at-a-time version is 2.5-4.6x faster there and the compact
turn solve 10-15 % faster, same bits. The showdown sweep (60 % of a turn solve's instructions) is a serial f64 prefix sum
whose order fixes the answer's bits; nothing in it was changed.

## Machines

| name here | processor | where | threads theta used | vector ISA |
|---|---|---|---|---|
| epyc9654_zen4 | AMD EPYC 9654 (Zen 4, Genoa) | Runpod CPU pod cpu3c, 8 vCPU, 16 GB, secure (EU-RO-1) | 8 | AVX2, AVX-512 |
| epyc9575f_zen5 | AMD EPYC 9575F (Zen 5, Turin) | Runpod CPU pod cpu5c, 8 vCPU, 16 GB, secure | 8 | AVX2, AVX-512 (512-bit datapath) |
| tr5995wx_zen3 | AMD Ryzen Threadripper PRO 5995WX (Zen 3) | host of an RTX 3070 community pod (cgroup quota 21.25 CPUs) | 21 | AVX2 |
| xeon8352v_icelake | Intel Xeon Platinum 8352V (Ice Lake SP) | host of an RTX 4090 community pod (quota 17 CPUs; no public TCP port: driven through the exec API) | 17 | AVX2, AVX-512 |
| epyc7b12_zen2 | AMD EPYC 7B12 (Zen 2) | host of an RTX 3070 community pod (quota 13.6 CPUs; exec API): the final check of this branch | 13 | AVX2 |

All are shared cloud hosts (neighbours on the other cores): ratios over alternating runs are what counts, single
runs of tens of milliseconds are at the timer's resolution. Ubuntu 24.04, Rust 1.99.1, `--release` (fat LTO, one
codegen unit) for everything timed. `machine.txt` in each folder: `lscpu`, memory, kernel, toolchain.

**Settings.** `scripts/bench.sh` cases (THETA_CACHE=off, THETA_TUNE=off: every core, medians of the repeats, the two
builds alternating case by case); `pf_perf` runs with THETA_THREADS=1 and PF_PERF_ITERS fixed. **Ante structure:**
the postflop spots have no ante (the pot is dead money at the root: k72r = theta-check flop_srp20 Kh7d2c pot 1000 stack
3500; turn = turn_srp Kh7d2c5s pot 1000 stack 2000; river2k = river_srp, 2000 iterations; play_turn = Play's exact
turn re-solve, 100bb, blinds 100/200, no ante; save = .theta save + load of turn_srp); the preflop cases (nash6,
mc6_det) post a BB ante of 1bb first, from the stack, no other ante.

## Profile (where the time goes on x86)

`perf` is not allowed in these containers (`perf_event_paranoid` 4, no CAP_PERFMON), so the profile is valgrind's
callgrind (instructions per function, one thread, turn_srp, 100 iterations; `epyc9575f_zen5/callgrind_*.txt`).
Valgrind cannot run AVX-512 code, so the native builds were timed, not profiled.

| function | portable f32 | v3 f32 | portable compact | v3 compact |
|---|---|---|---|---|
| total instructions | 23.6 G | 18.0 G | 38.1 G | 28.0 G |
| `sweep::showdown_into` (showdown sweep, prefix sums) | 47 % (+ ~12 % inlined iterators) | 55 % (+ ~13 %) | 26 % | 32 % |
| `fold_into` | 8 % | 9 % | 10 % | 12 % |
| `walk` / `walk_k` (reach propagation, regret and strategy updates) | 9 % | 5 % | 5 % | 3 % |
| `regret_match_into` | 7 % | 4 % | 4.5 % | 2.5 % |
| `fp8::encode_words` (8-bit regret encode + per-hand guard) | - | - | 19 % (+ 7 % inlined) | 22 % (+ 4 %) |
| `Packed::load_regrets` (8-bit decode) | - | - | 4 % | 2.5 % |

- The showdown sweep is a serial walk over the opponent's hands in strength order with f64 sums (`cum`, per-card
  sums): its order of additions is part of the answer's bits, so it cannot be split or vectorised without changing
  results. Making its zero-reach branch branch-free (the same bits) was tried: no gain on Zen 5 (within noise, slower on
  v3), dropped.
- `encode_words` was the clear target: the guard that keeps a hand with a positive regret from coming back all zero
  ORs the actions' rows hand by hand; with an odd hand count every other row starts in the middle of a 16-bit word and
  the old code read each code with a shift and mask, one byte at a time.
- A first rewrite of the encode / decode loops themselves into two plain loops (bytes, then words) changed nothing
  (LLVM already vectorised them) and was reverted.

## 1. Portable (SSE2) vs x86-64-v3, same code

`scripts/x86-ab.sh` (build-x86-v3.sh: both builds with the benchmark examples, `same-bits.sh`: **every answer the same
on every machine**, then `bench.sh ab`). Median wall time, v3 against portable (negative = faster):

| case | Zen 3 | Zen 4 | Zen 5 | Ice Lake |
|---|---|---|---|---|
| k72r (flop, every thread) | 57.1 -> 54.1 s, **-5.2 %** | 194.3 -> 167.7 s, **-13.7 %** | - | 72.8 -> 66.5 s, **-8.7 %** |
| turn | -11.1 % | -11.1 % | 0 % (CPU time -20 %) | -13.6 % |
| river2k (one thread) | -18.2 % | -10.0 % | -28.6 % | +33 % (noise: 0.23/0.14/0.15 vs 0.13/0.20/0.20 s) |
| play_turn | -13.0 % | -15.0 % | -14.7 % | -8.5 % |
| save | -7.1 % | -10.3 % | 0 % (CPU time -15 %) | -2.6 % |
| nash6 (preflop) | -5.0 % | -10.5 % | -8.2 % | -5.4 % |
| mc6_det (preflop Monte Carlo, one thread) | -11.4 % | -7.6 % | +10 % (noise: 2.69-3.13 vs 2.70-3.42 s) | +11 % (noise: 4.35-6.21 s) |

The two "slower" single-thread rows on the noisy hosts swing more between repeats than between builds; every
multi-threaded case and every CPU-time figure is faster. Raw: `*/ab*/`, `*/ab*.log`.

## 2. The tuned build (`-C target-cpu=native`) and gathers

| machine | native vs x86-64-v3 | native + `prefer-no-gather,prefer-no-scatter` vs x86-64-v3 |
|---|---|---|
| Zen 3 (AVX2 only) | k72r -0.2 %, turn +5.9 % (one timer step), save -3.6 %: equal | k72r -0.7 %, the rest equal |
| Zen 4 (AVX-512) | turn +10.4 %, river2k +22 %, play_turn +8.5 %, save +3.9 % | turn +5.7 %, river2k 0, play_turn -0.5 %, save -14.8 % |
| Zen 5 (AVX-512), pf_perf turn one thread, fastest of 6 | f32 0.727 vs 0.711 s; x86-64-v4: 0.845 s | 0.703 s; without AVX-512 0.704 s |
| Ice Lake (AVX-512), pf_perf turn, median of 5 | **0.824 vs 0.406 s (one thread), 0.784 vs 0.390 s (16 threads): twice as slow** (k72r 138.9 vs 66.5 s) | **0.392 / 0.370 s**; with prefer-256-bit too 0.398 / 0.377 s |

Instructions in pf_perf (Ice Lake builds, `xeon8352v_icelake/intel_native_insns.txt`): x86-64-v3 0 gather / scatter,
native 29 (in `showdown_into`, `fold_into`, `walk_si`, the storage walk), native without gathers 0. The card-indexed
reads of the sweeps' last loops (`card[a]`, `card[b]`, `reach[same[h]]`, the scattered write `out[h]`) become gathers
and scatters with AVX-512; on Intel they are very slow (most likely the Downfall / GDS microcode mitigation), on AMD
slower than the scalar loads. **Change:** `scripts/build-native.sh` and `build-native.ps1` add
`-C target-feature=+prefer-no-gather,+prefer-no-scatter` on x86_64 (LLVM tuning features: the instruction set and the
answers do not change; rustc's note that they are not Rust features is hidden with `-A warnings`).

## 3. The compact storage's 8-bit guard (code change, same bits)

`fp8::guard_words`: the OR of the actions' rows is now word by word for every row (a row that starts mid-word ORs
`(word[j] >> 8) | (word[j + 1] << 8)`, the high byte of one word and the low byte of the next), and the last word of an
odd row has its stray high byte cleared; the fix-up of all-zero hands is unchanged. The same codes as before
(`fp8::tests::the_word_guard_matches_the_byte_guard`: random rows of 1-5 actions x 1-1400 hands against the byte
encoder `encode`; `words_hold_the_same_codes` now crosses block and word boundaries; the fingerprints below).

`fp8_bench` (ns per entry of `encode_words`, 3 actions; `FP8_BENCH_N` hands; x86-64-v3 unless noted):

| hands per row | Zen 3 | Zen 5 v3 | Zen 5 native | Ice Lake (noisy) |
|---|---|---|---|---|
| 1081 (odd) | 2.08 -> 0.74 (2.8x) | 1.22 -> 0.42 (2.9x) * | 1.06 -> 0.23 (4.6x) * | 1.78 -> 1.50 |
| 1325 (odd) | 2.19 -> 0.86 (2.5x) | | | |
| 700 / 1326 (even) | equal (0.86 / 0.73) | equal | equal | equal |

\* Zen 5 was measured with an intermediate version (byte-wise OR, the same codes); the final word-wise version was
measured on Zen 3 and Ice Lake. On even rows the final version runs the same loops as before.

Solves, `pf_perf` one thread, median seconds (fingerprints identical before / after in every row):

| solve | Zen 3 | Zen 5 v3 * | Zen 5 native * | Ice Lake |
|---|---|---|---|---|
| turn_srp 300 it., compact | 0.483 -> 0.437 (**-9.5 %**) | 0.805 -> 0.705 (-12 %) | 0.845 -> 0.730 (-14 %) | 0.602 -> 0.535 (**-11 %**) |
| river_srp 2000 it., compact | 0.157 -> 0.133 (**-15 %**) | | | |
| turn_srp, f32 (codec not used) | 0.417 -> 0.429 (+3 %) | noise | noise | 0.433 -> 0.466 (+7.6 %) |
| river_srp, f32 | 0.098 -> 0.098 | | | |

The f32 rows do not run the changed code; those runs always started the old binary first in each pair. The final check
on Zen 2 (section 4) times them with the order alternated.

## 4. Final check of the branch on x86 (Zen 2, AMD EPYC 7B12): `epyc7b12_zen2/`

The public mirror's commit 3d9cc93 (the same postflop and script files as main) against it plus this branch's changed
files (`fp8.rs`, `fp8_bench.rs`, `x86_level.rs`, `bench.sh`, `same-bits.sh`), both built `-C target-cpu=x86-64-v3`.

- Tests (`cargo test --profile fast-test -p theta-postflop -p theta-runtime`), baseline and x86-64-v3 builds:
  theta-postflop 122 passed (the new fp8 tests included), theta-runtime 39 / 40 passed; the one failure on both,
  `os::tests::a_signal_reaches_the_handler`, is the pod's: the job ran under `nohup`, which leaves SIGHUP ignored, and
  `on_stop` keeps an ignored signal ignored by design (os.rs). It passes on this Mac.
- `bench.sh ab` main -> branch, 5 repeats, the f32 code paths (not changed): turn -6.5 %, river2k 0, play_turn +0.9 %,
  save -2.1 %, nash6 +3.2 %, mc6_det +0.2 %; k72r (3 repeats) 94.1 -> 92.9 s (-1.3 %). Answers identical.
- `pf_perf` one thread, 8 rounds, **order alternated** (`pfab_alt.txt`), median seconds, fingerprints identical:

| solve | main | branch | |
|---|---|---|---|
| turn_srp 300 it., compact | 0.725 | 0.636 | **-12 %** |
| river_srp 2000 it., compact | 0.212 | 0.182 | **-14 %** |
| turn_srp, f32 | 0.620 | 0.624 | +0.7 % (noise) |
| river_srp, f32 | 0.135 | 0.134 | -0.7 % |

So the f32 differences of section 3 (old binary always first) were the run order, not the code.

## 5. This Mac (M3 Pro), the branch against main: `mac_m3pro/`

The same two `pf_perf` builds as section 4 but arm64 (main's `fp8.rs` vs the branch's, `--release`), 8 rounds with the
order alternated, one thread and 11, under `bench.sh lock --quiet` (started at load 2.1 at 05:54; other agents' work
had raised it to 7.4 by the end, 05:55; swap 1.9 GB in use, unchanged). Median seconds; fingerprints identical:

| solve | main | branch | |
|---|---|---|---|
| turn_srp 300 it., compact (1 / 11 threads) | 0.943 / 0.938 | 0.822 / 0.822 | **-13 %** |
| river_srp 2000 it., compact | 0.193 / 0.193 | 0.162 / 0.162 | **-16 %** |
| turn_srp, f32 | 0.625 / 0.621 | 0.631 / 0.629 | +0.9 / +1.3 % (code not changed; within the 3 % bar) |
| river_srp, f32 | 0.119 / 0.119 | 0.118 / 0.118 | -1 % |

`fp8_bench` (ns per entry of `encode_words`): 1081 hands 2.47 -> 1.09 (2.3x), 700 hands 1.21 -> 1.21. The Mac is not
slower: the change helps it as much as x86. The x86-64-v3 default and the build-native flags do not apply to arm64.

## Cost

Runpod, results/gpu_cloud/ledger.tsv: EPYC 9654 pod 46 min $0.184, EPYC 9575F pod 43 min $0.201, RTX 3070 pod (Zen 3
host) 41 min $0.089, RTX 4090 pod (Ice Lake host) 33 min $0.187, RTX 3070 pod (Zen 2 host) 29 min $0.063: **$0.72 in all** for this session (the ledger's total $0.90 of $15). Pods were driven
over ssh (`runpod.sh launch --cpu ... --ssh`, new: CPU pods, sshd with this Mac's public key, no script) or, where the
host had no public TCP port, through the v2 exec API.
