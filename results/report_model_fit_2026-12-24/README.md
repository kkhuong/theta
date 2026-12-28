# Reports against a player model: fitted to the average, sizes from noise, memory with the nodelocks (2026-12-24)

> Made with the scaled fit, the only one until 2026-12-28. The default since then lets the hands that lose least by it fold first; bets are still scaled (docs/reference/models.md, results/model_fit_ev_2026-12-28); `fit: "scale"` gives these numbers again.

Branch `theta-report-model-fit`, from `theta-report-model-16bit` 66222e1f. Approved by the owner on 2026-12-24.

**It must land after, or together with, `theta-dead-rivers-test-bars-1223`** ("Landing order" below).

A flop report against a model that did not fit in f32 was solved in `compact`, which keeps the last strategy; the model was fitted to that
and not to the average. Now:

1. **Storage**: f32, then `compact_avg` (keeps the average), then `compact` with the note it had. `compact_avg` is as close to f32 as f32 is to
   itself with another algorithm: over 43 cases a median of 0.49 % of the pot, 6 cases over 2.5 %; f32 with DCFR+ 0.89 % and 8; `compact` 1.25 % and 13.
2. **Sizes from noise**: a model without a bet size now says where the EVs hang on sizes the solve hardly ever takes, how little that was, and asks
   for `bet_size_pct`. The fit itself is unchanged.
3. **Memory**: every storage is planned with the model's nodelocks (and a trusted read's rows). 176 reports measured, all inside their plan (at most 93 % of it); before, up
   to 1,153 MB for 670 planned.
4. Small: a row names its storage with `max_iterations` 0; USAGE lists `compact_avg`; a refused nodelock names the storages that take one.

Every pot below is dead money at the root. The review's cases have no ante; the new ones are in bb with a big-blind ante of 1bb in the pot (0.5 + 1 + 1 +
the raises: 5.5, or 20.5 for the 3-bet pot). CPU only, no rented machine.

## 1. The storages

`cases.py` writes the cases: the review's 22 (`r...`, IP bets 60 % of the time; `r200s` with a 75 % size), and 21 not used there: 12 to 100bb behind, rainbow,
two-tone, monotone and paired flops, ranges of 53 to 313 hands, OOP as the model, a model that raises, a size told deep, and ICM (five left, payouts
50/30/20/12/8, unequal stacks 14 and 45, 60 and 25, 40 and 55). One 75 % bet a street and all-in raises; accuracy 0.3 % (wide 0.5 %), at most 1,000 iterations.

EV of the player facing the model, less f32's, in % of the pot. "tight": f32 at a third of the accuracy. "f32 DCFR+": f32 with `compact_avg`'s algorithm, so without its
rounding. "Own error": the exploitabilities of the four solves of f32 and `compact_avg` added up. All in `raw/storages_table.txt`.

