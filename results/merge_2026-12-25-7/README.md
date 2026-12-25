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
