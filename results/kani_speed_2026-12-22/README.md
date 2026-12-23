# Kani proofs, faster on CI (2026-12-22)

The unsafe gate's Kani proofs (theta-postflop's arena.rs and sweep.rs; results/unsafe_gate_2026-12-17) took 27
minutes of wall time on CI, most of it one job proving the nine scan harnesses one after another. They now take
**under 5 minutes**, every harness proving the same properties as before, and a pull request or a merge to main
runs only the harnesses whose covered code changed (often none).

Settings: Kani 0.68.0 (CBMC 6.11.0, its bundled CaDiCaL 3.0.0, Kissat and MiniSat), GitHub's free `ubuntu-24.04`
runner for a public repository (4 CPUs, 16 GB), the public mirror's Actions (`kani/**` test branches, pushed with
`scripts/ci-branch.sh REF --prefix kani` or, for experiments, a commit of theta/'s tree on the mirror's split).

## Result

| | Before (runs 51187233293, 51198656821) | After (runs 51220343774, 51221663838) |
|---|---|---|
| Harnesses | 25 | 58 (the slow ones split; together the same properties) |
| Wall time, push to last job done | 27 min 06 s, 27 min 55 s | 5 min 24 s, **4 min 47 s** |
| Jobs | 5 fixed groups | 1 plan job (13 s) + 4-5 prover jobs, balanced by measured time |
| Longest job | 27 min (sweep-scans, 9 harnesses in a row) | 4 min 28 s |
| Longest harness | 7.6 min (`sweep_scans_stay_in_bounds_3v3`, 456-469 s) | 1.9 min (`..._3v3_246_seat1`, 113 s with 3 others beside it) |
| Sum of harness times | 1925 s, 1992 s (each with its own build) | 2221 s of proof, four at a time per runner (one build per job, 24 s) |
| A change that touches no covered code | every harness (if it ran at all) | nothing to prove: the plan job only |

Wall time is from the push to the run's end, so it includes GitHub's queue: run 51208805003 (the first after-run,
two provers per job) waited 3 minutes for its plan job and 5 for one prover job while other runs held the account's
runners, and took 15.5 minutes; the two runs in the table did not wait.

## What changed, and what each step gave

### 1. Run only what changed

`safety/kani_harnesses.toml` lists every harness with the code it covers, by item (a function, impl, struct, module;
a trait impl counts as its type) or whole file, and its time on CI. `scripts/kani_plan.py` maps a diff to items:
each changed line, old side and new, goes to the innermost item around it (attributes included; comments, doc
comments and blank lines ignored; a line outside every item stands for the whole file), and a harness runs when a
changed item is one it covers, is inside one, or encloses one. `FILE::ITEM#contract` covers only an item's attributes
and signature: the scan harnesses use `add` and `minus_cards` through their proved contracts, so a change to those
bodies runs the two contract proofs and not the 39 scans. A change to the Kani setup itself (the manifest,
kani_plan.py, unsafe-checks.sh, kani.yml), the workspace or crate manifests, Cargo.lock or theta-postflop's lib.rs
runs everything.

Checked on this branch (`kani_plan.py list --base HEAD` after each edit):

| Edit | Harnesses run |
|---|---|
| `add`'s body | `sweep_add_stays_in_bounds` (1) |
| `add`'s contract attributes | the 39 scans + `sweep_add_stays_in_bounds` |
| a doc comment in sweep.rs | none |
| `showdown_into` (and `showdown_into_checked`, same line) | the 39 scans |
| the `sweep_minus_cards_stays_in_bounds` harness | that harness |
| a `use` at sweep.rs's top level | all 50 sweep harnesses |
| `Buf64::new` (fast.rs) | the 39 scans |
| a field of `ShowItem` (tree.rs) | all 50 sweep harnesses |
| `NodeArena::chunks` | the node-arena harnesses (`node_boxes_*`, `node_seq_*`), no others |
| a comment in arena.rs's tests | none |
| a file no harness covers (rivers.rs) | none |