| Case | f32 EV | tight | f32 DCFR+ | compact_avg | compact | own error | iterations f32 / avg / compact |
|---|---|---|---|---|---|---|---|
| r200-Kh7d2c | 91.44 | -0.43 | -1.24 | -0.49 | -4.93 | 0.72 | 96 / 96 / 333 |
| r200-9s8s4d | 86.43 | +0.27 | -2.41 | -2.45 | -3.28 | 1.03 | 77 / 77 / 383 |
| r200-Ah9h5h | 89.01 | +0.04 | -0.29 | -0.02 | -0.70 | 0.71 | 96 / 96 / 1000 |
| r200-QsQd6h | 136.89 | +0.27 | +1.96 | +1.31 | +1.13 | 0.78 | 150 / 150 / 150 |
| r200-Tc7d3s | 58.91 | +0.24 | +0.44 | +0.58 | +0.15 | 0.60 | 120 / 150 / 1000 |
| r200-JhTh8c | 66.21 | +0.02 | -0.17 | +0.03 | -0.47 | 0.68 | 77 / 62 / 233 |
| r200s-Kh7d2c | 85.07 | +0.15 | +0.16 | +0.22 | +0.80 | 0.73 | 96 / 96 / 333 |
| r200s-9s8s4d | 82.15 | +0.21 | -0.00 | -0.02 | +0.11 | 1.04 | 77 / 77 / 383 |
| r200s-Ah9h5h | 86.80 | +0.16 | +0.55 | -0.07 | +1.25 | 0.75 | 96 / 96 / 1000 |
| r200s-QsQd6h | 132.96 | +0.32 | +1.14 | +0.74 | +1.45 | 0.93 | 150 / 150 / 150 |
| r200s-Tc7d3s | 57.84 | +0.15 | +0.33 | +0.49 | +0.83 | 0.65 | 120 / 150 / 1000 |
| r200s-JhTh8c | 64.48 | +0.21 | +0.01 | +0.04 | +0.21 | 0.82 | 77 / 62 / 233 |
| r100-Kh7d2c | 75.97 | +0.26 | -0.40 | -0.35 | +0.22 | 0.87 | 77 / 77 / 187 |
| r100-9s8s4d | 68.17 | +0.26 | +0.15 | -0.00 | +0.25 | 0.95 | 50 / 50 / 77 |
| r100-Ah9h5h | 72.26 | +0.15 | -0.19 | -0.33 | +1.02 | 0.89 | 77 / 77 / 233 |
| r100-QsQd6h | 106.36 | +0.10 | -0.45 | -0.46 | -0.99 | 0.72 | 40 / 30 / 62 |
| r100-Tc7d3s | 55.30 | +0.66 | +0.03 | -0.19 | +1.02 | 0.90 | 96 / 77 / 187 |
| r100-JhTh8c | 58.09 | +0.08 | -0.09 | -0.07 | +0.02 | 0.84 | 30 / 30 / 40 |
| r400-Kh7d2c | 105.90 | +0.56 | +1.41 | +0.49 | -5.05 | 0.91 | 187 / 150 / 1000 |
| r400-9s8s4d | 109.28 | -0.08 | +0.96 | -0.20 | -3.18 | 0.83 | 120 / 150 / 1000 |
| r400-Ah9h5h | 116.61 | +0.19 | +0.06 | -0.65 | -3.30 | 0.86 | 150 / 120 / 1000 |
| r400-QsQd6h | 189.81 | -0.06 | +1.21 | +7.07 | -1.62 | 0.85 | 120 / 150 / 333 |
| n12-As8d3h | 2.64 | +0.04 | -0.51 | -0.46 | -1.16 | 0.75 | 96 / 96 / 120 |
| n15-9c8c5d | 3.17 |  | -0.14 | -0.15 | -0.52 | 0.77 | 120 / 233 / 233 |
| n25-Kc7c7h | 1.68 |  | +0.00 | +0.01 | -0.43 | 0.83 | 96 / 96 / 150 |
| n30-Jd9d3d | 2.43 |  | -0.03 | -0.06 | -0.13 | 0.91 | 120 / 150 / 187 |
| n45-Ts6h2c | 9.40 |  | +7.29 | +10.95 | +9.69 | 0.85 | 187 / 150 / 483 |
| n60-Kd8d4s | 15.55 |  | +15.97 | +14.08 | +4.01 | 1.01 | 150 / 233 / 1025 |
| n50-Ah6h2h | 3.82 |  | +2.74 | +1.88 | -1.41 | 0.92 | 150 / 150 / 333 |
| n100-Qh7s5c | 7.92 |  | +2.81 | -1.67 | -25.14 | 0.95 | 383 / 333 / 1000 |
| n100-8d8h3c | 19.47 |  | +2.98 | -1.22 | +4.91 | 0.92 | 233 / 233 / 1000 |
| n85-3bet-Jc6c2d | 21.95 |  | +0.89 | +0.14 | -3.57 | 1.01 | 150 / 150 / 733 |
| w20-Ac8h3d | 2.68 |  | +0.08 | -0.27 | -0.52 | 1.80 | 77 / 77 / 96 |
| w40-Qd9d4d | 3.18 |  | +1.09 | +0.87 | +0.66 | 1.65 | 120 / 120 / 233 |
| p25-oop-Ks9h4d | 1.94 |  | -1.11 | -1.14 | +1.73 | 0.97 | 96 / 96 / 120 |
| q30-raiser-Td8s4s | 7.82 |  | +3.47 | +3.78 | +7.43 | 0.81 | 187 / 187 / 1000 |
| n45s-Ts6h2c | 7.09 |  | +2.18 | +2.26 | +2.32 | 1.07 | 187 / 150 / 483 |
| n60s-Kd8d4s | 9.92 |  | +8.59 | +8.19 | +7.72 | 0.87 | 150 / 233 / 1025 |
| n100s-8d8h3c | 8.70 |  | +1.50 | +1.95 | +2.16 | 0.97 | 233 / 233 / 1000 |
| n50s-Ah6h2h | 3.46 |  | +0.45 | +0.69 | +1.94 | 0.88 | 150 / 150 / 333 |
| i14-covered-Kc8c3d | 22.31 |  | +1.13 | +0.97 | -0.92 | 0.75 | 77 / 120 / 120 |
| i25-covering-9h7d2s | 34.73 |  | +4.48 | +2.60 | +1.37 | 0.91 | 120 / 96 / 383 |
| i40-Js5d5h | 29.40 |  | +1.49 | -0.66 | -10.28 | 0.96 | 283 / 283 / 1000 |

