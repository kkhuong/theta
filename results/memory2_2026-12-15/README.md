# Two memory items of the refactor plan, done early (stream W33 "memory2", 2026-12-15)

Kevin asked for two items of phase 2 of `docs/REFACTOR_2026-12.md`, done now and done properly:

- **A. Tree node metadata into arenas** (theta-postflop). After W31 (`results/layout_2026-12-15`) regrets and
  strategy sums were in arenas, but the nodes themselves were still 2.2 M separate allocations on K72r (node boxes,
  child arrays, action lists, boards: 241.5 MB).
- **B. Preflop equity tables memory-mapped and shared between processes** (theta-core). Every process decoded the
  three-way table (85 MB) and built FGS's range table (92 MB) in its own heap.

Branch `worktree-agent-a2be5425a523f6ec1`, from origin/main 6a88692. Machine: M3 Pro (5 P + 6 E cores), 18 GB, macOS
26.5, shared with other agents. Every timing ran under the benchmark lock (`/Users/kkhuong/Code/.bench_lock`, taken by
`quiet.sh`: no rustc, 1-minute load under 3), fresh processes, base and new alternating run by run, medians of 3 (12
processes for the concurrent preflop cases). Release builds (fat LTO), `CARGO_TARGET_DIR=target-w33`.
`THETA_CACHE=off THETA_TUNE=off` everywhere. **Postflop: no ante** (the pot is dead money at the root). **Preflop:
BB ante 1bb posted first from the stack** (`bb_ante_first` / `BigBlindAnteFirst`), no other ante.