So a wrong or stale manifest cannot skip a proof silently: `kani_plan.py check` (check-arch group 8, so every gate)
fails on a harness missing from the manifest, a listed harness that does not exist, or a covered item that does not
exist; and after every CI run `kani_plan.py reach` reads each harness's GOTO program (`goto-instrument
--show-goto-functions`, the code CBMC actually runs) and fails if any line of theta's code in it lies outside the
items that harness covers. All 58 passed it.

Where it runs: ci.yml's `kani` job now passes a base to kani.yml: `origin/<base>` on a pull request, the previous
main (`github.event.before`) on main's push after a merge (new: Kani used to run only weekly, on demand and on pull
requests), nothing (every harness) weekly, on demand and on a `kani/**` push. The plan job picks the harnesses and
emits the matrix; with none, the prover jobs are skipped. Locally `scripts/unsafe-checks.sh --changed BASE` (what
integrate.sh runs) uses the same selection, light harnesses only. Trains (`ci/**`) still do not run Kani.

### 2. SAT solver per harness

Every harness under each solver, one prover per runner (run 51209570669, `KANI_SOLVER` overriding each harness's
choice; the values harnesses were still on the slow contract of section 3 then):

- **Kissat** was never the fastest: 4605 s in all against CaDiCaL's 2826 and MiniSat's 2565, and up to 3.7 times
  slower (`node_seq_is_aligned_and_in_its_chunk` 312 s against 84).
- **MiniSat** is 4 times faster on `arena_rows_do_not_overlap` (23 s against 94; Kissat 63): pinned there with
  `#[kani::solver(minisat)]`. Elsewhere the two are within run-to-run noise (about ±20 % between identical runs), so
  the rest keep the default, CaDiCaL.
- The solver is a small part of a scan harness: symbolic execution took 209 s of `sweep_scans_stay_in_bounds_3v3`'s
  450 s before (run 51187233293's CBMC statistics: Symex 209 s, SSA conversion 13 s, SAT 76 s over 15 incremental
  calls). That is why splitting, not solvers, was the big gain.

A solver does not change what is proved: each harness's checks are the same and must all come out UNSAT
(VERIFICATION SUCCESSFUL); every run here did.

### 3. Function contracts

`add` and `minus_cards` (sweep.rs) now carry Kani contracts, `#[kani::requires]` (their precondition) and
`#[kani::modifies]` (what they may write: `cum` and `card` for `add`, nothing for `minus_cards`), proved by
`#[kani::proof_for_contract]` harnesses (`sweep_add_stays_in_bounds`, `sweep_minus_cards_stays_in_bounds`, the same
inputs as before: any finite reach and sums), and the 39 scan harnesses use them with `#[kani::stub_verified]` in
place of the hand-written stubs. That is at least as strong as before: the old stubs asserted a copy of the
precondition and set `cum` to 0 or 1; now Kani checks that the precondition the scans assert is exactly the one
proved, that the function writes nothing else, and havocs everything it may write (any `cum`, any card sums). Cost:
6-14 s per contract proof against 4-6 before.

`values_into` stays without a contract. With one (`requires` plus `modifies(out)`, `out` a slice) its proofs took
86-135 s each instead of 1.4-2.5 s of proof (runs 51208805003, 51212891250): CBMC's formula grew from 0.25 M to 38.6 M clauses
(Convert SSA 14.7 s), and the same with the `requires` reduced to two length checks (run 51219142121), so it is the
contract's write-set check on a slice, not the precondition. Arrays instead of vectors in the harness did not help
(run 51212891250). Instead its precondition is one predicate, `proofs::values_pre`: the values harnesses take every
input (symbolic indices, cards, `same` entries) and assume it, and the scans' `values_into_stub` asserts it, so the
two cannot drift apart. The values proofs went back to 1-5 s.

### 4. Balance across jobs

- **Split the slow harnesses.** Each `sweep_scans_stay_in_bounds_MvT` with M >= 2 ran every tie pattern of our hands
  in both seats in one harness (8 `showdown_into` calls for M = 3); now one harness per pattern and seat
  (`sweep_scans_stay_in_bounds_3v3_246_seat1`: our strengths 2, 4, 6, traverser in seat 1), 36 in place of 6.
  Symbolic execution grew faster than linearly with the calls, so the parts also add up to about the same total
  (3vT: 342-456 s each before, 18-86 s per part with one prover per runner). `node_seq_is_aligned_and_in_its_chunk`
  (84-102 s, nearly all SAT) is one harness per list length 0-3 now (2-29 s).
- **One build, several provers.** unsafe-checks.sh runs all of a job's harnesses in one `cargo kani ... --exact
  --harness A --harness B ... -j 4` (one compile, 24 s, instead of one per harness) and reports each harness's
  result and time (`kani_plan.py report`). Four provers on the 4-CPU runner slow each harness about 1.3-1.7 times
  (two: 1.04, measured harness by harness against one), so four per job gives the most per runner.
- **Plan by measured time.** `kani_plan.py plan` sorts the selected harnesses longest first and puts each on the
  least loaded lane (4 per job), with as few jobs as keep every lane near max(longest harness, 2 minutes): 4-5 jobs
  for all 58 (predicted longest lane 122 s; measured 182-245 s of proving per job, plus about 75 s of start-up,
  Kani cache, build and the reach check). The times in the manifest are run 51221663838's.

### 5. Queue time

On GitHub's free plan a public repository's account runs at most 20 jobs at once, with no priorities, so nothing in
a workflow can move Kani ahead of other queued jobs. What is done: Kani uses 5-6 jobs (the plan and 4-5 provers) for 5 minutes instead of 5
for 27 (less time holding runners and waiting for them); a change that touches no covered code uses one 13-second
job; kani.yml has its own concurrency group, so a newer push to the same `kani/**` branch or pull request cancels
the older run (main and the weekly run are never cancelled), and it never waits behind ci.yml's own group; Kani
still does not run on trains (`ci/**`), so it never delays a merge.

### 6. Prove each piece of code once

Added the same evening, at the owner's request (the train that merged this branch spent 1.8 hours in the local
unsafe heavy checks):

- **CI: a cache of passes.** `kani_plan.py fingerprint` hashes, per harness, the global files whole, the files it
  covers whole, and of its other covered files every code line that `list --base` would count as a change to it (the
  same `hit` rule, so the two agree: checked on this branch with the edits of section 1, the harnesses whose
  fingerprint changed were exactly those `--base HEAD` selected, every case). Each prover job that passes uploads
  its harnesses' fingerprints; a `record` job adds them to the Actions cache `kani-passed-*`; the next plan leaves
  out every harness whose fingerprint is there (`--passed`). So the weekly run, an on-demand run, a `kani/**` push
  and a re-run after an unrelated failure prove only what is new; dispatching kani.yml with `force` proves
  everything. Kani's version, the workflow and the manifest are global files, so a new Kani proves everything again.
- **Local: integrate.sh's unsafe heavy checks** (Miri, ASan, Kani's light harnesses) record a hash of the changed
  modules' names, every module with unsafe sites, the check scripts and manifests, Cargo.lock and the toolchains in
  `~/Code/.theta-unsafe-cache` when they pass; a train with the same hash logs "unsafe heavy: cached pass for HASH"
  and skips them. `scripts/test-integrate.sh` scenario 8: a pass, a cached skip, a rerun after a one-byte change.
- **A daytime train could not run Kani at all.** unsafe-checks.sh ran Kani under `bench.sh lock --quiet`, the
  timing lock, which refuses outside the night window (22:00-08:00): in the 18:24 train every harness failed "not
  run" after Miri, ASan and 963 tests had passed (the step itself took 1 s). It now takes the plain lock, which
  only waits for a timing run; `scripts/test-unsafe-checks.sh` (CI's lint job) runs the step outside the window with
  a fake cargo-kani and fails on the old form. Checked on this Mac at 19:45 with the real Kani: two harnesses proved.

## Per harness

Before: each harness's line in the run's summary (its own `cargo kani` build and proof, one at a time). After: the
harnesses that replaced it, their longest and their sum (proof only, four at a time per runner).

| Harness (before) | Before: run 51187233293 / 51198656821 (s, its own build + proof, one at a time) | After: harnesses (run 51221663838) | After: longest part, sum of parts (s, proof, 4 at a time) |
|---|---|---|---|
| `arena_row_stays_in_its_block` | 21 / 31 | same harness | 12, 12 |
| `arena_rows_do_not_overlap` | 96 / 70 | same harness | 33, 33 |
| `arena_spill_block_holds_its_row` | 10 / 9 | same harness | 10, 10 |
| `node_boxes_are_aligned_and_in_their_chunk` | 34 / 27 | same harness | 17, 17 |
| `node_seq_is_aligned_and_in_its_chunk` | 93 / 101 | 4 harnesses | 29, 67 |
| `sweep_add_stays_in_bounds` | 23 / 30 | same harness | 10, 10 |
| `sweep_minus_cards_stays_in_bounds` | 6 / 7 | same harness | 8, 8 |
| `sweep_scans_stay_in_bounds_1v1` | 50 / 40 | same harness | 30, 30 |
| `sweep_scans_stay_in_bounds_1v2` | 31 / 33 | same harness | 37, 37 |
| `sweep_scans_stay_in_bounds_1v3` | 40 / 42 | same harness | 49, 49 |
| `sweep_scans_stay_in_bounds_2v1` | 74 / 76 | 4 harnesses | 41, 123 |
| `sweep_scans_stay_in_bounds_2v2` | 88 / 91 | 4 harnesses | 44, 136 |
| `sweep_scans_stay_in_bounds_2v3` | 119 / 132 | 4 harnesses | 61, 202 |
| `sweep_scans_stay_in_bounds_3v1` | 342 / 362 | 8 harnesses | 84, 417 |
| `sweep_scans_stay_in_bounds_3v2` | 375 / 397 | 8 harnesses | 97, 464 |
| `sweep_scans_stay_in_bounds_3v3` | 456 / 469 | 8 harnesses | 113, 585 |
| `sweep_values_stay_in_bounds_1v1` | 17 / 29 | same harness | 1, 1 |
| `sweep_values_stay_in_bounds_1v2` | 5 / 5 | same harness | 1, 1 |
| `sweep_values_stay_in_bounds_1v3` | 6 / 6 | same harness | 1, 1 |
| `sweep_values_stay_in_bounds_2v1` | 7 / 5 | same harness | 3, 3 |
| `sweep_values_stay_in_bounds_2v2` | 6 / 6 | same harness | 3, 3 |
| `sweep_values_stay_in_bounds_2v3` | 6 / 5 | same harness | 2, 2 |
| `sweep_values_stay_in_bounds_3v1` | 7 / 6 | same harness | 3, 3 |
| `sweep_values_stay_in_bounds_3v2` | 6 / 7 | same harness | 4, 4 |
| `sweep_values_stay_in_bounds_3v3` | 7 / 6 | same harness | 3, 3 |
| **sum** | 1925 / 1992 | 58 harnesses | 113, 2221 |

Each of the 58 (run 51221663838, four at a time):

| Harness | s |
|---|---|
| `arena_row_stays_in_its_block` | 12 |
| `arena_rows_do_not_overlap` | 33 |
| `arena_spill_block_holds_its_row` | 10 |
| `node_boxes_are_aligned_and_in_their_chunk` | 17 |
| `node_seq_is_aligned_and_in_its_chunk_0` | 2 |
| `node_seq_is_aligned_and_in_its_chunk_1` | 14 |
| `node_seq_is_aligned_and_in_its_chunk_2` | 22 |
| `node_seq_is_aligned_and_in_its_chunk_3` | 29 |
| `sweep_add_stays_in_bounds` | 10 |
| `sweep_minus_cards_stays_in_bounds` | 8 |
| `sweep_scans_stay_in_bounds_1v1` | 30 |
| `sweep_scans_stay_in_bounds_1v2` | 37 |
| `sweep_scans_stay_in_bounds_1v3` | 49 |
| `sweep_scans_stay_in_bounds_2v1_22_seat0` | 22 |
| `sweep_scans_stay_in_bounds_2v1_22_seat1` | 24 |
| `sweep_scans_stay_in_bounds_2v1_24_seat0` | 41 |
| `sweep_scans_stay_in_bounds_2v1_24_seat1` | 36 |
| `sweep_scans_stay_in_bounds_2v2_22_seat0` | 29 |
| `sweep_scans_stay_in_bounds_2v2_22_seat1` | 29 |
| `sweep_scans_stay_in_bounds_2v2_24_seat0` | 44 |
| `sweep_scans_stay_in_bounds_2v2_24_seat1` | 34 |
| `sweep_scans_stay_in_bounds_2v3_22_seat0` | 39 |
| `sweep_scans_stay_in_bounds_2v3_22_seat1` | 42 |
| `sweep_scans_stay_in_bounds_2v3_24_seat0` | 61 |
| `sweep_scans_stay_in_bounds_2v3_24_seat1` | 60 |
| `sweep_scans_stay_in_bounds_3v1_222_seat0` | 24 |
| `sweep_scans_stay_in_bounds_3v1_222_seat1` | 29 |
| `sweep_scans_stay_in_bounds_3v1_224_seat0` | 42 |
| `sweep_scans_stay_in_bounds_3v1_224_seat1` | 53 |
| `sweep_scans_stay_in_bounds_3v1_244_seat0` | 58 |
| `sweep_scans_stay_in_bounds_3v1_244_seat1` | 53 |
| `sweep_scans_stay_in_bounds_3v1_246_seat0` | 84 |
| `sweep_scans_stay_in_bounds_3v1_246_seat1` | 74 |
| `sweep_scans_stay_in_bounds_3v2_222_seat0` | 32 |
| `sweep_scans_stay_in_bounds_3v2_222_seat1` | 32 |
| `sweep_scans_stay_in_bounds_3v2_224_seat0` | 53 |
| `sweep_scans_stay_in_bounds_3v2_224_seat1` | 56 |
| `sweep_scans_stay_in_bounds_3v2_244_seat0` | 49 |
| `sweep_scans_stay_in_bounds_3v2_244_seat1` | 61 |
| `sweep_scans_stay_in_bounds_3v2_246_seat0` | 84 |
| `sweep_scans_stay_in_bounds_3v2_246_seat1` | 97 |
| `sweep_scans_stay_in_bounds_3v3_222_seat0` | 41 |
| `sweep_scans_stay_in_bounds_3v3_222_seat1` | 44 |
| `sweep_scans_stay_in_bounds_3v3_224_seat0` | 67 |
| `sweep_scans_stay_in_bounds_3v3_224_seat1` | 69 |
| `sweep_scans_stay_in_bounds_3v3_244_seat0` | 74 |
| `sweep_scans_stay_in_bounds_3v3_244_seat1` | 74 |
| `sweep_scans_stay_in_bounds_3v3_246_seat0` | 103 |
| `sweep_scans_stay_in_bounds_3v3_246_seat1` | 113 |
| `sweep_values_stay_in_bounds_1v1` | 1 |
| `sweep_values_stay_in_bounds_1v2` | 1 |
| `sweep_values_stay_in_bounds_1v3` | 1 |
| `sweep_values_stay_in_bounds_2v1` | 3 |
| `sweep_values_stay_in_bounds_2v2` | 3 |
| `sweep_values_stay_in_bounds_2v3` | 2 |
| `sweep_values_stay_in_bounds_3v1` | 3 |
| `sweep_values_stay_in_bounds_3v2` | 4 |
| `sweep_values_stay_in_bounds_3v3` | 3 |

## Solvers, harness by harness

Run 51209570669, one prover per runner, seconds of proof (the 55 harnesses of that day: `node_seq` not yet split,
the values harnesses on the slow contract of section 3).

| Harness | CaDiCaL | Kissat | MiniSat |
|---|---|---|---|
| `arena_row_stays_in_its_block` | 8 | 13 | 5 |
| `arena_rows_do_not_overlap` | 94 | 63 | 23 |
| `arena_spill_block_holds_its_row` | 7 | 6 | 5 |
| `node_boxes_are_aligned_and_in_their_chunk` | 12 | 25 | 7 |
| `node_seq_is_aligned_and_in_its_chunk` | 84 | 312 | 81 |
| `sweep_add_stays_in_bounds` | 6 | 8 | 6 |
| `sweep_minus_cards_stays_in_bounds` | 5 | 6 | 5 |
| `sweep_scans_stay_in_bounds_1v1` | 22 | 35 | 22 |
| `sweep_scans_stay_in_bounds_1v2` | 28 | 48 | 29 |
| `sweep_scans_stay_in_bounds_1v3` | 41 | 63 | 42 |
| `sweep_scans_stay_in_bounds_2v1_22_seat0` | 19 | 28 | 19 |
| `sweep_scans_stay_in_bounds_2v1_22_seat1` | 15 | 28 | 17 |
| `sweep_scans_stay_in_bounds_2v1_24_seat0` | 27 | 47 | 28 |
| `sweep_scans_stay_in_bounds_2v1_24_seat1` | 31 | 45 | 25 |
| `sweep_scans_stay_in_bounds_2v2_22_seat0` | 19 | 31 | 20 |
| `sweep_scans_stay_in_bounds_2v2_22_seat1` | 23 | 30 | 17 |
| `sweep_scans_stay_in_bounds_2v2_24_seat0` | 38 | 50 | 28 |
| `sweep_scans_stay_in_bounds_2v2_24_seat1` | 35 | 62 | 35 |
| `sweep_scans_stay_in_bounds_2v3_22_seat0` | 30 | 37 | 22 |
| `sweep_scans_stay_in_bounds_2v3_22_seat1` | 30 | 42 | 30 |
| `sweep_scans_stay_in_bounds_2v3_24_seat0` | 51 | 77 | 50 |
| `sweep_scans_stay_in_bounds_2v3_24_seat1` | 43 | 68 | 44 |
| `sweep_scans_stay_in_bounds_3v1_222_seat0` | 22 | 27 | 16 |
| `sweep_scans_stay_in_bounds_3v1_222_seat1` | 18 | 33 | 19 |
| `sweep_scans_stay_in_bounds_3v1_224_seat0` | 44 | 68 | 48 |
| `sweep_scans_stay_in_bounds_3v1_224_seat1` | 46 | 66 | 35 |
| `sweep_scans_stay_in_bounds_3v1_244_seat0` | 43 | 68 | 47 |
| `sweep_scans_stay_in_bounds_3v1_244_seat1` | 49 | 78 | 55 |
| `sweep_scans_stay_in_bounds_3v1_246_seat0` | 70 | 97 | 64 |
| `sweep_scans_stay_in_bounds_3v1_246_seat1` | 59 | 107 | 74 |
| `sweep_scans_stay_in_bounds_3v2_222_seat0` | 22 | 36 | 23 |
| `sweep_scans_stay_in_bounds_3v2_222_seat1` | 26 | 39 | 28 |
| `sweep_scans_stay_in_bounds_3v2_224_seat0` | 50 | 66 | 40 |
| `sweep_scans_stay_in_bounds_3v2_224_seat1` | 42 | 76 | 43 |
| `sweep_scans_stay_in_bounds_3v2_244_seat0` | 53 | 80 | 57 |
| `sweep_scans_stay_in_bounds_3v2_244_seat1` | 54 | 79 | 43 |
| `sweep_scans_stay_in_bounds_3v2_246_seat0` | 75 | 107 | 63 |
| `sweep_scans_stay_in_bounds_3v2_246_seat1` | 72 | 127 | 83 |
| `sweep_scans_stay_in_bounds_3v3_222_seat0` | 35 | 42 | 27 |
| `sweep_scans_stay_in_bounds_3v3_222_seat1` | 37 | 47 | 36 |
| `sweep_scans_stay_in_bounds_3v3_224_seat0` | 48 | 80 | 50 |
| `sweep_scans_stay_in_bounds_3v3_224_seat1` | 60 | 74 | 44 |
| `sweep_scans_stay_in_bounds_3v3_244_seat0` | 59 | 87 | 64 |
| `sweep_scans_stay_in_bounds_3v3_244_seat1` | 53 | 82 | 54 |
| `sweep_scans_stay_in_bounds_3v3_246_seat0` | 78 | 123 | 92 |
| `sweep_scans_stay_in_bounds_3v3_246_seat1` | 86 | 121 | 92 |
| `sweep_values_stay_in_bounds_1v1` | 97 | 142 | 63 |
| `sweep_values_stay_in_bounds_1v2` | 115 | 158 | 114 |
| `sweep_values_stay_in_bounds_1v3` | 96 | 142 | 63 |
| `sweep_values_stay_in_bounds_2v1` | 92 | 187 | 90 |
| `sweep_values_stay_in_bounds_2v2` | 120 | 207 | 120 |
| `sweep_values_stay_in_bounds_2v3` | 92 | 183 | 91 |
| `sweep_values_stay_in_bounds_3v1` | 108 | 208 | 71 |
| `sweep_values_stay_in_bounds_3v2` | 110 | 208 | 71 |
| `sweep_values_stay_in_bounds_3v3` | 127 | 236 | 125 |
| **sum** | 2826 | 4605 | 2565 |

## Reproduce

```
scripts/ci-branch.sh HEAD --prefix kani            # every harness on CI (kani.yml), about 5 minutes
snake scripts/kani_plan.py list --base origin/main # what a merge of this branch would prove
snake scripts/kani_plan.py plan --all              # the CI matrix for every harness, and its expected longest lane
scripts/unsafe-checks.sh --kani-harness NAME       # one harness locally (Kani 0.68.0 in ~/.kani)
KANI_SOLVER=minisat scripts/unsafe-checks.sh --kani --kani-heavy   # every harness with one SAT solver
```

Runs (github.com/kkhuong/theta/actions): before 51187233293, 51198656821; after 51208805003 (two provers per job),
51220343774 and 51221663838 (four), and 51223095731 on this branch's final code merged with main (58 of 58, 5 prover
jobs, 4 min 16 s); solvers 51209570669; the values contract 51212891250, 51217670402,
51219142121.