| | median | mean | over 1 % | over 2.5 % | worst |
|---|---|---|---|---|---|
| f32 with DCFR+ | 0.89 | 1.69 | 20 of 43 | 8 | 16.0 (n60-Kd8d4s) |
| compact_avg | 0.49 | 1.63 | 14 of 43 | 6 | 14.1 (n60-Kd8d4s) |
| compact | 1.25 | 2.79 | 26 of 43 | 13 | 25.1 (n100-Qh7s5c) |

- **The rounding is not what separates `compact_avg` from f32**: where they differ, f32 with DCFR+ differs as much. The two algorithms stop at different equilibria within the
  accuracy, and a model that bets 60 % of the time where the solve bets 10 % magnifies that. The exception is r400-QsQd6h (+7.07 against +1.21), where the player almost never bets.
- **The one spot this was proposed on was a good one** (Kh7d2c: -0.49 against -4.93 in `compact`). 9s8s4d gains little (-2.45 against -3.28).
- **The review's 19.3 % (QsQd6h, 400 behind) was mostly another bug**: with the suit twins fix `compact` is 1.6 % off there. On the base it still gives 209.07.
- `compact` stops at the cap of 1,000 iterations, short of its accuracy, in 14 of 43 cases; `compact_avg` never does, and takes 0.56 of `compact`'s time in the median (0.16 to 1.3).

Memory and time (peak MB, plan in brackets; seconds with one thread, three runs at a time, so for comparing only):

| Case | f32 | s | compact_avg | s | compact | s |
|---|---|---|---|---|---|---|
| r200-Kh7d2c | 85 (118) | 8 | 77 (106) | 11 | 71 (100) | 26 |
| r400-Kh7d2c | 156 (211) | 32 | 125 (180) | 41 | 107 (164) | 176 |
| n12-As8d3h | 180 (226) | 26 | 122 (163) | 40 | 89 (135) | 45 |
| n15-9c8c5d | 261 (325) | 52 | 154 (222) | 133 | 117 (178) | 100 |
| n30-Jd9d3d | 118 (153) | 22 | 84 (117) | 35 | 66 (101) | 35 |
| n45-Ts6h2c | 335 (432) | 109 | 216 (310) | 135 | 162 (256) | 202 |
| n100-Qh7s5c | 314 (416) | 148 | 199 (301) | 212 | 147 (250) | 416 |
| w20-Ac8h3d | 744 (870) | 73 | 393 (518) | 117 | 248 (373) | 108 |
| w40-Qd9d4d | 252 (304) | 35 | 148 (200) | 52 | 105 (156) | 70 |
| i40-Js5d5h | 172 (228) | 55 | 119 (174) | 78 | 96 (149) | 198 |

