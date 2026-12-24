# int-v3 spot draw and record v2: coverage of 100,000 draws (2026-12-23)

Code only. Nothing was solved, collected, uploaded, launched or spent. Branch `theta-datagen-draw-v3`, from
`origin/theta-datagen-audit` (`git merge origin/main` conflicted in `theta/docs/USAGE.md`, so it was aborted: this branch
is still on the audit's base, **without** the zero-reach fix).

## What was built

- `crates/theta-api/src/datagen/draw_v3.rs`: the int-v3 draw (`DrawV3`, `SpotV3`), deterministic from the seed (integers
  only). Board, ranges and SPR are int-v2's code under the mix seed (tested equal); the tournament comes from a second
  integer stream. Stage and share of the field left, field 1,000 / 2,000, 12.5 % / 15 % paid, live / online, ante, table
  format and seats taken, ladder with its source, stacks from `field_stacks.json` by stage, who covers whom, places to the
  next pay jump, bounty fields (always `none`), three recipes: `icm`, `chip`, `invented`.
- Data files, not code: `datagen/ladders/ladders.json` (placeholder ladders, source and flag per ladder),
  `datagen/antes/online_antes.json` (placeholder ante shares), `datagen/field_stacks/field_stacks.json` (copied from
  `theta-fleet-schedule`). The recipe pins each file's sha256; a change is a new mix.
- Record schema v2 (`schema` 2, `inputs.format` `theta-flop-spot-v2`, `inputs.context`): stage, share left, players left,
  field size, places paid, live/online, ante type and size, max seats, seats taken, ladder id / source / placeholder, ICM
  model, recipe version, stack source, bounty kind and bounties. v1 records read as before; the validator takes both,
  checks the context and the schema against the mix.
- `datagen/mixes.json`: mixes 6 `p2-icm-v3`, 7 `p2-chips-v3`, 8 `p2-invented-v3`, all `status: proposed`, sha256 as the file
  requires. Mixes 0-5 are byte-identical (the diff only appends), fixture `draw_fixture.txt` untouched.
- `crates/theta-api/examples/datagen_draw_v3_coverage.rs`: this note's tables
  (`cargo run --profile fast-test -p theta-api --example datagen_draw_v3_coverage -- --count 100000 --mix 6 --out ...`).
- Tests: `crates/theta-api/tests/datagen_v3.rs` (15 tests) and `datagen/fixtures/draw_v3_fixture.txt`.

## Important limit: large fields are drawn but not yet solvable

**Lifted later the same day** (`icm-v3.1-draft`): the spot draws the whole field's stacks and the solve values them with
tournament ICM; see `results/datagen_mtt_icm_2026-12-23`. The rest of this section is the state of `icm-v3.0-draft`.

The flop solve values a hand with Malmuth-Harville ICM over the players it is given, which cannot take 1,000 stacks.
So each spot says which model values it (`context.icm_model`): `malmuth-harville` when the table is the whole field left
(final tables, heads-up, invented spots: 16.8 % of mix 6) and `mtt-icm` otherwise (83.2 %). This build does **not** value
`mtt-icm`: `Inputs::solvable` refuses such a spot, and a worker refuses mix 6 outright (even with `--allow-proposed`),
tested. Mixes 7 (chip) and 8 (invented, Malmuth-Harville) run today. Wiring MTT / DE-ICM into the flop solve is the
next step before mix 6 can run.

## Draw settings behind the tables

Seeds 6 / 7 / 8; spot numbers 1,000,000 to 1,099,999 per mix; live 50 %; stage shares as the owner's starting shares;
fields and shares paid 50 / 50; ladders: the four placeholder standard ladders (1,000 / 2,000 entries, 12.5 / 15 %);
accuracy target (not used here) 0.5 % provisional. Ante: live BB ante 1 bb; online every player, share of the BB by stage
from the placeholder file. Stacks are at the start of the hand. The pot is 10 bb of dead money, SPR 0.6-15 log-uniform
(int-v2), so the two in the pot are not tied to the stage's stack shape (open question 3).

## Results in brief

- Every realised share is within 0.3 points of its target over 100,000 spots (stages 14.9 / 12.2 / 10.1 / 10.0 / 12.0 /
  11.9 / 12.1 / 13.8 / 3.0 % against 15 / 12 / 10 / 10 / 12 / 12 / 12 / 14 / 3; live 50.0 %; formats, empty-seat shares,
  field size, share paid and ladder shares likewise).
- Stacks of the others come from the owner's hand-history shapes only for **early, middle and 3-2 tables** (3 of 9 stages).
  The other six stages (approach, bubble, in the money, deep, final table, heads-up) have fewer than 5 tournaments or 100
  hands in `field_stacks.json` and use int-v2's log-normal (8-60 bb average): 61 % of mix 6's spots.
- **ICM pressure** (bubble factor of a median stack against a median stack, from the ladder and stacks only): 1.05 early,
  1.21 middle, 1.43 approaching the money, **1.63 at the bubble**, then **1.20 just in the money** (it drops after the
  bubble, as the owner expects), 1.25 deep, 1.39 at 3-2 tables, **1.55 at the final table**: it rises again toward the final
  table. Heads-up is exactly 1.00 (two players, symmetric stacks). It does not contradict the owner's picture. Caveat:
  stage-to-stage steps also move with the stack shapes (data shape vs fallback), a 12-spot sample per stage, and the one
  standard ladder `std-1000-p125`; real ladders can move it.

## Coverage tables (mix 6, the ICM recipe)

Mix 6 (p2-icm-v3), 100000 spots (numbers 1,000,000-1099999), drawn in 2 s, nothing solved.

### Stages

| Stage | Target | Realised | Players left min / median / max | Share of field left, median | Stack source: data / fallback |
|---|---|---|---|---|---|
| early | 15.0% | 14.9% | 500 / 1003 / 2000 | 70.8% | 100.0% / 0.0% |
| middle | 12.0% | 12.2% | 200 / 465 / 999 | 33.2% | 100.0% / 0.0% |
| approach | 10.0% | 10.1% | 141 / 283 / 479 | 18.4% | 0.0% / 100.0% |
| bubble | 10.0% | 10.0% | 126 / 168 / 336 | 15.1% | 0.0% / 100.0% |
| in_money | 12.0% | 12.0% | 80 / 148 / 300 | 10.9% | 0.0% / 100.0% |
| deep | 12.0% | 11.9% | 28 / 56 / 191 | 4.3% | 0.0% / 100.0% |
| tables_3_2 | 12.0% | 12.1% | 10 / 16 / 27 | 1.1% | 100.0% / 0.0% |
| final_table | 14.0% | 13.8% | 3 / 4 / 9 | 0.3% | 0.0% / 100.0% |
| heads_up | 3.0% | 3.0% | 2 / 2 / 2 | 0.2% | 0.0% / 100.0% |

Stacks from the log-normal fallback, by reason: lognormal:12.5-8 thin (4 tournaments, 89 hands): 12045; lognormal:14-12.5 bubble thin (4 tournaments, 45 hands): 10001; lognormal:20-14 thin (4 tournaments, 41 hands): 10085; lognormal:8-3 thin (3 tournaments, 135 hands): 11869; lognormal:final table thin (4 tournaments, 125 hands): 13840; lognormal:heads-up thin (2 tournaments, 36 hands): 2991

### Venue, field, share paid, ladder

| Dimension | Value | Realised |
|---|---|---|
| venue | live | 50.0% |
| venue | online | 50.0% |
| entries | 1000 | 50.0% |
| entries | 2000 | 50.0% |
| share paid /1,000 | 125 | 49.9% |
| share paid /1,000 | 150 | 50.1% |
| ladder | std-1000-p125 | 24.9% |
| ladder | std-1000-p150 | 25.1% |
| ladder | std-2000-p125 | 25.0% |
| ladder | std-2000-p150 | 25.0% |
| ICM model | malmuth-harville | 16.8% |
| ICM model | mtt-icm | 83.2% |
| bounty kind | none | 100.0% |

### live (49978 spots): table format, seats taken, ante

| Max seats | Share | Seats taken (all stages): 2 / 3 / 4 / 5 / 6 / 7 / 8 / 9 | Full table (not final table / heads-up) | One empty | Two or more empty |
|---|---|---|---|---|---|
| 6-max | 20.1% | 3.0% / 4.7% / 20.5% / 19.6% / 52.2% / 0.0% / 0.0% / 0.0% | 60.1% | 19.8% | 20.1% |
| 8-max | 29.9% | 3.0% / 3.7% / 2.8% / 10.5% / 9.9% / 18.9% / 51.2% / 0.0% | 59.5% | 20.5% | 19.9% |
| 9-max | 50.0% | 3.0% / 3.5% / 2.6% / 7.5% / 7.5% / 7.4% / 17.6% / 50.9% | 60.1% | 19.8% | 20.1% |

Ante (type, size in 1/1,000 of the big blind): bb 1000: 100.0%


### online (50022 spots): table format, seats taken, ante

| Max seats | Share | Seats taken (all stages): 2 / 3 / 4 / 5 / 6 / 7 / 8 / 9 | Full table (not final table / heads-up) | One empty | Two or more empty |
|---|---|---|---|---|---|
| 6-max | 39.9% | 3.1% / 4.8% / 24.7% / 23.7% / 43.7% / 0.0% / 0.0% / 0.0% | 49.8% | 25.2% | 25.1% |
| 8-max | 55.1% | 2.9% / 3.6% / 3.0% / 12.4% / 12.4% / 22.2% / 43.5% / 0.0% | 50.5% | 24.8% | 24.7% |
| 9-max | 5.0% | 3.0% / 3.1% / 2.7% / 8.9% / 8.0% / 8.4% / 23.0% / 42.8% | 49.5% | 25.7% | 24.8% |

Ante (type, size in 1/1,000 of the big blind): all 100: 12.0%; all 125: 37.2%; all 130: 10.0%; all 150: 24.0%; all 167: 13.8%; all 168: 3.0%


### Stack depth of the others at the table (bb at the start of the hand), by stage

| Stage | Others sampled | < 10 bb | 10-20 | 20-40 | 40+ | Median |
|---|---|---|---|---|---|---|
| early | 73030 | 7.3% | 18.6% | 29.3% | 44.8% | 35.5 |
| middle | 59473 | 11.3% | 25.0% | 32.3% | 31.4% | 26.8 |
| approach | 49438 | 9.4% | 20.9% | 32.6% | 37.2% | 30.8 |
| bubble | 49193 | 9.3% | 20.9% | 32.5% | 37.4% | 30.9 |
| in_money | 58948 | 9.7% | 20.7% | 32.0% | 37.6% | 30.9 |
| deep | 58358 | 9.3% | 20.7% | 32.5% | 37.5% | 31.1 |
| tables_3_2 | 58941 | 19.0% | 33.3% | 38.8% | 8.9% | 19.1 |
| final_table | 38836 | 9.6% | 20.4% | 32.1% | 37.8% | 31.3 |

### Who covers whom

The two in the pot: SPR x 10 bb behind, one covers the other. `shorter covered by k`: how many of the others at the table have more chips than the shorter player in the pot.

| Stage | OOP covers | IP covers | Shorter covered by 0 | by 1 | by 2 | by 3+ | Larger covers every other |
|---|---|---|---|---|---|---|---|
| early | 50.1% | 49.9% | 23.1% | 13.4% | 14.3% | 49.2% | 34.4% |
| middle | 50.4% | 49.6% | 27.8% | 16.0% | 14.9% | 41.2% | 39.3% |
| approach | 50.0% | 50.0% | 30.5% | 13.5% | 12.0% | 44.0% | 41.9% |
| bubble | 48.5% | 51.5% | 29.0% | 12.7% | 11.5% | 46.7% | 40.0% |
| in_money | 49.5% | 50.5% | 30.0% | 12.5% | 12.5% | 45.0% | 41.0% |
| deep | 50.4% | 49.6% | 29.7% | 12.7% | 11.9% | 45.7% | 40.8% |
| tables_3_2 | 49.6% | 50.4% | 46.1% | 11.4% | 11.5% | 31.0% | 57.1% |
| final_table | 50.2% | 49.8% | 38.1% | 25.6% | 14.5% | 21.8% | 48.8% |
| heads_up | 49.8% | 50.2% | 100.0% | 0.0% | 0.0% | 0.0% | 100.0% |

### Places to the next pay jump (busts that pay the same as the next one)

| Stage | Median | Mean | 1 | 2-3 | 4-10 | 11+ |
|---|---|---|---|---|---|---|
| early | 796 | 874.1 | 0.0% | 0.0% | 0.0% | 100.0% |
| middle | 265 | 303.6 | 0.0% | 0.0% | 0.0% | 100.0% |
| approach | 63 | 71.8 | 0.0% | 0.0% | 0.0% | 100.0% |
| bubble | 11 | 12.7 | 4.8% | 9.3% | 32.7% | 53.2% |
| in_money | 16 | 18.2 | 3.7% | 6.8% | 23.1% | 66.4% |
| deep | 5 | 6.6 | 10.2% | 19.1% | 57.0% | 13.7% |
| tables_3_2 | 2 | 3.0 | 27.5% | 40.1% | 32.4% | 0.0% |
| final_table | 1 | 1.0 | 100.0% | 0.0% | 0.0% | 0.0% |
| heads_up | 1 | 1.0 | 100.0% | 0.0% | 0.0% | 0.0% |

### ICM pressure by stage (bubble factor, from the ladder `std-1000-p125` and the stacks alone)

Bubble factor = (equity now - equity if busted) / (equity if the villain is busted - equity now). Required equity = BF / (1 + BF) for an all-in against the villain. 12 spots per stage with 1,000 entries and 12.5 % paid; the field's other stacks are drawn from the stage's stack shape (field_stacks.json, or the log-normal fallback where it is thin); DE-ICM above 9 players, Malmuth-Harville at or below. Row A: hero and villain both on the field's median stack. Row B: hero on half the median, villain on the median (hero covered).

| Stage | Players left (median) | BF, A (median) | BF, A (mean) | Required equity, A | BF, B (median) | Required equity, B |
|---|---|---|---|---|---|---|
| early | 729 | 1.054 | 1.058 | 51.3% | 1.028 | 50.7% |
| middle | 275 | 1.206 | 1.182 | 54.7% | 1.114 | 52.7% |
| approach | 167 | 1.432 | 1.451 | 58.9% | 1.298 | 56.5% |
| bubble | 133 | 1.627 | 1.620 | 61.9% | 1.726 | 63.3% |
| in_money | 93 | 1.198 | 1.200 | 54.5% | 1.142 | 53.3% |
| deep | 47 | 1.249 | 1.252 | 55.5% | 1.171 | 53.9% |
| tables_3_2 | 20 | 1.394 | 1.394 | 58.2% | 1.272 | 56.0% |
| final_table | 4 | 1.550 | 1.543 | 60.8% | 1.361 | 57.6% |
| heads_up | 2 | 1.000 | 1.000 | 50.0% | 1.000 | 50.0% |

Check (row A median BF): bubble 1.627 -> in_money 1.198 -> deep 1.249 -> tables_3_2 1.394 -> final_table 1.550; drops after the bubble: true; rises from deep to the final table: true.

## Mixes 7 and 8

`coverage_mix7.md` and `coverage_mix8.md` hold the same tables. Mix 7 (chip EV) shares the stage, venue, format and seat
draw with mix 6 (stage shares 15.0 / 12.0 / 10.0 / 10.0 / 12.0 / 12.0 / ...), has no ladder and `icm_model` `chip-ev`.
Mix 8 (invented): 3-9 handed (3: 15 %, 4: 18.5 %, 9: 18.7 %, ...), ladders flat 19.8 / top-heavy 20.1 / satellite 15.0 /
small-bubble 25.2 / winner-take-all 19.9 %, stack shapes chip leader / micro stacks / all short / all deep / wide, antes none,
BB 0.5 / 1 / 2 bb live and 0.125-1 bb all-player online, all Malmuth-Harville.

## Placeholders (swap without code, then a new mix)

- `datagen/ladders/ladders.json`: all four ladders are theta-payout's standard fitted ladder (`placeholder: true`, source
  text per ladder). Real ladders (ACR structure sheets, public results pages) are new rows.
