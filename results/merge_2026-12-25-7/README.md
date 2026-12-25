# Merge 7 of the series, 2026-12-25

On merge 5 (`../merge_2026-12-25-5`). Linux x86-64, 4 cores shared with other work, `fast-test` profile, CPU only.

## Written before the first merge

What comes in: the preflop fold bias (`theta-preflop-fold-bias`: a fold and a call are weighed by the same folders; the owner approved it after seeing its table) and
the suit check (`theta-suit-check`: a measuring walk compares suit twins and walks a left-out card on its own where they differ). Then what their reviews found, (a) to (g) below.

### What meets without a git conflict

| Pair | What could be wrong without an error | What notices |
|---|---|---|
| fold bias, errors with a code (merge 5) | `set_bunching` moved to `nash/folded.rs`; its GPU refusal there is the old bare text: the app shows no sentence. Git shows a conflict in `nash.rs`, but not what to carry over | read; the text is the same, only the code is lost, no test |
| fold bias, a nodelock read without an iteration | the tilts are new, the showdowns' tables old: EVs of two strategies in one answer (a) | a new test; `a_lock_moves_the_tilt` compared the tilts only and could not |
| fold bias, `best_response` after a nodelock in one list of steps | the same, in the middle of the list | a new test |
| fold bias, live sessions, player models, trust the read | they end in `run_nash` or in an iteration, or not: every caller of `lock`, `set_strategy`, `lock_strategy` read | read |
| fold bias, range plots | right, but each class set refreshes every tilt below (b) | a count of refreshes |
| fold bias, HRC mode / bunching off / two players | the refresh must do nothing there | `heads_up_is_unchanged`, `off_again_is_plain`, `nash_fixtures`; a new test compares bits |
| fold bias, postflop spots taken from a preflop solution (bunching is on by default there since merge 4) | the folders' ranges and the two live ranges move, so do postflop goldens that start from an enumerated solve | every golden suite; each that moves is traced |
| suit check, `node_values.rs` (merge 4 moved `node_hand_values` out of `solver.rs` and split it in chips and payoff units) | git offers the old function back; the new one keeps `br_walk` with a bare flag. It would not compile: not silent | the compiler |
| suit check, `why_walk.rs` with marginal bunching (merge 4) | the batched walk copies twins and does not ask | not covered: named in USAGE (g), as in the branch |
| suit check, `node_equity` (merge 4) | nothing: it deals every runout itself, no card is left out | read |
| suit check, marginal bunching by default | `verify_twins` compares the weights of twin boards bit for bit; weights that differ in a last bit would refuse every reduced spot with bunching | `twins_check bits` (marginal, separable, exact), `bunching_default_fixed`, golden `my_hands` |
| suit check, `restore_bunching` (merge 4: a save's weights) and "no hands can be dealt" (merge 5) | the check must run after `any_deal`, for `restore_bunching` too, and an error must leave the game as it was | `no_deal.rs`; the branch's flipped-bit test |
| suit check, t^4 on flops | a new kernel that forgets the tie would now be measured rightly, more slowly: `left_out_walks` counts | the branch's tests with t^4 (new) |
| suit check, saved predictions (`pred`, `acc`) | `install` has two lists over the decisions, git conflicts (d) | `save.rs` tests |
| suit check, compact_avg | `copy_framed` gave left-out turn cards no sums on a flop: fixed on the branch, and merge 5 sets the averages of a tree expanded in mid-solve | `compact_sums_survive_isomorphic_expansion` |
| suit check, dead-card rivers with bunching | built one by one before the weights go in, then checked | the branch's tests |

### Written twice

- The bunched tables' folders and the tilts' folders (two walks; `the_tilt_knows_the_tables_folders`).
- Normalising a strategy: `solver::normalise` (times 1/t) and `fast::average_into`, `simd`, `multiway`, `save`, `warm` (divide). Only the first can turn a tiny sum into infinity (f).
- Rounding into 16 bits outside an iteration: `store_numbers` ties equal twins again, the branch without sums beside it did not (e).
- `1 / scale` of the 8-bit rows: `fp8.rs` three times and the GPU kernels; read for (f).

### Goldens expected to move

`ops_json` and `operations.md` (the `bunching` description). The seven theta-api and two theta-cli goldens of the fold bias branch come recorded; `study_modes` was also moved by merge 5, so it is
recorded again if the two do not add up. Everything else is traced before it is recorded. Bits of postflop solves: none (`twins_check bits` against merge 5).

### Written before merge 6 came in (`theta-merge-20261225-gpu` fc11f750b)

| Pair | What could be wrong without an error | What notices |
|---|---|---|
| suit check, a GPU's rows read back into a reduced game | the kernels tie twins by their own orbit table; one that left them a bit apart would now be measured rightly but at up to a full tree's cost on every check, and nobody would see it | `left_out_walks` is 0 after a CubeCL solve of a reduced tree (new assertion; the same on Metal, owed) |
| suit check, payoffs counted from losing the pot (also on the GPU) | nothing: the f32 walks take the payoffs of the game, the f64 walks chips, as before; merge 6 does not touch `solver.rs` or `save.rs` | read; `twins_check bits` |
| suit check, 3-way tournament payoffs and bunching on the GPU | the final figure is the CPU's 3-way walk, which copies twins and does not ask | not covered: USAGE names 3-way solves (g) |
| `normalise` (f) | the kernels regret-match on the device, where a subnormal sum can be flushed to 0 (a uniform row); the CPU's walks divide. Older than both branches | the agreement tests of each kernel |
| fold bias, FGS on the GPU | none: FGS values the hands to come with ranges and tables of its own; the tilts weigh decisions of this hand. The refresh without an iteration (a) asks the device nothing | `fgs_batch`, `nash_fgs_depth1`, the FGS kernels' reference tests |
| fold bias, `device: gpu` with bunching | `set_bunching` moved to `folded.rs`: its refusal of the GPU has to be the one with a code | read |
| a save checked before the solve (h), FGS on the GPU | the check comes after the tree is built, so after FGS's work: a wrong folder is said late, nothing is lost | read |
| texts of `device`, of `bunching` | `ops_json` from both sides | recorded again; only those texts |

## Metal's 16-bit rows (found on the Mac on 2026-12-25)

`subtree_matches_the_cpu_kernel_with_marginal_bunching`: "two-tone turn 16bit, weights moved by 0: suit twins parted", 546 left-out cards walked on
their own by the check against 0 on the CPU. Bunching has no part in it.

**Cause.** A reduced tree reads a left-out card through its suit twin, so twins must play alike. The kernels tie the twins' *values*, and
`encode16` then rounds each hand's strategy sum at random by its own place in the row: twins get codes one apart. Regrets are rounded to
nearest by default and stay equal, so nothing grows. The CPU ties the *codes* after each iteration.

**Why CubeCL passed.** Not by luck and not by a tie: it wrote every 16-bit tree out in full before it solved. With that line taken out,
software Vulkan fails like the Mac, on every reduced board of the list and with bunching or without (left-out cards walked by one check at iteration
17: Kh9h5d2d 364, KsKd5h 6,144, Qh7h5h 15,652).

**The fix.** That line is now in `subtree_plan::prepare_full`, which every subtree kernel goes through: a 16-bit tree is written out in full, on Metal too.

| Considered | Why (not) |
|---|---|
| written out in full, in the one shared place (chosen) | what CubeCL did and what `postflop_solve` builds for any 16-bit GPU solve, so no solve of the program, the API or the app changes in speed, memory or bits; no line of a shader changes |
| the first twin's code copied after the encoder (the CPU's bits, rivers skipped) | right, and the way to keep such trees reduced. It adds a barrier and a pass over device memory to each flop and turn decision, for trees no caller builds, and nothing but a Mac can run it. Decided by the owner on 2026-12-25 as the next step, in both kernels, on a branch of its own after this merge; until then the line above is a stop-gap (the list of what changes together is at `prepare_full`) |
| the dither of the orbit's first hand | the CPU's bits only while the stored codes are equal already; a game that comes in with parted rows stays parted |
| a tie on the host in `write_back_keeping` | the device goes on from its own parted rows between checks: what is measured is not what goes on |