Trees above 1 GB are under "Memory": with a model's nodelocks `compact_avg` takes 0.6 of f32's memory, `compact` 0.45 (narrow ranges save less). `compact_avg` takes 1.4 times f32's time in the median (1.0 to 2.5), `compact` 2.4 (0.8 to 7.3).

**What reports need of `compact_avg`**

| | |
|---|---|
| Nodelocks on every street | hold, also on the river's 8-bit rows (read through the lock); a single river nodelock by hand (`postflop_lock`) is refused in both compact storages, as before |
| Suit reduction | a model's nodelocks built the full tree beside the reduced one, in `compact` too: suit twins had different rounding noise. The model is now fitted to the twins' mean and the tree stays reduced |
| Dead-card rivers | not merged under a model ("Landing order") |
| Save, reload | with the model on: same strategies and EVs (`the_models_river_locks_hold_in_the_compact_storages`) |
| Exploitability | measured on the stored average; 0.2 to 0.3 % as asked |
| Trust below 1 | cannot: `rnr_walk.rs` reads and writes plain f32 rows of both players. It would need its own walk. Refused before solving where f32 does not fit, as before |
| ICM | stalls without the suit twins fix, fine with it |

**On the CPU only**: no GPU kernel keeps `compact_avg`'s sums. With `device: "gpu"` such a flop is solved on the CPU and the row's `device_note` says so; `both` leaves all flops to the
CPU worker (`run_device.why`: the GPU worker runs f32 trees). The cost is the GPU's speed for those flops; not measured (no GPU here). `compact` ran on the GPU for the first solve only: against
a model that leaves decisions free the second was on the CPU. Where the GPU is required (`gpu_only`) `compact_avg` is not offered.

**A cheaper way, tried** (`raw/one_player_sums.patch`, not built in): sums for the model's player only. The fit is the same (regrets do not depend on sums), EVs within 0.5 %, rows a third
smaller, but 1.4 to 2.4 times the iterations: the other player's last strategy is what the accuracy is then measured on. With the nodelocks counted it saves about a fifth. A stretch of f32
averaging at the end needs f32's sums at the end, so no memory is saved.

## 2. Sizes from noise

A model that says how often but not how big gets the solve's sizes, scaled up hand by hand. `crates/theta-study/examples/model_size_noise.rs` solves a spot twice by two algorithms that share
only the game (DCFR to 0.3 %, DCFR+ to 0.1 %) and compares what the fit makes of both; 47 spots (`noise_cases.json`), 227,000 sizes on the first 34.

**It is not only "the player almost never bets".** On Kd8d4s, 60bb behind, IP bets 9 to 13 % of the time, but the all-in (11 times the pot) 0.01 % in one solve and 0.66 % in the other;
the fit makes that 5.4 % and 7.9 % of the time. Putting those bets on the ordinary size moves the EV by 29.5 % of the pot. So the measure is per size.

**How often must a size be taken to be trusted?** The share of the fitted bets, two solves apart by a factor of (turn decisions; all streets in `raw/noise_table.txt`):

| Taken in the solve | median, 75 % | more than 2x apart |
|---|---|---|
| 0.01 to 0.1 % | 2.7, 12.6 | 69 % |
| 0.1 to 0.25 % | 2.5, 4.7 | 59 % |
| 0.5 to 1 % | 1.6, 2.8 | 39 % |
| 1 to 2 % | 1.5, 3.1 | 35 % |
| 2 to 3 % | 2.3, 4.0 | 56 % |
| 3 to 5 % | 1.3, 2.0 | 25 % |
| 5 to 7.5 % | 1.2, 1.5 | 8 % |
| over 10 % | 1.1 or less, 1.2 | 1 % or less |

