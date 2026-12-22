# GTOpen improvements, second batch (2026-12-16, slot e, branch theta-gtopen-batch)

GTOpen (github.com/MatthewPDingle/GTOpen, Apache-2.0) at 59cee542f (v1.44.3), read-only in `vendor/GTOpen`, and its
PRs and issues #216-#230. The owner approved the batch on 2026-12-16. Policy (CLAUDE.md, `NOTICE`): GTOpen's ideas are re-implemented
in theta's own design and credited; code is copied only where it fits theta's layout cleanly and a rewrite would
merely duplicate it. **Nothing was copied in this batch** (each section says why), so the paper's credit line stays
"ideas, not code, from GTOpen".

Timings: M3 Pro (11 cores), release builds, under the shared benchmark lock but on a machine other agents kept busy
(load average 9-16 during the runs, stated per table).

## 1. WHY about 5x faster on flops and turns, the same bits (#229)

**GTOpen** split the gain per hand of the acting player instead of one EV walk per piece of the other range: up to
32 hands of the actor walked against every opponent hand at once (`traverse_reply_against`), a hand with a fixed
best reply carried down its one line; 179 s -> 3.3 s on a wide flop, answers within 2e-7 bb.

**theta before** (`crates/theta-postflop/src/why.rs`): per piece of the opponent's range (one combo, or its suit
orbit on an isomorphic tree), one `br_walk` of the base action's subtree and one per reply to the target, each walk
carrying a full-length opponent reach vector that is zero outside the piece; the pieces in parallel.

