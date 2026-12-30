# Leaf-net data fleet

Machines that make leaf-net training records (theta's learned flop values, `theta_preflop::realize::leafnet`) with
no collisions, into one Hugging Face dataset, with a fleet page. Commands: docs/USAGE.md section 21. Code:
crates/theta-api/src/datagen/, scripts/datagen/, scripts/gpu-cloud/datagen_pod.sh, datagen/space/ (the fleet page), .github/workflows/fleet-resolve.yml.
Ideas from GTOpen's tools/cloud-datagen (Apache-2.0; blocks of 2^24 numbers per contributor, slot stride, skip and
resume, STOP files), re-implemented in theta's own design.

## State on 27 December 2026

No data is made before the release. The generator builds every spot through the one shared setup (docs/ARCHITECTURE.md): a drawn spot
is said as a normal call (`call.rs`), the code a call runs makes the list of inputs a `.theta` file holds
(`theta_study::spots::resolved::Inputs::of_call`; three and more players: `theta_api::postflop::multiway::inputs`), and that list builds
the game, its check-down and its chip game. The generator sets nothing up itself; scripts/check-setup.sh holds it to that. The old
generator's lines and shards are refused by their version; nothing converts them.

**What is shown, and how:**

| Claim | How it is shown |
|---|---|
| The numbers are right by a judge that shares no code | `scripts/datagen/judge.sn` (numpy and the text of the record): results/datagen_judge_2026-12-27. River spots of every payoff but FGS, two to four players: every hand's EV and best response, every action's EV, gains, check-downs and what the pot is worth. Turns and flops: check-downs, and the game solved again |
| A record is what the program itself answers | `tests/datagen_public_call.rs`: every kind, three spots each, against `postflop_solve` / `postflop_solve_multiway`: every hand within 4e-7 of the pot (the bar: 1e-5) |
| A lost setting is seen | The same file: 14 settings lost one at a time, the stop rule, target and cap |
| The list says what was drawn | The same file: the drawn spot against the finished list, field by field, without the call between them |
| No default of the program reaches the data | `tests/datagen_defaults.rs`: every default switched, the same lists |
| A record solved again from itself gives the same outputs | `tests/datagen.rs`, `tests/datagen_v3.rs`; `resolve-check --percent 100` over records of every trial kind |
| Stops and goes on; two workers' files together | A real worker killed in a solve, started again: no spot lost or made twice; two real workers' shards exported together and read by both trainers. `tests/datagen.rs` for the ways a stop can cut a file short |
| Every kind goes through the whole program | Real workers over all kinds of `fixtures/kinds.json` but the four-way flop, and of `fixtures/judge_kinds.json`: 55 records, none refused, each solved again from itself to the same bits (27 December, commit 5d850e315). The four-way flop went through on an earlier build |
| The solver id is the same on every system | Shown for line ends, paths and order on Linux; a Mac and Windows are to be run |