So **3 %**. A rare size only matters if chips go in with it. What the fit puts in with such sizes at the flop decision (% of the pot), against the EV that hangs on them (as built less all on
the ordinary size), 44 spots:

| Sizes under | chips from | warned | EV that hangs on them: median, worst | not warned: median, worst |
|---|---|---|---|---|
| 1 % | 5 % of the pot | 20 | 1.69, 29.53 | 0.58, 4.99 |
| **3 %** | **5 % of the pot** | 21 | 1.73, 29.53 | 0.56, 2.37 |
| 3 % | 10 % of the pot | 15 | 1.94, 29.53 | 0.64, 6.99 |
| 10 % | 5 % of the pot | 23 | 1.64, 29.53 | 0.60, 2.37 |

**The three spots kept out of that choice** (100bb and the 3-bet pot): two right, one missed. On Qh7s5c, 100bb behind, 14.6 % of the pot hangs on rare sizes, none of them on the flop. So the
later streets count too: from 50 % of the pot over the turn and the river together. That number was chosen with all 47 spots in view; nothing was left to test it on. With both, all 9 spots
where more than 2.4 % hung on rare sizes are warned.

The warning (`size_warning` in the report, its text, each row's `villain_model` and `postflop_play_as_model`; figures in `sizes_from_noise`):

> IP after check bets 13.17% of the time in the solve and 60% as the model, which has no size: 1091% of the pot 0.01% of the time in the solve, 5.42% as the model, scaled up from solver noise.
> [...] The EVs depend on it: give the model a bet_size_pct

On the 43 cases of part 1 it warns 16 (`raw/size_warnings.json`), 5 of the 6 where `compact_avg` is more than 2.5 % off f32 among them (the sixth has a size told). The model that raises and the three ICM cases had no part
in the choice: warned are the raiser (two f32 algorithms 3.5 % apart), ICM 60 against 25 (4.5 %) and 14 against 45 (1.1 %), not ICM 40 against 55 (1.5 %).

**A size is not a full cure.** Deep, which hands bet is scaled up as well: with 75 % told, f32 and f32 DCFR+ still differ by 8.6 % on Kd8d4s (16.0 % without), 2.2 % on Ts6h2c (7.3 %),
1.5 % on 8d8h3c (3.0 %).

**For the owner to decide: a default when no size is told.** Not built in. Two were measured (47 spots, `raw/noise_ev.txt`; the two solves' EVs apart, % of the pot):

| | median | over 1 % | worst |
|---|---|---|---|
| as now | 0.57 | 17 of 47 | 10.5 |
| every bet on the size the solve bets most, where a size is under 1 % | 0.31 | 15 | 18.6 |
| hands that bet under 1 % take the sizes of the whole range | 0.45 | 11 | 19.6 |

Neither is a clear gain: nearer in the median, further apart deep. Both change EVs a lot (Kd8d4s 292 to 262 and 264 % of the pot), towards smaller bets. The recommendation is to keep the warning and ask for the size.

## 3. Memory

The plan of every storage now holds the model's nodelocks (`After::bytes`), and for trust below 1 the free player's own rows. Found on the way: the suit reduction above (1,153 MB for 670 planned);
the fit kept every decision's path and two texts until the end (a tenth of a narrow report): the texts are gone, the paths counted. `compact_avg`'s estimate is exact now (tested against the built tree).
On the GPU a run that fits without the nodelocks and not with them goes to the CPU with that reason (by calculation; nothing ran on a GPU).

Peak against plan, MB (pot 1000, 4000 behind, no ante, bets of 33 and 75 %; `mem_cases.py`, `raw/memory.jsonl`):

| | f32 | compact_avg | compact |
|---|---|---|---|
| Rainbow, "station" (every decision nodelocked) | 1,623 of 1,742 | 1,004 of 1,117 | 717 of 850 |
| Two-tone, "station" | 1,084 of 1,171 | 662 of 749 | 482 of 570 |
| Two-tone, "station" as OOP | 1,084 of 1,178 | 664 of 757 | 483 of 578 |
| Monotone, "station" | 502 of 560 | 319 of 374 | 237 of 294 |
| Rainbow, bets 60 % | 1,351 of 1,742 | 723 of 1,117 | 450 of 850 |
| Rainbow, bets 60 %, trust 0.5 | 2,020 of 2,523 | | |

The plan does not know how many decisions a model leaves free, so such a report is planned up to 1.9 times its peak and may take a smaller storage than it could.

`tests/report_model_memory.rs` solves each report in its own process at a limit of exactly its plan and reads the peak (Linux).

## Landing order

- **After `theta-dead-rivers-test-bars-1223`.** On a suit-reduced tree the 8-bit rows' noise sets suit twins apart, and the solve magnifies it: `compact_avg` on Kc8c3d with ICM is 1.25 % exploitable
  after 1,000 iterations on this branch alone (f32 0.27 % after 77), on the full tree it gives f32's EV, and merged with that branch's `tie_suit_twins` it reaches 0.29 % in 100 iterations. `compact` has
  the same fault on `theta-report-model-16bit` today. So `compact_avg` and `compact` were measured on a trial merge with the train and that branch (f32 gives the same bits there);
  `raw/storages_before_suit_twins.jsonl` has the runs without it.
- **The merge with it (e091e7a8, which holds the train of 2026-12-24) needs three things git does not say** (`raw/resolve_trial_merge.py` does them and settles the conflicts, all in `spots.rs`, USAGE and `ops_json`): in `spots.rs`, a report against a model builds its tree without merged dead-card rivers (the nodelocks would
  build them again, both trees at once); the compact storages count the unmerged tree; and `storage.rs` asks `clips_regrets()`, as the train does, not the old list of variants (dcfr-g3 and dcfr-g4 would pass it).

## Tests

- New tests fail on 66222e1f (`raw/new_tests_on_the_base.txt`), and with each fix undone (`raw/mutations.txt`: no automatic `compact_avg`; nodelocks not counted; the trusted read not counted; suit twins not tied).
- Goldens re-recorded, each traced: `ops_json` and `operations.md` (two descriptions), `gui_misc_args` (a solve with `max_iterations` 0 has its estimate, was null).
- Whole CPU workspace suite, `fast-test`, by crate with `cargo test` (no nextest here): 1,772 passed, 1 failed, 34 ignored. The failure was `golden_api`: the re-recorded `gui_misc_args`, and `models_vault` for want of the
  `sqlite3` program on the machine; with both in place all of `golden_api` passes. The suite ran on eeaf2356; after it only tests, docs, results and a type name in an example changed, and the tests touched were run again.
- Trial merge: theta-postflop, theta-study, theta-api and theta-cli, 834 passed, 0 failed; this branch's own two test files again on its last commit. On narrow ranges (QQ+, AK) a plain report counts the merged rivers
  (737,406 nodes) and one against a model all of them (962,190), with the peak inside the plan (488 MB of 570).
- pre-ci with clippy, check-docs, check-arch, path and secret scans pass.

Not checked: any GPU (Metal, CUDA, Vulkan), macOS and Windows peaks, river nodelocks by hand in the compact storages (refused as before), the size warning's threshold for raises (same fit, but only bets were measured) and under ICM.
Owed: an independent review.

## Files

`cases.py`, `measure.py`, `table.py`: part 1 (`raw/storages.jsonl`, `raw/storages_table.txt`, `raw/size_warnings.json`). `noise_table.py`: part 2 (`raw/noise_table.txt`, `raw/noise_ev.txt`, `raw/noise_flop_sizes.tsv`;
the turn and river rows are made again by the example). `mem_cases.py`: part 3 (`raw/memory.jsonl`).