- `datagen/antes/online_antes.json`: the online ante as a share of the big blind by stage are the owner's hand-history
  medians (0.100-0.168 bb), `placeholder: true`; the design note says to read ACR's structure sheets.
- `field_stacks.json` is real (owner's hands) but thin: 6 of 9 stages fall back to the log-normal.

## Draft values I chose (not in the design note)

- Fields 1,000 / 2,000 and 12.5 % / 15 % paid, each 50 / 50; one ladder drawn uniformly among those that match.
- Stage boundaries by places paid P: early 100-50 % of the field, middle 50 % to 1.6 P, approach 1.6 P to 1.12 P, bubble
  1.12 P to P + 1, just in the money P to 0.64 P, deep 0.64 P to 28 players, 3-2 tables 27 to 10, final table 3 to the
  format's seats (never 10), heads-up 2. For 125 paid these are the note's 20 / 14 / 12.5 / 8 / 3 %.
- Final tables and heads-up keep the drawn format and seat everyone left; "two or more empty" is uniform from 2 to the
  floor (9/8-max down to 5 seated, 6-max down to 4).
- Stack data: the "opponents" quantiles (p10, p25, p50, p75, p90) of each stage's row; tails 0.4 x p10 (at least 1 bb) and
  p90 + 2 (p90 - p75); early splits at 75 % left, middle at 30 %; "thin" means fewer than 5 tournaments or 100 hands.
- Live ante 1 bb for every live spot; invented antes (none / 0.5 / 1 / 2 bb live; none / 0.125 / 0.25 / 0.5 / 1 bb online) and
  every invented share (players, shapes, ladders).
- `target_records` 775,000 / 125,000 / 100,000 (about 77.5 / 12.5 / 10 % of a million); seeds 6, 7, 8; recipe versions
  `icm-v3.0-draft`, `chip-v3.0-draft`, `invented-v3.0-draft`; solve settings and accuracy target 0.5 % copied from mixes 3-4
  (provisional, the pilot decides); GPU policy as the older mixes.
- Bubble factor: hero and villain on the median stack of a field drawn from the stage's stack shape; row B hero on half.

## Open questions for the owner

1. Mix 6 needs MTT / DE-ICM in the flop solve before it can run (about 83 % of its spots). Wire it in the engine
   (`theta_payout::mtt_de` through `FlopIcm` or a value curve), or restrict the first collection to table-is-field spots?
2. Six of nine stages have thin stack data. More hand histories, a lower "thin" bar, or accept the log-normal there for the pilot?
3. Should the two players in the pot take their stacks from the stage's shape (SPR then follows) instead of int-v2's
   log-uniform SPR? It would change the SPR coverage the net needs.
4. ACR structure sheets (ante shares, paid share, ladders) and 3-5 real ladders: the placeholders stand until then.
5. Are 3-2 tables (10-27 left) and the bubble the same shares for 15 % paid, and should final tables start at 9 / 8 / 6 only?
6. Chip 12.5 % and invented 10 % of the data: is that the intended split of 10-15 % and about 10 %?
7. Record version string: `recipe_version` is stored in the record (`context.recipe_version`) but not yet in shard names.

## Tests

- `cargo test --profile fast-test -p theta-api --test datagen`: 40 passed, 1 ignored (`record_size_breakdown`), 1 failed
  on the first run: `the_built_in_mixes_load...` still asserted 6 mixes; updated to 9 (mixes 6-8 added, class order checked
  for them too) and it passes. The other 39 pass, including the three real-solve tests (668 s on 4 cores) and the old
  fixture test, so mixes 1-4 and their fixture are unchanged.
- `cargo test --profile fast-test -p theta-api --test datagen_v3`: 15 passed (86 s; one real solve of a v2 record, solved
  again from its own fields and equal to the bit; the draw fixture; shares over 30,000 draws for stage, venue, field,
  share paid, ladder, format, empty seats, ante; invariants over 15,000 spots; v1 / v2 validator round trip; the re-solve
  check on v2 records; the worker refusing proposed mixes and mix 6 outright).
- `cargo test --profile fast-test -p theta-api --lib datagen`: 11 passed.
- Clippy (`cargo clippy --profile fast-test -p theta-api --lib --tests --examples`): no warning on the new files or on added
  lines; the two warnings left in the changed files (`draw.rs:244`, `inputs.rs:178`) are older lines. The new files are
  rustfmt-clean; the changed files keep the repo's long-line style (the repo is not `cargo fmt --check` clean).
- `scripts/secret-scan.sh origin/main..HEAD`: exit 0 (clean).