**The cost** falls on whoever hands Metal a *reduced* 16-bit game themselves (theta-check with `THETA_CHECK_GPU=1`, `gpu_bench` with `ISO=1` and storage 16,
tests): the full tree's memory and time.

**Who gets 16-bit rows onto a GPU.** The program starts a heads-up solve on a kernel in two places. `device::start` (theta-study) takes a spot whose
`device.gpu` only `choose_device` sets, inside `build_and_solve`, which in the same call turns the reduced build off for 16 bits
(`gpu_solves_reduced`) before it builds. `realize::flop_gpu_start` (preflop hands with solved flops, live sessions' among them) builds f32.

| Way in | Tree in 16 bits on the GPU |
|---|---|
| `postflop_solve` with `gpu`, `gpu_only`, `auto`; reports, patterns, automatic sizes, My Hands, packs, `theta tune` | `build_and_solve`: full since the day 16 bits ran on Metal |
| `both` | refused in 16 bits; the CPU, with the reason |
| a `.theta` opened | `build_and_solve` too: full, or refused where the file holds the reduced tree (`save::install`) |
| a `.cfr` opened | f32, on the CPU |
| solved again after a nodelock, a player model, a ladder | 16 bits take no nodelock; an undo goes on with the tree the spot has |
| Play, theta-pio | no GPU |
| 3-way | its own kernels: f32 on the device |

The estimate and `auto`'s memory check count the full tree for 16 bits (`sixteen_gpu`), as before; the bounds check runs on the plan of the tree that is
solved. `a_16_bit_gpu_solve_is_built_and_counted_in_full` (theta-study, needs a GPU) starts the kernel on a two-tone and a paired flop and a turn and finds the tree
as it was built. What a direct caller loses, bytes of rows: Kh9h5d 8.2 to 15.8 MB, KsKd5h 7.0 to 13.1 MB (narrow ranges), so about 1.9 times, and time with it
(not measured).

**Open, older than this merge (on main too).** A 16-bit `.theta` that was solved on the CPU (a reduced tree) does not open where its settings lead to the GPU, `device: gpu` on a
machine that had none, or `auto` with a tuning file made later: the full tree is built for it and `save::install` says "the file was saved from a game with the
other isomorphism setting". Tried on software Vulkan on 2026-12-25. By reading, exact bunching has it too.

**On main** since 2026-12-21 (Metal's 16-bit rows). No answer of the program is touched, for the reason above. Before the suit check of this merge a direct
caller's reported gain was read through twins that differed by a step of 1/65535 of the row's largest sum.

**The other kernels**, read for the same gap: the flat walk (CubeCL) uses the same `encode16` on the same full trees; breadth-first Metal and the CPU+GPU split
refuse 16 bits, so a split run has no 16-bit rows of the CPU's to cover; the 3-way kernels solve in f32, tie on the device, and write back through the CPU's
`update`, which ties the codes after its encoder (the 3-way check copies twins and does not ask, see above).
Left as it is: a *full* tree solved on a GPU and then read with `set_fast_isomorphism(true)` (only `THETA_CHECK_FULL=1` does that): its twins are a rounding apart, its
checks walk the cards on their own.

**Tests.** `bunching_spots::sixteen_bit_twins_stay_alike` puts every spot of the list in 16 bits, with and without bunching, from the first iteration, over
several runs and after CPU iterations, and lists all failures. It runs on Metal, CubeCL on Metal, CUDA and software Vulkan; on the CPU a kernel that does not tie is imitated and
must be caught on all three reduced boards. `a_16_bit_tree_is_written_out_for_every_kernel` needs no GPU. On a full tree the count of left-out cards is 0 by itself: what
the kernel tests hold is that no kernel solves a reduced 16-bit tree without tying it.