Labels: `base` = origin/main 6a88692 (W31's row arenas, per-node metadata, tables in the heap); `w33` / `new` = this
branch's final code.

## Before and after

Wall = the program's own solve time where it reports one (k72r, turn, river, play: build + solve), else the process's;
CPU = user + sys; RSS = peak resident set (`/usr/bin/time -l`), MiB for the postflop rows (as W31's tables), MB for the
preflop rows; footprint = macOS's peak physical footprint (the process's private memory: mapped file pages that
other processes share are not in it).

| benchmark | base | new | change |
|---|---|---|---|
| **K72r** (theta-check flop_srp20), wall / CPU / peak RSS | 111.77 s / 1164.4 s / 4508 MiB | 108.71 s / 1132.6 s / 4437 MiB | wall -2.7 %, CPU -2.7 %, RSS -71 MiB (-1.6 %); fingerprint byte-identical |
| K72r tree build (in-program `build_s`) | 0.203 s | 0.122 s | -40 % |
| K72r tree alone (`pf_mem flop_srp20`: build + walk), wall / peak RSS | 0.29 s / 274.6 MB | 0.17 s / 200.4 MB | -41 %, -74 MB (-27 %) |
| K72r node metadata (`pf_mem`) | 241.5 MB in 2.2 M allocations | 172.1 MB in 1 chunk | -29 % |
| report (13 flops), wall / CPU / peak RSS | 69.03 s / 555.5 s / 1098 MiB | 67.94 s / 547.0 s / 1099 MiB | wall -1.6 %, CPU -1.5 %, RSS equal (noise 1087-1100) |
| turn (turn_srp) | 0.304 s / 2.92 s / 35 MiB | 0.287 s / 2.90 s / 35 MiB | wall -5.6 %; fingerprint byte-identical |
| river (river_srp) | 0.005 s / 3 MiB | 0.005 s / 3 MiB | equal; fingerprint byte-identical |
| river, 2000 iterations | 0.122 s / 0.12 s | 0.117 s / 0.11 s | wall -4.1 % |
| save + load (`.theta`, turn_srp after 100 iterations) | 0.280 s, save 0.020 s, load 0.032 s, 14.4 MB file | 0.260 s, save 0.020 s, load 0.032 s, same file | equal |
| Play re-solve, turn / river | 1.191 s / 0.038 s | 1.095 s / 0.038 s | turn -8 % (noise-level), river equal |
| 4 x turn_srp at once (2 threads each): round wall / summed CPU / summed RSS | 1.382 s / 10.05 s / 101.5 MiB | 1.270 s / 9.71 s / 99.9 MiB | CPU -3.4 %, RSS -1.6 % |
| memory estimate check (Kh7d2c 75 %/all-in, full tree, 20 it.): peak RSS | 1032 MiB (f32), 590 MiB (16-bit) | 1014 MiB, 572 MiB | -18 MiB; estimate recalibrated (below) |
| **preflop tables load** (`fgs_bench tables`: 2-way, 3-way, FGS) wall / private footprint | 0.200 s / 251 MB | warm 0.030 s / 2 MB (180 MB RSS, all shared file pages); cold (first run, writes the files) 0.300 s / 251 MB | warm 6.7x faster |
| **4 x FGS depth 2, 9 players at once** (`fgs_bench ft9 2 1`, 2 threads each), per process: wall / CPU / RSS / private | 77.25 s / 153.0 s / 277 MB / 276 MB | 70.19 s / 139.2 s / 213 MB / 32 MB | wall -9 %, private memory -244 MB per process; 4 processes: 1104 MB -> 128 MB private + 177 MB shared |
| **4 x enumerated 6-max 25bb at once** (`theta call nash`, 2 threads each), per process | 5.84 s / 10.30 s / 161 MB / 158 MB | 4.10 s / 7.18 s / 124 MB / 35 MB | wall -30 %, private -123 MB per process; 4 processes: 632 MB -> 140 MB private + 85 MB shared |

Same answers everywhere: the K72r, turn and river fingerprints (every per-hand EV, root strategy and exploitability)
are byte-identical (`cmp`; `compare.py`: OOP value diff 0.0000 % pot, per-hand EV |diff| 0.0000); the report's
overall numbers are equal; every one of the 36 FGS processes printed the same end-equity checksum (1.967572570637e5)
and every one of the 36 nash6 outputs is identical number for number (`preflop_summary.py`, with
`results/pre_perf_2026-12-15/compare.py`); `fgs_bench tables` prints the same checksum in all four modes.
With `THETA_TABLE_CACHE=off` (label `heap`) the new code behaves as base (252 MB, 0.22 s).

Why the warm preflop runs are faster, not only smaller: no decoding (0.2 s per process), and the four processes read
one physical copy of the table instead of four (the system-level cache holds one copy), which most likely explains
most of nash6's -30 % (its showdown updates read the 85 MB table at random).

## A. Node metadata in a node arena (theta-postflop)

What changed (`crates/theta-postflop/src/arena.rs`, `tree.rs`):

1. **One more arena per tree, `arena::NodeArena`**: raw chunks, mapped from the OS from 1 MiB up (`mmap` / `munmap`
   on Unix, the system heap on Windows; as W31's row arenas), sized from the builder's exact count
   (`TreeCount::meta_bytes`, new: bodies + child slots + action lists + chance cards and mirrors, alignment
   included; `estimate::tests` checks it equals the built tree's layout byte for byte). K72r: one chunk.
2. **Depth-first order**: the builder reserves a decision's body, writes its actions, reserves its children's slots,
   then builds each child's subtree into its slot. A subtree is one contiguous stretch of the node arena (as of the
   row arenas); a node's children are contiguous (`&[Node]`), so `par_iter_mut`, `split_at_mut` and indexing work as
   before.
3. **Handles that keep the node API**: `Node::Action(NodeBox<ActionNode>)` / `Node::Chance(NodeBox<ChanceNode>)`
   (`NodeBox` owns its value like a `Box`, derefs to it), `children: Seq<Node>`, `actions: Seq<Action>`, chance
   `cards: Seq<Card>`, `mirrors: Seq<Mirror>` (`Seq` owns its values like a `Vec`, derefs to a slice; `From<Vec>`,
   `collect`, `clone` (a heap copy), `to_vec`, `into_iter`, `truncate`, comparisons with vectors). Each handle holds
   an `Arc` of its chunk (8 bytes, like the `Vec`'s capacity it replaces), so the chunk is freed (unmapped) when the
   last handle into it goes, and a node moved or swapped out of its tree stays valid: sound in safe code. Chunks hold
   bytes only; each value is dropped by its handle.
4. **Boards inline**: `tree::Board` (five cards and a length, 6 bytes, derefs to `[Card]`) instead of a `Vec` per node
   (8.6 MB of 16-byte heap blocks on K72r); the builder's state copies it instead of cloning a vector.
5. **Decision ids**: `ActionNode::id: u32`, depth-first pre-order from 0 at the root, in the padding (no size cost):
   the stable key phase 3 needs to keep Pio's state beside the tree (`layout_2026-12-15`'s notes).
6. **Pio fields out of line**: `ActionNode::pio: Option<Box<PioNode>>` holds the combo lock, the incentives and the v4
   walks' rows (`v4`, `v4_large`), `None` unless a UPI command or a Pio walk sets them (never for theta's own solves).
   ActionNode 240 -> 168 bytes. This is the first step of phase 3 ("engine node types contain no Pio fields"): the
   crate can move `PioNode` into its own store keyed by `id`.

Readers: unchanged apart from (a) split borrows through the box: `Box` lets two fields of a node be borrowed apart,
a user type cannot, so 18 match arms got `let a = &mut **a;`; (b) places that wanted a `Vec` copy (`.to_vec()`
instead of `.clone()`: about a dozen sites, among them `theta-api` Play's `actions` and a test); (c) the Pio-field accesses,
mechanically (`a.v4.as_ref()` -> `a.pio.as_ref().and_then(|p| p.v4.as_ref())`, about 190 sites in solver.rs and
theta-upi; five v4 update walks read the combo lock once per node into a local instead of beside the v4 row).
The fast kernel, CFR variants, best response, GPU flattening, saves, locks, models, why / exploit and theta-upi
read the same values through the same field names; the arithmetic order is untouched, hence the same bits.

K72r, `examples/pf_mem.rs` (updated to count the node arena):

| part | base: held | new |
|---|---|---|
| node bodies | 136.6 MB (558,024 x 240 B boxed + 3,000 chance x 112 B) | 89.7 MB (168 B / 88 B, in the arena) |
| children (`Node` values, 40 B) | 62.2 MB in 561 k vectors | 60.3 MB |
| actions (16 B each) | 34.1 MB in 558 k vectors (capacity 4 per menu) | 21.9 MB (exact) |
| boards | 8.6 MB in 561 k vectors | 0 (inline) |
| chance cards / mirrors | (in node boxes' vectors) | 0.1 MB |
| total | 241.5 MB, 2.2 M allocations | 172.1 MB, 1 chunk |

### Considered: a flat tree with u32 ids

The brief's first suggestion was flat node records with `u32` child ids instead of pointers. The same information in
flat records (node kind / player / flags, first child u32 + count, invested `[f64; 2]`, a showdown-table index, an
8-byte row offset per decision, actions 16 B) would take about 85-100 MB on K72r, against 172 MB here. I did not do
it in this stream: every walk would change from `match node { Node::Action(a) => a.children ... }` to id lookups,
about 1,000 sites (solver.rs 337 node matches, theta-upi's session.rs 221, fast.rs, variants.rs, gpu.rs, rnr,
saves), including the Pio walks that phase 3 moves out of the engine anyway; parallel mutable walks would need
unsafe disjoint access instead of `&mut [Node]` splits; and each rewritten walk risks the bit-identical bar. The
layout here gets the arena's benefits (one allocation, depth-first locality, returned to the OS, exact size known
before the build, ids) with readers untouched, and leaves the rest a mechanical step: once the Pio walks live in
theta-pio, theta's own walks (fast.rs, variants.rs, gpu.rs) are few enough to move to flat records, and
`NodeArena` / `id` are already where they would go. The remaining per-node cost here is the 40-byte `Node` slot
(terminals carry pot, invested and the showdown table; 60 MB on K72r), the two 24-byte row handles and the 24-byte
list handles per decision.

### Memory estimate (recalibrated)

`estimate::estimate` now adds the exact node metadata (`count.meta_bytes`) and a smaller per-node term for the rest
(scratch, showdown tables, hand tables): bytes = 8 x entries + meta_bytes + 150 x nodes + 8 MB (16-bit: 4 x entries
+ meta_bytes + 190 x nodes + 8 MB). Calibrated as W31 did on `bench_iso Kh7d2c full [compressed] 20` (75 %/all-in,
full tree: 372,568 nodes, 40.4 MiB metadata, `raw/estimate.txt`): measured 1014.5 / 572.3 MiB, the model gives
1016.4 / 573.2 MiB (the old model 1036 / 596). The K72r benchmark tree: 4.49 GiB estimated vs 4.33 GiB measured
(4.58 vs 4.40 before). theta-api's estimate text says so (`postflop.rs`).

## B. Preflop tables mapped from theta's table cache (theta-core)

What changed (`crates/theta-core/src/native/mapped.rs`, new; `preflop3.rs`; `fgs.rs`):

1. **`native::mapped::Doubles`**: a table of doubles mapped from a cache file or in the heap; derefs to `[f64]` through
   a stored pointer and length (no branch in the solvers' inner loops).
2. **Cache file** `<cache dir>/tables/<name>.tmap`: header (magic `THETAMAP`, format 1, byte-order tag 0x01020304 as
   written, value size 8, count, 64-bit key, CRC-32 of the values, name) padded to 4096 bytes, then the doubles in
   the machine's byte order. The mapping is page-aligned, so the values are aligned for `f64` on every platform
   (checked at run time anyway). Files: `3wh-theta.tmap` / `3wh-hrc.tmap` (85.2 MB), `fgs3-theta.tmap` /
   `fgs3-hrc.tmap` (91.7 MB).
3. **Key** (FNV-1a over the parts, stable across builds and platforms): the three-way table's source (a data-dir
   file by path, size and modification time; the data built into the program by its CRC-32) and mode (HRC's doubles
   or theta's); FGS's table: that key, the ranking file's text and a construction version. A file whose magic,
   format, byte-order tag, value size, count, key or checksum does not match is rebuilt; the CRC is verified on
   every open (included in the warm 0.03 s).
4. **Rebuild**: decode as before, write a temporary file beside the target and rename it over (readers never see a
   partial file; on Unix processes mapping the old file keep it; temporary files older than an hour are removed),
   then map the new file (no re-check of the checksum just computed). Two processes that miss at once both build;
   the last rename wins, same content. Any failure (no cache directory, read-only or full disk, mapping refused,
   Windows refusing to replace a mapped file) keeps the decoded vector in the heap: same numbers.
5. **Switches**: `THETA_TABLE_CACHE=off` (heap, the old behaviour), `THETA_TABLE_CACHE_DIR` (another directory).
   Default directory: `tables/` in theta's cache directory, which theta-api's solve cache uses too: the one
   definition is now `theta_core::native::mapped::cache_dir` (theta-api's `cache::default_dir` calls it); the solve
   cache only handles its own 64-hex-named files, so it neither counts nor evicts the tables.
6. **FGS's range table** is loaded under a lock so one thread builds it on a miss; it is keyed by the three-way
   table's key without loading that table (a warm FGS start maps both and decodes nothing).
7. **Dependencies added** (well-known crates): `memmap2` 0.9 (mmap on Unix, `CreateFileMappingW` / `MapViewOfFile`
   on Windows; it was in the local cargo registry, not yet in Cargo.lock) and `crc32fast` 1 (already in Cargo.lock
   through other crates; hardware CRC on x86_64 and aarch64).

Load time (`fgs_bench tables`, medians of 3): base 0.198 s (three-way 0.091 s); new with the cache off 0.223 s;
cold (empty cache directory: decode, build FGS's table, write 177 MB) 0.297 s; warm (map + CRC of 177 MB) 0.027 s
(three-way 0.013 s). Disk: 354 MB for both number sets of both tables (theta's own numbers only: 177 MB).

Per-process and shared memory, 4 processes at once: the private footprint drops from 276 to 32 MB (FGS) and from 158
to 35 MB (nash6) per process; the tables are one 177 MB (85 MB for nash6) copy in the OS page cache shared by all,
visible in each process's RSS (213 / 124 MB) but counted once in the machine's memory.

## Portability (Kevin's rule)

- No new platform code in theta-postflop: the node arena uses W31's `os_map` / `os_unmap` (`cfg(unix)`, with the system
  heap elsewhere); `Seq` / `NodeBox` / `Board` are plain Rust; every type in a chunk is 8-byte aligned or less
  (asserted up to 64).
- theta-core's mapping goes through `memmap2` (Unix and Windows; any target memmap2 supports), with the heap as the
  fallback for any failure, so a platform where mapping fails still works. Byte order is tagged in the header;
  alignment is checked at run time. No macOS-only path, no M3 constants; the cache directory follows each OS's
  convention (macOS `~/Library/Caches`, XDG on Linux / BSD, `%LOCALAPPDATA%` on Windows).
- `scripts/cross-check.sh x86_64-unknown-linux-gnu aarch64-unknown-linux-gnu x86_64-pc-windows-msvc
  x86_64-pc-windows-gnu` (cargo check of the workspace for each target, without its C toolchain): all four ok, 0
  warnings. Not run on those systems (no Linux or Windows machine in this stream; CI builds and tests them).

## Tests

- Full suite `cargo test --release --workspace --no-fail-fast` (final code; the table cache on, default directory):
  126 test binaries, **1086 passed, 0 failed, 12 ignored** (W31's 1079 / 0 / 12 + the 7 new tests below).
- New tests: `arena::tests::node_lists_and_boxes_own_their_values` (arena and heap lists, truncate, into_vec, spill to
  a second chunk, values outliving the arena handle, an unfinished list dropping what it holds),
  `a_built_tree_is_one_arena_in_depth_first_order` (now also: the metadata is one chunk, depth-first, ids 0, 1, 2, ...
  for every build option and after expansion), `estimate::tests::count_matches_the_built_tree` /
  `isomorphic_count_matches_the_built_tree` (`meta_bytes` exact), `native::mapped::tests::*` (built once then mapped
  with the same bits; stale key, length, flipped bit, truncation, format, byte order and garbage all rebuilt; no
  temporary file left; a cache that cannot be written falls back to the heap; keys stable),
  `preflop3::tests::mapped_tables_are_bit_identical` (both modes), `fgs::tests::cached_triple_table_is_bit_identical`.
- Golden UPI test (`crates/theta-upi/tests/golden.rs`): byte-identical (passes unchanged).
- theta-check (`cargo run --release -p theta-check --bin theta-check`, `theta_check.txt`): all six spots PASS
  (river_polar, river_srp, turn_srp, flop_srp20, flop_twotone, flop_mono); the three W31 recorded print the same
  numbers to the last digit as `results/layout_2026-12-15/theta_check.txt` (only the times differ).
- `scripts/check-docs.sh target-w33/release/theta`: docs cover every operation and command.
- GPU (`--features gpu`): theta-postflop lib 162 passed, 1 ignored (with `gpu::tests::shared_arenas_match_copies_bit_for_bit`);
  theta-api `tests/gpu.rs` 5 passed.
- Old files: `oldfiles.sh` (raw/oldfiles.txt): a `.theta` and a `.cfr` written by the base build, opened by base
  and by new (`postflop_load`, `postflop_node` with every hand on `r:0:c:b50`): identical outputs, number for number.
  `a_loaded_game_keeps_its_arena_and_bits` and theta-upi's dump / load tests pass.
- Preflop bit-identity: `fgs_batch`, `icm_matches_classic_bit_for_bit`, the `THETA_COMPAT=hrc` fixtures
  (`nash_fixtures`, `review_fixtures`, `fixed_review`, `mc_fixtures`) pass in the full suite, which runs with the
  table cache on (default directory), i.e. on mapped tables; the pre-perf checksums (`fgs_bench`) are unchanged
  (above).

## Reproduce

    CARGO_TARGET_DIR=target-w33 cargo build --release -p theta-postflop -p theta-api -p theta-core -p theta-cli \
        --example pf_perf --example pf_mem --example bench_iso --example pf_perf_play --example fgs_bench --bin theta
    # copy the binaries of base (6a88692) and of this branch into BASE_BIN and NEW_BIN, then:
    results/memory2_2026-12-15/run.sh BASE_BIN NEW_BIN small     # turn, river, save, Play, 4 at once, tree build, estimate
    results/memory2_2026-12-15/run.sh BASE_BIN NEW_BIN k72r
    results/memory2_2026-12-15/run.sh BASE_BIN NEW_BIN report
    results/memory2_2026-12-15/run.sh BASE_BIN NEW_BIN preflop   # preflop.sh: tables load, 4 x FGS, 4 x nash6
    results/memory2_2026-12-15/oldfiles.sh BASE_BIN NEW_BIN
    snake results/memory2_2026-12-15/summary.py base w33
    snake results/memory2_2026-12-15/preflop_summary.py
    snake results/memory2_2026-12-15/compare.py raw/base_k72r.fingerprint raw/w33_k72r.fingerprint 1000
    NEW_BIN/pf_mem flop_srp20

Cases and settings of the postflop benchmarks are W29's / W31's (`results/layout_2026-12-15/README.md`): k72r =
theta-check flop_srp20 (Kh7d2c, BB defend vs BTN open, pot 1000, stack 3500, bets 33/75 % + all-in every street,
raises all-in only, cap 2, isomorphic, f32, DCFR, to 0.3 % pot); turn / river = turn_srp / river_srp; report =
`postflop_report` on the 13 "quick" flops, 100bb SRP (pot 6, stack 97), report defaults; save = `.theta` save + load
of turn_srp after 100 iterations; play_turn / play_river = Play's exact street re-solve (100bb, blinds 100/200, BTN
2.5bb open, BB call, checked to the street). Preflop cases: `preflop.sh` header (pre_perf's ft9 table and nash6).