**theta now** (`crates/theta-postflop/src/why_walk.rs`, re-implemented in theta's walk, not copied): one walk for 16
pieces at once. Each column of the walk is a piece and carries only its few hands and their reach, so the tree,
both average strategies, the chance nodes' twin / mirror bookkeeping and the parallel splits are read once per 16
pieces, and nothing is spent on the opponent's other hands. A one-combo piece's showdown takes four values (win /
lose / tie / blocked, each the same f64 expression as the sweep's) placed by a binary search in the strength order;
its fold two. GTOpen's other half (a best reply carried down one line) does not apply: theta's split uses the
average strategy after each action on both sides (the EVs the grid shows), which mixes.

**Same answers, to the bit.** Per column the arithmetic is `br_walk`'s in the same order (f32 values, `o += c * s` at
the traverser's decisions, copy + add in child order at the opponent's, `chance_sum`'s f64 sums with the same twins
and mirrors, terminal values from f64 sums of the piece's reach). For a one-combo piece those sums hold one f32
number, so they are exact; for a suit orbit (2-6 combos) the f64 sum of a few f32 numbers is exact in practice. Checked:

- test `why_walk_matches_the_piece_walks`: every gain, part and "who" number bit-identical to the piece-by-piece
  reference (`Game::why_by_pieces`, kept for the test and the bench) on a river, a reduced turn tree and an
  isomorphic flop (suit orbits, mirrored runouts), at both decisions;
- `examples/why_bench.rs` (both methods on the same solved game, every number compared): 0 numbers differing on all
  spots below;
- golden cases `postflop_exploit_trust_why` and `postflop_report` (WHY on a river and per flop) unchanged.

**Measured** (`why_timing.txt`; `why_bench SPOT ITERS both`, AcJd6s / Kh7d2c5s / Kh7d2c5s9h, BB defend 432 combos
vs BTN open 333, pot 1000, stack 3500, isomorphic build; seconds for one `Game::why`, best of 1-5; load 9-16):

| spot | decision | hands / pieces | before (piece walks) | after (batched) | speed-up |
|---|---|---|---|---|---|
| flop AcJd6s, 75 % + all-in, 100 it. | OOP root | 417 / 309 | 16.88 s | 3.51 s | 4.8x |
| same | IP after check | 309 / 417 | 14.28 s | 2.73 s | 5.2x |
| turn Kh7d2c5s, 33/75 % + all-in, 200 it. | OOP root | 419 / 325 | 0.304 s | 0.064 s | 4.8x |
| same | IP after check | 325 / 419 | 0.170 s | 0.035 s | 4.9x |
| river Kh7d2c5s9h, 300 it. | OOP root | 391 / 313 | 3.2 ms | 2.8 ms | 1.1x |
| same | IP after check | 313 / 391 | 2.7 ms | 2.4 ms | 1.1x |

The first version of the batched walk (showdown values chosen per hand with comparisons) took 4.06 / 3.10 s on the
flop; the strength-order placement made it 3.42 / 2.65 s (same run, before the reference). Batch sizes 4-64 timed the
same within the noise of the loaded machine; 16 kept. The river is too small to gain (a few milliseconds either way).
Where the time is now: the per-column work at every node (hero values times strategies, chance sums), which is
`pieces x hands` per node in either design; terminals no longer dominate.

## 2. Leaf net: subnormal weights flushed at load; no dead units to free (#227)

**GTOpen** found nine in ten weights of its shipped nets around 1e-40 (subnormal, left by weight decay on unused
units of ~1,200-unit layers), multiplied on a slow path by x86 processors; at load it sets weights below the smallest
normal f32 to 0 and removes hidden units nothing reads or that are always 0. A refresh went from 16.5 s to 0.11 s.

**theta** (`crates/theta-preflop/src/realize/leafnet.rs`): 5 nets of 31-48-48-1 (19,685 weights and biases), trained
with light weight decay (1e-5). Measured on the shipped file (test `shipped_net_has_no_dead_weight`): **56 subnormal
weights (0.3 %), no dead hidden unit** (every unit fed and read). So there is nothing to remove and no memory to free
(the net is 80 KB; peak RSS of a leaf-net solve 581 vs 586 MB, run-to-run noise). theta now does GTOpen's first step
(re-implemented, `LeafNet::flush_subnormals` at load; the file is unchanged): the outputs are the same to the bit
(test `flushing_subnormals_keeps_every_output`: all 169 rows of 400 made-up spots). On this Mac it changes no time
(arm64 multiplies subnormals at full speed); on x86 it removes 56 slow multiplies per row, unmeasured here.

## 3. Leaf-net refresh 10x faster, the same answers; multi-player "on a card" does not apply (#228)

**GTOpen**: (a) its CUDA static-table writer launched one block per reach table instead of eight; (b) heads-up
terminals sum every hero class over the opponent's classes at once (loops swapped so the 169 sums run side by side,
same additions in the same order, AVX2); (c) timers for each step of a leaf refresh.

**Mapping onto theta.** (a) theta's preflop engines have no GPU path (Metal is postflop only), so there is no table
writer to change. (b) theta's heads-up preflop terminals are in the Monte Carlo / Nash summation code (another
stream's, not touched); the same trick fits the leaf net's own forward pass, which is where theta's refresh time was.
(c) The refresh's progress line now says where its time goes: `realization round N: K heads-up ends valued by the
leaf net (ranges X s, net Y s on T threads)` (stderr only; API output unchanged).

**Where the time went** (`refresh_args.json`: Octopi's 8-max 20bb tree script, ante 0.125bb each, on top, ChipEV,
leaf net, 2 rounds of 2M deals; 381 heads-up ends per round): reading the ranges of the ends 0.1 s; the net 3.3 s,
one end after the other, ~8.7 ms per end (2 x 169 rows x 5 nets, each row its own allocation and one sequential sum
per unit).

**theta now** (re-implemented): the ends valued in parallel on the realization threads; the rows 8 at a time
(`Mlp::forward_rows`: per row the same operations in the same order, so the same bits, the 8 sums side by side so
they vectorise); the classes' combo shares and strengths computed once instead of per end.

| refresh of 381 ends (tables time per round) | before | after |
|---|---|---|
| `threads: 1` (deterministic run, seed 7, 400k deals) | 3.9 s (net 3.3 s) | 1.45 s (net 1.3 s) |
| `threads: 4`, 2M deals | 3.9 s | 0.4 s (ranges 0.1 s, net 0.3 s) |

**Same answers**: the deterministic run (`threads: 1`, seed 7) gives the same JSON before and after except timing
text (every EV, strategy and realization table); tests `batched_rows_predict_the_same_bits` (300 spots' rows,
batched vs one row) and the leaf-net tests. Load average 15-21 during these runs.

## 4. A leaf net for ICM spots (#224; README to-do "a value net for ICM spots")

**GTOpen** (#224) lets its chip-trained Leafnet price tournament games: the net's correction to a hand's share of
the pot, in chips, goes through GTOpen's ICM conversion with its stack-off rule (0.4); on 24 pots (8 flops each) the
whole-range error fell from 2.7 to 1.5 % of the pot against exact ICM flop solves.

**theta before**: `postflop: leafnet` already ran under ICM, applying the chip net's share of the pot as a share of
the pot's prize-money swing (`mc::realization`), i.e. as if ICM changed nothing after the flop.

**theta now** (re-implemented in theta's design, not copied: GTOpen keeps a chip net and corrects it; theta trains a
net on ICM solves): the **ICM leaf net**, opt-in `postflop: {"type": "leafnet", "icm": true}` with plain ICM payouts
(refused otherwise). Design in docs/reference/leafnet.md, "The ICM net":
- target: per player and class, postflop minus check-down prize money over what the pot is worth to that player,
  from exact ICM flop solves (`theta_postflop::realize::solve_flop_evs_icm`, `Game::set_icm` on both trees);
- inputs: the chip net's 31 plus two ICM features (`leafnet::icm_features`: for each player, the log of what winning
  the stacks behind adds over what losing them costs; 0 in chips);
- pipeline: `leafnet_data` with `LEAFNET_ICM=1` (final tables, bubbles, satellites, winner-take-all; 3-9 players;
  covers up to 3x; others' stacks around 8-60bb), `leafnet_train` (trains the 33-input net when ICM lines are present,
  chip spots alongside with features 0; reports held-out ICM spots against the chip net), `leafnet_icm_eval`
  (accuracy against exact ICM solves on 8 flops per spot), all in `crates/theta-api/examples/` and
  `crates/theta-preflop/examples/`;
- in a solve: each end's features from its stacks and payouts (`realize::end_icm_features`), the net's shares put
  into the Monte Carlo solver's units (`s_i / s_0`); shipped as `crates/theta-preflop/data/leafnet_icm.tdat` (83 KB);
- golden case `nash_leafnet_icm` (3-handed ICM, general tree, BB ante 1bb posted first; and the refusal under chip EV);
  the operation schemas gain the `icm` property (CLI golden `ops_json`, docs/operations.md re-recorded for that
  addition only).

**Small first model**: 100 ICM spots (`leafnet_icm/data_icm.jsonl`: 42 bubble, 31 final table, 20 satellite, 7
winner-take-all; one flop each, 2 % pot / 60 iterations) plus the chip net's 204 spots; 5 nets x 48 hidden, 40 epochs
(`leafnet_train` reports: held-out single-flop ICM rows, RMS share of the pot: **ICM net 0.202, chip net 0.249,
check-down 0.264**; 10 held-out ICM spots).

**Accuracy against exact ICM solves** (`leafnet_icm/truth_icm.jsonl`, `leafnet_icm_eval TRUTH 9 8 leafnet_icm.tdat`:
9 test spots drawn as the training data but from other spot numbers (9,000,000 on), each solved with ICM on 8 flops;
% of the pot's prize-money swing; per spot and player):

| | check-down (0) | chip net (theta's values under ICM before) | **ICM net** |
|---|---|---|---|
| whole range, RMS over spots and players | 16.2 | 16.6 | **5.9** |
| single class, mean absolute | 15.4 | 14.6 | **6.2** |
| bubble (8 spot-players), whole range RMS | 13.5 | 14.7 | 7.7 |
| final table (2) | 11.6 | 11.9 | 3.4 |
| satellite (6) | 22.3 | 22.0 | 4.5 |
| winner-take-all (2) | 1.7 | 1.1 | 0.2 |

Under ICM both players lose value by playing the flop out rather than checking it down (risk costs prize money), most
in satellites; the chip net does not see that and is no better than the check-down there. The test set is small (9
spots; GTOpen used 24); the numbers are a first check, not a final validation, and the net is opt-in and
experimental. The preflop effect against reference charts is not measured yet.

**A full training run**: one ICM training spot took 37 s on average (median 31 s) on 4 threads of the loaded machine,
about 2.3 thread-minutes; on the whole machine (11 threads, ~3 workers) about 80 spots an hour, so 5,000 spots ~ 2.6
days and 20,000 (GTOpen-sized pools are larger still) ~ 10 days; training itself is quick (40 s for 280 spots on 3
threads; ~15 min for 5,000). A test spot (8 exact ICM flops) took 6.8 minutes on 3 threads, so 24 test spots ~ 3 h.
Started here: 100 training spots (about 1 h) and 9 test spots (while the other items ran).

## 5. My Hands checks tournament hands under ICM (#216, a GTOpen issue)

**GTOpen** (#216, an open issue): My Hands marks every tournament hand "a tournament hand" and skips it; the user asks
that tournament hands be checked against an ICM game, and whether the losses use the payouts.

**theta before** (`crates/theta-study/src/myhands.rs`, moved there in refactor phase 4): tournament hands were already
read; with `payouts` the preflop push / call decisions were graded under ICM (losses in prize units), but the
postflop decisions were solved and graded in chip EV.

**theta now** (re-implemented): with `payouts` (two prizes or more) the postflop decisions are graded under ICM too:
`postflop_icm`, **on by default whenever payouts are given (our decision, 2026-12-16)**; `postflop_icm: false`
switches back to chip EV; `true` without payouts is refused. Each heads-up flop is solved through `postflop_solve`
with `equity: {"model": "icm", "payouts"}` and `table: {"stacks": [OOP, IP chips behind], "other_stacks":
[everyone else's stack less antes and blinds]}` (own handle names, so other calls' `pfN` numbering is untouched), so
the hero's action EVs are prize money. Each postflop decision then has `units: "prizes"`, `loss` and `ev_loss` in
prize units, `prizes_per_bb` (what a big blind of this pot is worth: the solve's `pot_value / pot` per chip) and
`loss_bb` in those big blinds, so totals and leaks stay in bb. The "small mistake" bar of the grading (half a big
blind) is scaled the same way. App (My hands page): a "Postflop under ICM (with payouts)" box, checked by default;
unchecked sends `postflop_icm: false`.

**Checked**:
- the chip path is unchanged when ICM is off or there are no payouts (the prize rate is exactly 1 there): golden
  `my_hands_icm` step 2 (payouts, `postflop_icm: false`) is identical, JSON and text, to the old `my_hands` step 0
  (payouts, chip EV postflop); `my_hands` steps 1-2 (no payouts) are unchanged;
- golden `my_hands_icm` (the fixture's tournament hands, 6-max, payouts 50/30/20): a flop c-bet graded in prizes
  (check 14.615, bet 50 % 14.885, all-in 13.803 prize units; 0.340 prizes per big blind), then off, then the refusal;
- **re-recorded because of the new default** (a case with payouts and no explicit setting): `my_hands` step 0 only;
  it now equals `my_hands_icm` step 1. No other case calls `my_hands` with payouts (`hand_history_import_review`
  unchanged). The operation schema's `postflop_icm` text (CLI golden `ops_json`, docs/operations.md) re-recorded for
  that property only. GUI coverage (`results/gui_merge_2026-12-16/coverage.mjs`): 0 operations or argument keys
  without a golden case.
- No hot path changed, so no A/B timing. Docs: docs/USAGE.md, My hands.

## 6. GPU runtime layer for Linux and Windows: CUDA and HIP (#220)

**GTOpen** (#220, a contributor's PR, closed without merging): `gpu_rt`, one runtime over CUDA (`cudarc`) and AMD HIP
+ hipRTC (loaded with `libloading`), about 3,300 lines mirroring the `cudarc` API GTOpen's CUDA solver is written
against (contexts, streams, graphs, views), and a HIP smoke example.

**theta now**: `crates/theta-postflop/src/gpu_rt.rs`, feature `gpu-rt` (off by default; one optional dependency,
`libloading`, already in the lock file). Both vendors' driver and run-time compiler libraries are loaded when a device
is opened, through one table of function pointers (the two APIs have the same shape: `cuModuleLoadData` /
`hipModuleLoadData`, `nvrtcCompileProgram` / `hiprtcCompileProgram`, ...): open the first device (CUDA's primary
context, or `hipSetDevice`), compile kernel source written once in the CUDA dialect (hipRTC compiles it too; a
`THETA_GPU_CUDA` / `THETA_GPU_HIP` define for differences), device buffers (freed on drop), launches, synchronise.
`THETA_GPU_BACKEND` picks the vendor; `THETA_CUDA_LIB` and friends name libraries. Docs: docs/PLATFORMS.md "GPU runtime
for Linux and Windows"; README to-do updated. Metal stays the macOS path, untouched.

**Re-implemented, not copied** (the policy's exception was considered here first): GTOpen's layer exists to let its
existing `cudarc` CUDA code also run on HIP, so most of it mirrors `cudarc` types theta does not use; theta's GPU code
is Metal and has no CUDA side yet. The part theta needs (load, compile, buffers, launch) is under 600 lines with its tests, in
theta's style. The PR is also unmerged contributor code, a weaker footing for copying.

**Checked** (this Mac has no CUDA or ROCm, so **untested on real hardware**):

- compiles for `x86_64-unknown-linux-gnu`, `aarch64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`
  (`cargo check -p theta-postflop --features gpu-rt --tests --target ...` with `scripts/cross-check.sh`'s stub C
  compiler) and on macOS;
- unit tests without a GPU (6 pass): backend names, library names per platform, the two symbol tables' shape, kernel
  source defines, argument bytes, and opening without a driver (an error naming every library tried, no panic);
- `smoke_kernels_match_the_cpu` (an axpy, bit for bit, and a per-block f64 sum within 1e-9) runs wherever a driver
  is found and skips here; `THETA_GPU_TEST=1` turns the skip into a failure for a GPU machine.

Not done: the DCFR kernels on this layer (the next step, on a machine with such a GPU, shipping only where faster).

## 7. Learning on a rotating share of the multiway samples: does not apply (#230, open PR)

**GTOpen** prices pots of three or more players on 1,024 fixed sample deals held on the GPU; the PR (a test switch,
not used by its app) lets a learning pass price them on a rotating window of those deals (whole batches, a different
window per seat and round, every accuracy check still on all 1,024), measured 3.7x cheaper rounds at the same distance
from a long reference solve.

**theta**: no experiment, because theta's preflop learners have no fixed sample set to rotate:
- the enumerated engine prices heads-up and three-way pots from exact class tables (HRC's two-way equities and the
  3-way table `3wh.tdat`, `crates/theta-preflop/src/preflop3.rs`), so a learning pass reads exact values, at no
  sampling cost that a window could cut;
- the Monte Carlo engine draws fresh deals every iteration (outcome sampling): each update already sees a new random
  deal, which is the rotation's point taken to its limit, and its accuracy is controlled by the number of deals;
- theta has no preflop GPU learner (Metal is postflop only), which is where the PR's cost and its graph-preserving
  table swap live.
If theta ever prices multiway pots on a fixed sample set (a GPU preflop path), the idea and the PR's measurement are
the place to start.

## 8. A solve's progress freezing just after it starts: theta does not have the bug (#218, open PR)

**GTOpen**: its pages polled one global `/status` with `setInterval` and no guard; a reply sent before a new solve
started could arrive after it and, describing the old session, stop the new run's poller (progress frozen, or "done"
at once). The fix: a generation per poller, a `setTimeout` chain with one read in flight.

**theta** (`crates/theta-server/web/app/js`), checked:
- every long calculation is a server job or a live session with its **own id** (`runJob` in `ui.js`, `waitIdle` /
  `liveRun` in `solve.js` and `handkit.js`), so a reply can only describe the run it was asked about;
- every poller is a sequential loop (`await status; await sleep`), never `setInterval`: at most one read in flight,
  so replies cannot arrive out of order;
- a live session is marked running **before** the request that starts it returns (`live::apply` sets
  `State::Running` under the session's lock; `create` starts in `Building`), so no read sent after the start can
  see the idle state from before;
- the two `setInterval` timers left are not run pollers: the memory label (`main.js`, display only) and the flop
  report queue (`report.js`, guarded by a `busy` flag; a late reply shows the queue one second stale and the next
  tick corrects it; it never stops a run's polling).
No change.