**Not judged by anything independent**: FGS's own valuation of the next hands (it comes from the preflop engine, which is held against HRC's
numbers elsewhere), folded players counted by the marginal and the separable way (approximations by definition), three players with a
rake, three-way flops (they agree with the public operation; the judge's tables would not fit).

## Files here

- `mixes.json`: the mixes. A mix is a recipe, frozen once the mix is open (all are proposed so far, and no real record has been made): `kind` (hu_chips, hu_icm, solve), `tags`,
  `draw` (integer parameters and the frozen class order), `solve` (theta-preflop realization's Settings, every
  field listed), `engine` (algorithm: dcfr or dcfr+, averaging weight, storage, rounding, iterations between checks, folded
  players' cards), `label_version`, `accuracy_target_pct`, `retry_max_iterations`, `record_schema`. Every draw names the blinds, the
  ante and who pays it (`stakes`, or the table's own); one that leaves them out is refused. The smallest bet of every spot is its big blind, and raises follow
  no-limit's smallest raise (`inputs.tree.caps.min_bet`; since 2026-12-30): a record of another tree says `bet_caps` in `requires` and is passed over. `sha256` is SHA-256 of the canonical recipe (keys
  sorted, compact JSON); a load refuses a mismatch, so a changed recipe is a new mix once it opens. A proposed
  recipe may still change (its targets are provisional until the pilot). `status` (proposed, open, closed) and
  `target_records` sit outside the recipe. Workers refuse closed mixes, proposed ones without
  `--allow-proposed`, and open ones while the pre-flight gate fails.
- `blocks.json`: `block_size` (2^24), the listed blocks (0 the owner's Mac, 1 Runpod, 2 Colab, 3 datagen-ci, 4+
  collaborators, each listed before it runs) and the reserved ranges (never made, accepted or trained;
  the pilot draws its spots from 9,050,000 inside them).
- `label_versions.json`: which solvers made the labels of which version (below).
- `preflight.json`: the pre-flight gate (below).
- `combo_order.txt`: the 1,326 combos in the order every per-combo array uses (`theta datagen combo-order`).
- `fixtures/draw_fixture.txt`: SHA-256 of the canonical spot of 1,000 numbers per drawn mix (500 from 0, 500
  spread over blocks 0-3). The test `the_draw_is_byte_identical_to_the_fixture` runs on every CI platform (macOS
  arm64, Linux and Windows x86-64): the cross-chip check. Regenerate (`DATAGEN_WRITE_FIXTURE=1`) only for a new
  draw version.
- `fixtures/draw_v3_fixture.txt`: the same for the int-v3 mixes 6-8 (300 numbers in a row, 200 spread over blocks 0-3);
  test `the_v3_draw_is_byte_identical_to_the_fixture` in `tests/datagen_v3.rs`.
- `fixtures/kinds.json`: trial recipes, one per kind of spot; read with THETA_DATAGEN_MIXES=FILE (more recipes of the same
  form, with ids of their own). Never data.
- `fixtures/judge_kinds.json`: small recipes for the judge (`scripts/datagen/judge.sn`), narrow ranges. Never data.
- `ladders/`, `antes/`, `field_stacks/`: the data files int-v3 reads (placeholders marked; sha256 pinned in the recipe).
- `dataset_card.md`: the dataset's README (to upload when the owner says so).

## The draws (int-v1, int-v2)

Integers only: SplitMix64 seeded by (mix seed, number), uniform integers by multiply-high, and no floating point
anywhere, so the same number is the same spot on every chip. Shapes follow the old generator's: each range takes
the top 6-65 % of combos in the frozen strength order (all-in equity against a random hand), capped (the top 2-10 %
taken out) with chance 40 % out of position and 15 % in position, the last tenth at half weight, 30 % of classes
times 0.5-1.0; weights in 1/10,000. SPR log-uniform on 0.60-15.00 in hundredths (each value weighted 2^40 / v). ICM
mixes add a tournament: 3-9 players, final table / bubble / satellite / winner-take-all (40 / 35 / 17 / 8 %), who
covers whom by 1 + 2 u1 u2, the others log-normal around an 8-60 bb average (e^x in fixed point), stacks in
hundredths of a big blind, payouts as integer weights.

- int-v1 (mixes 1-2): one of the 44 flop classes of realization by weight; class ranges (169 weights).
- int-v2 (mixes 3-4): one of all 1,755 canonical flops by its count (4, 12 or 24 of the 22,100 flops),
  dealt under one of the 24 suit permutations (`board`, `canonical`, `suit_perm`); per-combo ranges (1,326): each
  combo its class's weight, and in `combo_noise_permille` of the spots (500) a suit-dependent noise on top: per
  player each suit an offset of +-`suit_offset_permille` (15 %), a combo takes both its suits', plus +-10 % per
  combo. Exact combos matter on a board (flush draws, blockers), so the nets see ranges that are not class-flat.

Every spot carries its provenance (`width_bp`, `cap_bp`, class noise count, combo noise and the suit offsets, the
flop's weight and the list's total, the tournament kind): how it was drawn, for reweighting and coverage audits.

## The int-v3 draw (mixes 6-8, proposed)

Design and the owner's decisions of 2026-12-23: `icm_data_design.md` (branch `theta-fleet-schedule`). Code:
`crates/theta-api/src/datagen/draw_v3.rs`; tests `crates/theta-api/tests/datagen_v3.rs`; coverage of 100,000 draws:
`results/datagen_draw_v3_2026-12-23/`. int-v3 takes int-v2's flop, ranges and SPR unchanged (same code, mix seed) and
draws the tournament around the spot from a second integer stream, so a spot's cards do not depend on it.

- **Stage and share of the field left**: nine stages (early 15, middle 12, approaching the money 10, bubble 10, just in the
  money 12, deep 12, 3-2 tables 12, final table 14, heads-up 3 %; draft starting shares), players left log-uniform inside
  a stage; field 1,000 or 2,000, 12.5 % or 15 % paid, min cash about 2 buy-ins. Stage boundaries follow the places paid
  (`stage_range`).
- **Live / online** half and half: live BB ante 1 bb; online every player antes, a share of the big blind by stage from
  `antes/online_antes.json` (**placeholder**: the owner's hand-history medians, to be replaced by ACR structure sheets).
- **Table**: format (live 9/8/6-max 50/30/20, online 5/55/40) and seats taken (full 60 / one empty 20 / two or more empty
  20 live; 50/25/25 online; down to 5 seated, 6-max 4); final tables and heads-up keep their format and seat everyone left.
- **Ladders**: `ladders/ladders.json`, one source per ladder and a `placeholder` flag; today theta-payout's standard fitted
  ladder per field and share paid (**placeholder**). Real ladders are new rows, no code change; a changed data file is a new
  mix (the recipe pins the sha256 of `ladders.json`, `online_antes.json` and `field_stacks/field_stacks.json`).
- **Stacks of the others**: quantiles by stage from `field_stacks/field_stacks.json` (the owner's online hands); int-v2's
  log-normal where a stage's data is thin (fewer than 5 tournaments or 100 hands; recorded per spot in `stack_source`). The
  two in the pot keep int-v2's rule: pot 10 bb of dead money, SPR x 10 bb behind, one covers the other by 1 + 2 u1 u2.
- **Recipes**: `icm` (mix 6), `chip` (mix 7: the same stage draw valued in chips, no ladder), `invented` (mix 8: chip
  leaders, micro stacks, everyone short or deep, wide spreads, flat / top-heavy / satellite-like / small-bubble / winner-take-all
  ladders, unusual antes, 3- to 9-handed). Bounties: record fields only (`bounty_kind` "none", empty `bounties_centi`).
- **ICM model** (`context.icm_model`): `malmuth-harville` when the table is the whole field left (final tables, heads-up,
  invented spots), `mtt-icm` otherwise (large fields): the spot also draws the stacks at the other tables, from the same
  stage shape as the table's, and the solve values the whole field left (`theta_payout::mtt_de`: DE-ICM above 10 players,
  exact up to 10). The list has every player left, the table's first (`context.table_centi`), so a record can be
  solved again on its own; `Spot::check` refuses one that has fewer than `players_left` or differs from the table.
- **In the record**: `beside.context` (stage, share left, players left, field size, places paid, venue, ante type and size,
  max seats, seats taken, ladder id / source / placeholder, ICM model, recipe version, stack source, every seated stack,
  places to the next pay jump, covering, bounty kind and bounties), checked by `SpotV3::check`.

## The draws for every other kind (int-v4, list-v1)

A new kind of spot is a recipe, not a new program.

- **int-v4**: any number of players in the pot (the solvers take 2 to 4, the record up to 10), a flop, turn or river start,
  each player's range width and stack, side pots (`deeper_permille`), folded players with their folding ranges, antes of each
  type by share (none, every player, the big blind before or after its blind), blinds, rake, and the payoff (at least as many players left as are dealt in): chips, ICM of one table or of a field, FGS, knockout or
  progressive bounties. Integers only, like the others.
- **list-v1**: spots from a file, one JSON line each, such as real situations. The recipe pins the file's SHA-256 and count;
  it names the one block whose numbers are its spots (in a second block they would be copies, one trained on and one tested on; and a
  situation twice in the file is refused, however it is written: by the parsed spot, suits swapped throughout and seat names aside, the players'
  order counted). Two recipes may not read one list. The file stays out of the repository (`<sha256>.jsonl` in the folder THETA_DATAGEN_LISTS). `visibility` "private" keeps its
  records on the machine: the worker refuses to start on a dataset, and the uploader refuses any shard whose header does not
  say public. Each line names its blinds, its ante and who pays it, and a payoff model names every setting it has; what is missing is
  refused, never filled in. A machine without the file can still check everything but the redraw.

## What kind of data (tags)

Every mix carries required `tags` in its recipe (part of it): `net` (flop-leaf, turn-leaf, ...), `start`
(flop, turn or river), `source` (invented, tournament, live), `visibility` (public, private), `pot_players` (who sees
the flop, whatever the table size), `table_size` (seats dealt preflop, or any), `payoff` (chip, icm, fgs,
bounty, milestone, continuation) with `payoff_detail`, `players_left` and `others_stacks` (icm / fgs; null for chip), `game` (mtt, cash,
any; hu only for heads-up matches, table_size 2), `ante`, `blinds` (sizes, dead small blind, straddles, other dead
money), `spr`, `tree`, `solver`, `device_policy` (starts with
cpu, gpu or mixed; the worker refuses another device), `accuracy_target_pct`, `label_schema`. Loading refuses tags
that contradict the recipe. The players, street and payoff of a record's list must be its tags'. They are a summary for sorting and refusing, never solver input; every record, status
file and shard header copies them, and the dataset folders are named by them. `validate --net flop-leaf/2p/chip`
(and `Expect::net` in code) refuses records and shards of another net, pot size or payoff (`wrong_net`);
leafnet_train and leafnet3_train refuse input lines of another kind
(`theta_preflop::realize::leafnet::refuse_other_kinds`; leafnet_train's LEAFNET_NET=chip|icm|tour), lines without the exporter's form
number, and lines made with two bet trees or two sets of rules.

When mixes with realistic ranges (drawn from preflop solves) are added, their draw includes dead-small-blind
preflop solves, so the pot sizes and range shapes those produce are covered; `beside.dead_small_blind` records it per spot.

## Records (schema 3)

One JSON line (src/datagen/record.rs). An older form is refused by its version.

**The parts.** `inputs`: the game, in the list a `.theta` file holds (docs/reference/theta-format.md, `settings.inputs`): every setting said,
none left to a default; the poker game, the blinds, the ante and who pays it among them, and under prizes `payoffs.model` with `method`
and `method_chosen`. `beside`: what the game does not read: seats, each player's own stack, who folded what, the range floor, a name for
the bets, where the spot comes from, the draw, the tournament around it. `run`: how it is solved: algorithm, averaging weight (t^2, t^4),
storage, rounding, iterations between checks, `target` (accuracy, of which gain, the cap) and `pot_worth`. `outputs`: the solve's raw
numbers and the `fingerprint` of the game that was built, or `error` when it failed. The fingerprint is a file's
(`Inputs::fingerprint`): it covers everything that changes an answer: the poker game, board, hands, tree, rake, what the ends pay and who
folded. A record made before it did is another program's: re-solving it says so. `code`: what made it. Around them the mix and its
recipe's hash, the number, block and slot, `tags`, `label_version`, the device (`gpu_refused`, `gpu_sums`, `gpu_kernel` for GPU solves), a
machine class (never a host name), times, and `sha256`, always last. `inputs` and `run` alone are enough to solve it again.

**Players are a list**, in the order they act on the spot's first street, in `inputs`, `beside` and `outputs` alike: 2 to 10 of them.

**Run settings are values, never "default"**, and `outputs.solved_with` has the same read from the solved game; a record where they differ is
refused. The stop rule (`target.accuracy_of`) is `mean gain` for 2-way chips (the mean of the two best-response gains) and `largest gain`
otherwise (each player's gain over what the pot is worth to that player). `postflop_solve` stops at the mean under prizes too.

**What the pot is worth** (`run.pot_worth`, as in a file): what everybody has with the pot won, by who wins it. A machine that works out
another worth, by more than a millionth of what winning adds, does not solve the record.

**Outputs**, base64: per player and combo the board leaves (theta-cards-v1 order; NaN outside the range) `ev`, `checkdown`,
`br` (best response against the others' strategies; br - ev is the error bar), `snap` (EV at the check nearest half the
iterations) and, under prizes, `chip_ev` (of the same strategies). `decisions`: every decision before the next card, each with
its line, player, actions, frequencies and the EV of every action. Then the totals, each player's gain, `exploitability_pct`,
the `curve` of all checks, iterations, `converged`, time and memory. Values are chips; under prizes chips of a pot-sized
swing: prize = v * (win - lose) / pot + lose, with `win` and `lose` of a player from `pot_worth` (losing: to the next player of the list).

**A solve above its target is kept and marked** (`converged: false`), a failed one kept with its reason: the data is never
biased towards easy spots. `validate` counts both by kind; `validate --converged` and `export` leave them out.

**Later versions.** A field may be added where it changes nothing about the others: a reader leaves it alone and counts it.
Whatever changes what the numbers mean is a word in `requires` ("start:turn", "players:3", "payoff:fgs", "rake",
"bunching:exact"). A reader that does not know a word, the schema, the poker game, a setting of the list or the mix passes the record over and counts it; it never
reads it as something else. A field that is missing is refused by name.

**Checksums.** `sha256` is over the line without it; a shard's header has the count and SHA-256 of its lines.

## Label versions

A mix asks for one label version. `label_versions.json` lists the solvers whose labels are that version's; a worker whose
solver is not listed makes no records, and a record of one is refused, so one mix never mixes answers from before and after a
fix. A change of answers beyond the solves' own error starts the next version and a new mix.

A solver is named by a hash of everything that can change a label (src/datagen/source_id.rs): the sources, manifests and
embedded files of every crate a solve uses, the generator's own files that draw and solve, Cargo.lock and the cargo features.
The build works it out; paths, file order and line ends do not go in, so a pod, a Mac and Windows agree, and so do this
repository and its release mirror. `theta datagen built` prints it with the commit, target, processor features and compiler, all of
which stand in every record. A changed comment changes the hash: a version lists several, each added after a check that its
labels are the same, named beside it (`check`; e.g. a re-solve of the version's records with `resolve-check --percent 100`).

A program that is not its checkout's commit (uncommitted changes, or an older build), or whose solver is on no list, runs trials only: a
proposed mix, into a folder. Its records are never uploaded; `export --all` marks their lines `trial`, and the trainers refuse those
(LEAFNET_TRIAL=1 trains on them, to see that it can).

## What the validator refuses

`theta datagen validate`, and the worker before writing and before upload: a missing field or another shape (`schema`); a line
or shard changed since it was made (`checksum`); a recipe or mix that is not the record's (`wrong_mix`), tags that are not
the mix's (`wrong_tags`), another net (`wrong_net`); a solver of another label version (`wrong_labels`); other settings than the
recipe's (`settings`); reserved numbers; the wrong block or slot; inputs that are not what the number draws
(`redraw_mismatch`; only the last digits of `pot_worth` may differ, since a large field's come from exponentials that
machines round differently); a value that is not finite (`nan_label`); duplicates; and, worked out again from
the record's own combos: a best response below the EV, an EV the stacks or prizes do not allow, totals, gains or an
exploitability the combos do not give, EVs that do not add up to the pot less the rake, frequencies that do not add up to one, a
missing decision (`invariant`), a solve above the target it says it reached (`above_target`), and two hands that only a
suit swap tells apart with different values (`twins`). Kinds it does not know are passed over and counted.
A shard's header must say what it was made for (`made_for`), and the same as its mix. Lines and shards of an older generator are refused
by their version, in words.

## What the nets read, and what another net could

The nets that ship were taught by the older tools (`leafnet_data` and its kin, "To remove" below), whose trees had no smallest bet and no smallest raise.
Records of these recipes have both.

The three nets use, per player and hand class: the class values and weights of both ranges on the board; the stack to pot
ratio; who acts last; for ICM the pot, both stacks, the other stacks and the prizes (`icm_features`); for the tournament net the
value of the two players' stacks after winning, losing and splitting the pot (`tournament_features`). `theta datagen export`
works all of them out from records, without solving, as the lines the trainers read, from the shards of one worker or many. A
net of another shape can take the exact board, per-combo ranges and values, every action's EV and frequency before the next card,
and the full payoffs from the same records. The trainers refuse lines of a kind their net has not seen: turn starts, rake,
folded players' cards, bounties, 4-way pots.

## Dataset layout

    data/NET/Pp/PAYOFF/mix-M/block-B/slot-K/ofS-FIRST-LAST-COUNT.jsonl.zst   shards (zstd 9, ~400 MB of JSON lines)
    status/M-B-K.json                       one per worker: tags, state, rate, done, skips by reason, errors, heartbeat
    control/STOP, control/STOP-B-K          the owner's remote stop
    README.md                               dataset_card.md (its table: snake scripts/datagen/dataset_card.sn)

e.g. `data/flop-leaf/2p/icm/mix-2/block-1/slot-0/of4-0016777216-0016800000-5701.jsonl.zst`. Each shard starts with
a header in a zstd skippable frame (kind, tags, mix and sha256, block, slot, numbers): standard zstd readers skip
it, so the records read as plain JSON lines anywhere. A shard covers every number of slot K of S from FIRST to LAST
(reserved numbers have no record), so a worker knows what is done from the names alone. A block keeps one S: a
worker with another `--of` is refused (it would make the same numbers again); to change S, use a new block.

## Worker

    theta datagen worker --mix M --block B --slot K --of S --work DIR --machine CLASS [--device cpu|gpu] (--hub | --dry-run DIR)

Start: lists the block's shards (refuses a different S), drops waiting shards the dataset already has and uploads
the others, trims the partial shard (half-written last line, records already uploaded) and continues after the last
number done. Loop: STOP check (local each spot; the dataset every `--control-minutes`), the number, skip reserved,
draw, solve, record, own validation, append; close and upload the shard at `--shard-mb` / `--shard-minutes`;
status file every two minutes, uploaded with each shard and at least every `--status-upload-minutes`. End (STOP,
limit, block done): close and upload the partial shard and the status. A failed upload keeps the shard in
`ready/` for the next run. A stop on an error also closes and uploads what is finished. A solve that fails or panics is a
record with `error`, and so is one the worker's own check refuses; the slot goes on after it. A number that gives no spot has no
record: it is passed over and counted in the status ("no spot"). Three such faults of the program in a row stop the worker. The status file names an error by a
short code (`upload-http-503`); its text, which can hold paths, is only in the worker's own output. Block, slot and S have no
default anywhere: two machines with the same ones would make the same spots. A lock file stops two processes on one slot folder.

## Uploads and secrets

The token: HF_TOKEN in the environment only (on Runpod a Runpod Secret, set by `runpod.sh --hf-secret NAME` as the
pod env placeholder `{{ RUNPOD_SECRET_NAME }}`; on the Mac read into HF_TOKEN by the command that needs it). Never
printed, logged, written, in argv or in a URL: requests go through `curl -q --config -` with the whole request on
standard input, the Authorization header only for HF_ENDPOINT itself (never the storage URLs of LFS), errors
redacted. The upload is the Hub's HTTP API: preupload (LFS or regular), the Git LFS batch (basic or multipart),
verify, then one commit per shard with the status file. Tested against a local mock (crates/theta-api/tests/
datagen.rs); no real upload has run yet.

`theta datagen check-secret [--write]` and `scripts/gpu-cloud/datagen_pod.sh --check-secret` print PASS / FAIL lines:
the token is set, expanded and starts with `hf_`; whoami-v2's account and the token's scoped repos; a read of the
file list; optionally the preupload step of a commit (nothing committed).

## Fleet page (Hugging Face static Space kkhuong/theta-fleet)

`space/` is the Space: README.md (metadata: `sdk: static`, `hf_oauth: true`, scope `read-repos`, 60-minute tokens),
index.html, app.js (the page), fleet.js (reading, sign-in, the numbers; shared with the tests), style.css,
config.json (dataset, endpoint, `checks_url`, stale minutes). `scripts/datagen/deploy_space.sh` copies it with
mixes.json and commits it to kkhuong/theta-fleet (prints the plan unless `--yes`; the target is hard-coded because the
token is account-wide; token from HF_SPACE_TOKEN or ~/.hf/theta-fleet-token; refuses to run in a pod or CI).

The page reads `status/*.json` from the dataset: directly when it is public; when it is private it shows "Sign in with
Hugging Face" (OAuth with PKCE, the client id from the static Space's `window.huggingface.variables`), keeps the
short-lived token in session storage only, and sends it only to huggingface.co. It shows progress per mix (from the
status files: numbers covered), rate and ETA per mix and per block and slot, stale workers (no heartbeat for 30
minutes), skip rates (by reason) and upload error rates, and the re-solve check. Read-only: no buttons that act;
STOP stays a Mac command. Relative links only. Inside the hf.co page (an iframe) the sign-in opens in a new tab;
on the Space's own host (`*.hf.space`) it stays in the tab.

## Re-solve check (1 %)

`theta datagen resolve-check` lists the shards the previous result has not checked (at most `--max-shards`),
validates every record (refusals counted by reason), re-solves the records whose SHA-256 of `mix:n` falls in the
first `--percent` (1 %) on `--device` (cpu, gpu, or other: the device that did not make the record), and counts a
disagreement when, for either player, the range-weighted mean |ev difference| exceeds the two solves' error bars
(mean br - ev of each) plus `--tolerance` (% of the pot), scaled by the recorded device and kernel (x2 for GPU f32
sums, x1.5 for split sums: `check::tolerance_for`); it keeps the five largest. The result is cumulative.
`.github/workflows/fleet-resolve.yml` (no schedule until enabled; secret HF_TOKEN_READ) runs it and force-pushes
latest.json to the branch fleet-checks, which the page reads.

## Pre-flight gate and device rules

`theta datagen preflight` reads `preflight.json`: every known label-corrupting issue, each `auto` (passes when its
commits are in this checkout's history), or open until set to passed with evidence; plus self-checks of the build.
A worker refuses an open mix while it fails, and no mix may open before it passes (a test checks). Device rules:
a spot the GPU refuses is solved on the CPU and recorded so, never skipped; status files count records per region
(SPR bucket / pot players / range size / payoff) and device (`device_by_region`, shown on the fleet page); every
mix fixes its device policy; a mixed mix must pass CPU-vs-GPU agreement per region; GPU pods run `theta datagen
gpu-check` at start and stop when the GPU is not usable (scripts/gpu-cloud/datagen_pod.sh); the re-solve tolerance
depends on device and kernel. Until theta-gpu-df's split sums pass their acceptance test, data solves are CPU only
(`--device gpu` is refused).

## datagen-ci

The job `datagen-ci` in `.github/workflows/ci.yml` runs on pushes to main and the nightly of kkhuong/theta only
(never ci/*, gpu/*, kani/* branches, pull requests or forks), when the repository variable DATAGEN_CI is 1. It uses
the GitHub Environment `datagen` (deployments from main only) whose secret HF_TOKEN_WRITE becomes HF_TOKEN in the
one step that uploads. `theta datagen ci --run N` solves one spot of the open mix in block 3 (slot N mod 4,096
of 4,096: a slot met again goes on after its uploaded numbers) on the CPU within 15 minutes, uploads it through the worker
(validator, one small shard, a status file), then re-solves one record of another block and compares it within the
error bars; it fails only on a disagreement (or a broken step). No mix open: nothing solved, still a pass. The job
is not required (not in main-report's needs) and has its own concurrency group.

## Parquet and the pilot

`snake scripts/datagen/compact_parquet.sn OUT.parquet SHARDS...` writes training rows for any number of players: the solve's
arrays as numbers (a list per player or decision), every other array as bytes, and the record's text with its arrays taken out;
`--check` reads it back and rebuilds every line to the byte (`snake scripts/datagen/test_compact_parquet.sn`).
`theta datagen pilot-targets --mix M --out F` is pilot step 1 (200 spots at 2 / 0.5 / 0.1 / 0.05 % against a 0.01 %
reference: time, iterations, per-combo drift); `scripts/datagen/pilot_e2e.sh` is step 2 (1,000 spots end to end).
Both are ready and not run; the pilot sets the targets of mixes 3 and 4 before they open.

Tests: `cargo test -p theta-api --test datagen --test datagen_v3 --test datagen_rules --test datagen_solver_id --test datagen_public_call --test datagen_defaults`, `node scripts/datagen/test_fleet_space.mjs` (public and private
datasets against a mock with fixture status files, the token only to the hub, PKCE, the Space folder, device
regions), `snake scripts/datagen/test_pod_check.sn`.

## Not done yet

Owed before real data, not before the program lands: the first solver listed in `label_versions.json`, its id seen the same on Linux, a Mac
and Windows; the four-way flop through the pipe and against the public operation on that program (20 minutes; `tests/datagen_public_call.rs`,
ignored by default); a re-solve on Metal of records made on a CPU.

A portable binary cached by solver id; the Colab notebook; the scheduled 1 % re-solve; GPU data solves (pre-flight gate).

## To remove

The old generator. Its lines are refused by the trainers and by `theta datagen`; nothing here uses it. It stays until the refactor plan
is approved, because the evaluators may still be wanted for the satellite work.

| What | Lines | Who uses it | In its place |
|---|---|---|---|
| crates/theta-api/examples/leafnet_data.rs | 376 | nobody; docs/reference/leafnet.md describes it | `theta datagen worker`, then `export` |
| crates/theta-api/examples/leafnet3_data.rs | 332 | nobody | the same with a three-player recipe |
| crates/theta-api/examples/leafnet_fast_bench.rs | 188 | nobody | nothing: its measurement is in results/leafnet_fast_2026-12-21 |
| crates/theta-api/examples/leafnet_spots/ | 643 | the three above, leafnet_icm_eval | int-v1 to int-v4 |
| crates/theta-api/examples/leafnet_icm_eval.rs | 189 | the satellite work (paused) | a held-out recipe and `pilot-targets` |
| crates/theta-api/examples/leafnet_situations_eval.rs | 90 | the satellite work (paused) | the same |
| scripts/leafnet_preflight.sn, scripts/test_leafnet_preflight.sn | 261, 161 | runs of the above | `theta datagen validate` |
| crates/theta-ledger/ | 2662 | leafnet_data and leafnet_spots alone | blocks and slots |
| `solve_flop_evs_gen`, `GenSolve`'s seed and subs (theta-postflop realize.rs) | part of a file | leafnet_data, leafnet_fast_bench | nothing |
